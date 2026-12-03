//! First writes of a uniform fanout keep a versioned forward posting, plus a
//! compact birth record. Later mutations override individual edges as usual.
#[cfg(test)]
mod preflight_tests;
mod sparse;
use sparse::SparseShape;

use std::collections::BTreeMap;
use std::time::Instant;

use arco_proto::{
    BranchId, BranchState, Commit, EdgeMeta, Endpoint, EpistemicStatus, GraphBatch, PredId, RevSeq,
    Uid,
};
use fjall::Readable;
use roaring::RoaringTreemap;

use crate::storage::{FORWARD, META, posting_key, revised};
use crate::{
    BatchTimings, Error, GraphSnapshot, NEXT_PRED, Result, Vault, counter, history, next_revision,
    number, predicate_index, timestamp_ms,
};

const SOURCES: &[u8] = b"fanout_source_v1:";
const TARGET_PAGES: &[u8] = b"fanout_page_v1:";
const PAGE: u64 = 1024;
const SOURCE_BLOCK: u64 = 256;
// Source offset (1), first and last target offsets (2 each), birth RevSeq (8).
const PAGE_ENTRY: usize = 13;

/// Initial posting and optional endpoint check prepared before the writer turn.
pub(crate) struct PreparedFanout {
    source: Uid,
    predicate: String,
    targets: RoaringTreemap,
    sparse: Option<SparseShape>,
    checked_lineage: Option<Vec<(BranchId, RevSeq)>>,
    forward_delta: fjall::UserValue,
}

impl PreparedFanout {
    pub(crate) fn from_batch(input: &GraphBatch) -> Option<Self> {
        if !input.nodes.is_empty() || input.edges.len() < 128 {
            return None;
        }
        let first = &input.edges[0];
        let (Endpoint::Existing(source), Endpoint::Existing(start)) = (first.source, first.target)
        else {
            return None;
        };
        let defaults = arco_proto::EdgeProperties::default();
        let mut contiguous = true;
        for (index, edge) in input.edges.iter().enumerate() {
            let Endpoint::Existing(uid) = edge.target else {
                return None;
            };
            if edge.source != first.source
                || edge.predicate != first.predicate
                || edge.properties != defaults
            {
                return None;
            }
            contiguous &= start.checked_add(index as u64) == Some(uid);
        }
        let predicate = crate::text::canonical_label(&first.predicate);
        if predicate.trim().is_empty() || predicate.len() >= u16::MAX as usize {
            return None;
        }
        let (targets, sparse) = if contiguous {
            let mut bitmap = RoaringTreemap::new();
            bitmap.insert_range(start..=start.checked_add((input.edges.len() - 1) as u64)?);
            (bitmap, None)
        } else {
            let mut ids: Vec<_> = input
                .edges
                .iter()
                .map(|edge| match edge.target {
                    Endpoint::Existing(uid) => uid,
                    Endpoint::New(_) => unreachable!("all targets were checked"),
                })
                .collect();
            ids.sort_unstable();
            ids.dedup();
            if ids.len() < 128 {
                return None;
            }
            let bitmap = RoaringTreemap::from_sorted_iter(ids.iter().copied()).ok()?;
            let sparse = (ids[ids.len() - 1] - ids[0] != (ids.len() - 1) as u64)
                .then(|| SparseShape::prepare(&ids, &bitmap));
            (bitmap, sparse)
        };
        let forward_delta = history::encode_delta(&targets, &RoaringTreemap::new())
            .ok()?
            .into();
        Some(Self {
            forward_delta,
            source,
            predicate,
            targets,
            sparse,
            checked_lineage: None,
        })
    }

    fn endpoints_present(&self, visible: &RoaringTreemap) -> bool {
        visible.contains(self.source) && self.targets.is_subset(visible)
    }

    // Only keep a positive result. Missing endpoints, branches and storage
    // errors all get an authoritative retry under the writer turn.
    pub(crate) fn precheck_endpoints(&mut self, vault: &Vault, branch: BranchId) {
        let inner = vault.db.snapshot();
        if let Ok(record) = history::branch_record(&inner, &vault.keys, branch)
            && record.state == BranchState::Active
            && let Ok(mut view) = GraphSnapshot::open(inner, &vault.keys, branch, None)
        {
            view.series = Some(&vault.series);
            if let Ok(visible) = vault.writable_endpoints(&view, &record)
                && self.endpoints_present(&visible)
            {
                self.checked_lineage = Some(view.lineage);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Interval {
    first: Uid,
    last: Uid,
    born: RevSeq,
    timestamp: i64,
}

impl Interval {
    fn encode(self) -> [u8; 32] {
        let mut bytes = [0; 32];
        bytes[..8].copy_from_slice(&self.first.to_be_bytes());
        bytes[8..16].copy_from_slice(&self.last.to_be_bytes());
        bytes[16..24].copy_from_slice(&self.born.to_be_bytes());
        bytes[24..].copy_from_slice(&self.timestamp.to_be_bytes());
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        let bytes: &[u8; 32] = bytes
            .try_into()
            .map_err(|_| Error::Corrupt("invalid compact fanout"))?;
        let row = Self {
            first: Uid::from_be_bytes(number(&bytes[..8])?),
            last: Uid::from_be_bytes(number(&bytes[8..16])?),
            born: RevSeq::from_be_bytes(number(&bytes[16..24])?),
            timestamp: i64::from_be_bytes(number(&bytes[24..])?),
        };
        if row.first > row.last {
            return Err(Error::Corrupt("reversed compact fanout bounds"));
        }
        Ok(row)
    }

    fn contains(&self, uid: Uid, at: RevSeq) -> bool {
        self.born <= at && (self.first..=self.last).contains(&uid)
    }

    fn metadata(&self) -> EdgeMeta {
        default_metadata(self.timestamp)
    }
}

fn default_metadata(timestamp: i64) -> EdgeMeta {
    EdgeMeta {
        status: EpistemicStatus::Extracted,
        weight_cost: 0.0,
        confidence: 100,
        attrs_json: Vec::new(),
        updated_at_ms: timestamp,
        is_deleted: false,
    }
}

fn lookup_key(prefix: &[u8], branch: BranchId, pred: PredId, uid: Uid) -> Vec<u8> {
    [prefix, posting_key(branch, pred, uid).as_slice()].concat()
}

impl Vault {
    /// Called under the same coordinator turn as a normal graph mutation.
    pub(crate) fn try_compact_fanout(
        &self,
        base: &GraphSnapshot<'_>,
        fanout: &PreparedFanout,
        profile: Option<(&mut BatchTimings, Instant)>,
    ) -> Result<Option<Commit>> {
        let Some(first) = fanout.targets.min() else {
            return Ok(None);
        };
        let last = fanout.targets.max().expect("nonempty targets");
        let branch = base.branch_id();
        let mut record = history::branch_record(&base.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        let mut batch = self.db.batch().durability(Some(self.durability));
        let pred = match base.canonical_predicate_id(&fanout.predicate)? {
            Some(id) => {
                // Check physical history, not whether the logical posting is empty:
                // a prior deletion can still override point metadata at a retained revision.
                for &(layer, at) in &base.lineage {
                    let prefix = posting_key(layer, id, fanout.source);
                    if base
                        .inner
                        .range(&self.keys[FORWARD], prefix.to_vec()..=revised(&prefix, at))
                        .next()
                        .map(|item| item.key())
                        .transpose()?
                        .is_some()
                    {
                        return Ok(None);
                    }
                }
                id
            }
            None => {
                let id = PredId::from_be_bytes(counter(&base.inner, &self.keys, NEXT_PRED)?);
                let next = id.checked_add(1).ok_or(Error::Exhausted(NEXT_PRED))?;
                batch.insert(&self.keys[META], NEXT_PRED, next.to_be_bytes());
                self.stage_predicate(&mut batch, &fanout.predicate, id);
                id
            }
        };
        // The current branch head covers node and ACL mutations. Ancestor cuts
        // are part of the proof as well. A changed cut forces a full check.
        if fanout.checked_lineage.as_deref() != Some(base.lineage.as_slice())
            && !fanout.endpoints_present(&self.writable_endpoints(base, &record)?)
        {
            return Err(Error::Invalid("unknown persisted node"));
        }

        let revision = next_revision(&base.inner, &self.keys)?;
        let prepared = profile.as_ref().map(|_| Instant::now());
        let timestamp = timestamp_ms();
        if let Some(sparse) = &fanout.sparse {
            sparse.stage(base, &mut batch, pred, fanout.source, revision, timestamp)?;
        } else {
            self.stage_interval(
                base,
                &mut batch,
                pred,
                fanout.source,
                Interval {
                    first,
                    last,
                    born: revision,
                    timestamp,
                },
            )?;
        }
        let empty = RoaringTreemap::new();
        // The physical history check above proves this is the initial delta.
        batch.insert(
            &self.keys[FORWARD],
            revised(&posting_key(branch, pred, fanout.source), revision),
            fanout.forward_delta.clone(),
        );
        let mut predicates =
            predicate_index::PredicateChanges::new(self.predicate_index, self.posting_touches);
        predicates.record(base, pred, fanout.source, &fanout.targets, &empty)?;
        predicates.stage(&mut batch, base, branch, revision)?;
        crate::change_log::stage_fanout(
            &mut batch,
            &self.keys,
            branch,
            revision,
            pred,
            fanout.source,
        );
        record.head_rev = revision;
        self.publish(&mut batch, &record)?;
        let staged = profile.as_ref().map(|_| Instant::now());
        batch.commit()?;
        if let (Some((timings, begin)), Some(prepared), Some(staged)) = (profile, prepared, staged)
        {
            timings.prepare += prepared - begin;
            timings.postings += staged - prepared;
            timings.commit += staged.elapsed();
        }
        Ok(Some(Commit {
            revision,
            nodes: vec![],
        }))
    }
    fn stage_interval(
        &self,
        base: &GraphSnapshot<'_>,
        batch: &mut fjall::OwnedWriteBatch,
        pred: PredId,
        source: Uid,
        interval: Interval,
    ) -> Result<()> {
        let branch = base.branch_id();
        let Interval {
            first,
            last,
            born: revision,
            ..
        } = interval;
        batch.insert(
            &self.keys[META],
            lookup_key(SOURCES, branch, pred, source),
            interval.encode().as_slice(),
        );
        for page in first / PAGE..=last / PAGE {
            let mut key = lookup_key(TARGET_PAGES, branch, pred, page);
            key.extend_from_slice(&(source / SOURCE_BLOCK).to_be_bytes());
            // A source can be born only once per branch/predicate. Preserve all
            // earlier births in this bounded block, including for historical reads.
            let mut rows = base
                .inner
                .get(&self.keys[META], &key)?
                .map_or_else(Vec::new, |v| v.to_vec());
            if rows.len() % PAGE_ENTRY != 0 || rows.len() / PAGE_ENTRY >= SOURCE_BLOCK as usize {
                return Err(Error::Corrupt("invalid compact reverse block"));
            }
            let start = page * PAGE;
            let lo = first.saturating_sub(start) as u16;
            let hi = (last - start).min(PAGE - 1) as u16;
            rows.push((source % SOURCE_BLOCK) as u8);
            rows.extend_from_slice(&lo.to_be_bytes());
            rows.extend_from_slice(&hi.to_be_bytes());
            rows.extend_from_slice(&revision.to_be_bytes());
            batch.insert(&self.keys[META], key, rows);
        }
        Ok(())
    }
}

impl GraphSnapshot<'_> {
    pub(crate) fn compact_metadata(
        &self,
        branch: BranchId,
        at: RevSeq,
        pred: PredId,
        source: Uid,
        target: Uid,
    ) -> Result<Option<EdgeMeta>> {
        let Some(bytes) = self
            .inner
            .get(&self.keys[META], lookup_key(SOURCES, branch, pred, source))?
        else {
            return Ok(None);
        };
        if bytes.len() == sparse::BIRTH_LENGTH {
            return sparse::metadata(self, branch, at, pred, target, &bytes);
        }
        let interval = Interval::decode(&bytes)?;
        Ok(interval.contains(target, at).then(|| interval.metadata()))
    }

    pub(crate) fn add_compact_reverse_base(
        &self,
        branch: BranchId,
        at: RevSeq,
        pred: PredId,
        target: Uid,
        matching: &mut RoaringTreemap,
    ) -> Result<()> {
        let prefix = lookup_key(TARGET_PAGES, branch, pred, target / PAGE);
        let offset = (target % PAGE) as u16;
        for item in self.inner.prefix(&self.keys[META], &prefix) {
            let (key, bytes) = item.into_inner()?;
            let block = Uid::from_be_bytes(number(&key[prefix.len()..])?);
            let start = block
                .checked_mul(SOURCE_BLOCK)
                .ok_or(Error::Corrupt("invalid compact source block"))?;
            let entries = bytes.chunks_exact(PAGE_ENTRY);
            if !entries.remainder().is_empty() || entries.len() > SOURCE_BLOCK as usize {
                return Err(Error::Corrupt("invalid compact reverse block"));
            }
            for row in entries {
                let lo = u16::from_be_bytes(number(&row[1..3])?);
                let hi = u16::from_be_bytes(number(&row[3..5])?);
                let born = RevSeq::from_be_bytes(number(&row[5..])?);
                if lo <= offset && offset <= hi && born <= at {
                    matching.insert(start + u64::from(row[0]));
                }
            }
        }
        sparse::add_reverse(self, branch, at, pred, target, matching)
    }

    pub(crate) fn expand_compact_edges(
        &self,
        branch: BranchId,
        at: RevSeq,
        edges: &mut BTreeMap<(Uid, PredId, Uid), EdgeMeta>,
    ) -> Result<()> {
        self.visit_compact_edges(branch, 0..=at, |id, meta| {
            edges.insert(id, meta.clone());
        })
    }

    pub(crate) fn visit_compact_edges(
        &self,
        branch: BranchId,
        revisions: std::ops::RangeInclusive<RevSeq>,
        mut visit: impl FnMut((Uid, PredId, Uid), &EdgeMeta),
    ) -> Result<()> {
        let prefix = [SOURCES, &branch.to_be_bytes()].concat();
        for entry in self.inner.prefix(&self.keys[META], &prefix) {
            let (key, bytes) = entry.into_inner()?;
            let suffix: [u8; 12] = number(&key[prefix.len()..])?;
            let pred = PredId::from_be_bytes(number(&suffix[..4])?);
            let source = Uid::from_be_bytes(number(&suffix[4..])?);
            self.visit_birth(branch, &revisions, pred, &bytes, |dst, meta| {
                visit((source, pred, dst), meta)
            })?;
        }
        Ok(())
    }

    pub(crate) fn visit_fanout_at_birth(
        &self,
        branch: BranchId,
        revision: RevSeq,
        pred: PredId,
        source: Uid,
        mut visit: impl FnMut(Uid),
    ) -> Result<()> {
        let bytes = self
            .inner
            .get(&self.keys[META], lookup_key(SOURCES, branch, pred, source))?
            .ok_or(Error::Corrupt("missing compact birth for change journal"))?;
        let mut matched = false;
        self.visit_birth(branch, &(revision..=revision), pred, &bytes, |dst, _| {
            matched = true;
            visit(dst);
        })?;
        if !matched {
            return Err(Error::Corrupt("invalid compact birth in change journal"));
        }
        Ok(())
    }

    fn visit_birth(
        &self,
        branch: BranchId,
        revisions: &std::ops::RangeInclusive<RevSeq>,
        pred: PredId,
        birth: &[u8],
        mut visit: impl FnMut(Uid, &EdgeMeta),
    ) -> Result<()> {
        if birth.len() == sparse::BIRTH_LENGTH {
            return sparse::visit(self, branch, revisions, pred, birth, visit);
        }
        let interval = Interval::decode(birth)?;
        if revisions.contains(&interval.born) {
            let meta = interval.metadata();
            for dst in interval.first..=interval.last {
                visit(dst, &meta);
            }
        }
        Ok(())
    }
}
