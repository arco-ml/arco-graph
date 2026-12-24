use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use arco_proto::{
    ArchivedPostingPatch, BranchId, BranchRecord, EdgeMeta, GuardHint, PostingPatch, PredId,
    ReadContext, RevSeq, Uid,
};
use fjall::{Readable, Snapshot};
use roaring::RoaringTreemap;

use crate::storage::{ACL, BRANCHES, FORWARD, Keyspaces, bitmap_bytes, posting_key, revised};
use crate::{ArchiveError, Error, GraphSnapshot, MAIN, Result, Vault, acl, aligned};

const CHECKPOINT_INTERVAL: usize = 8;
// Dense updates amortize fewer checkpoint constructions over the same sorted range.
const DENSE_CHECKPOINT_INTERVAL: usize = 16;
// A range pays off when the affected posting keys are contiguous.
const MIN_POSTING_RUN: usize = 8;

/// Every native edge mutation also versions its forward posting, including a
/// compact birth, a tombstone or a metadata-only write. After several point
/// lookups for the same posting we can discard provably untouched layers at
/// this snapshot's cut without decoding the adjacency of a high-degree hub.
pub(crate) struct EdgeReader<'s, 'db> {
    view: &'s GraphSnapshot<'db>,
    group: Option<(Uid, PredId)>,
    probes: usize,
    layers: Vec<(BranchId, RevSeq)>,
}

impl<'s, 'db> EdgeReader<'s, 'db> {
    pub(crate) fn new(view: &'s GraphSnapshot<'db>) -> Self {
        Self {
            view,
            group: None,
            probes: 0,
            layers: Vec::new(),
        }
    }

    pub(crate) fn read(
        &mut self,
        (source, pred, target): (Uid, PredId, Uid),
    ) -> Result<Option<EdgeMeta>> {
        const FILTER_AT: usize = 8;
        if self.group != Some((source, pred)) {
            self.group = Some((source, pred));
            self.probes = 0;
        }
        self.probes += 1;
        if self.probes < FILTER_AT {
            return self.view.edge_meta(source, pred, target);
        }
        if self.probes == FILTER_AT {
            self.layers.clear();
            for &(branch, rev) in &self.view.lineage {
                let key = posting_key(branch, pred, source);
                if self
                    .view
                    .inner
                    .range(&self.view.keys[FORWARD], key.to_vec()..=revised(&key, rev))
                    .next()
                    .map(|row| row.key())
                    .transpose()?
                    .is_some()
                {
                    self.layers.push((branch, rev));
                }
            }
        }
        self.view.edge_meta_in(source, pred, target, &self.layers)
    }
}

pub(crate) fn branch_record(
    snapshot: &Snapshot,
    keys: &Keyspaces,
    branch: BranchId,
) -> Result<BranchRecord> {
    let bytes = snapshot
        .get(&keys[BRANCHES], branch.to_be_bytes())?
        .ok_or(Error::Invalid("unknown branch"))?;
    let record = rkyv::from_bytes::<BranchRecord, ArchiveError>(&aligned(&bytes))?;
    if record.branch_id != branch {
        return Err(Error::Corrupt("branch ID does not match its key"));
    }
    Ok(record)
}

impl Vault {
    /// Reads the anchor on its branch and the trial catalog as of the same visible instant.
    pub fn orthogonal_guard_for(
        &self,
        branch: BranchId,
        revision: Option<RevSeq>,
        anchor: Uid,
        context: &ReadContext,
    ) -> Result<Vec<GuardHint>> {
        let mut view = self.snapshot_for(branch, None, context)?;
        if let Some(at) = revision {
            if at < view.revision {
                view = GraphSnapshot::open(view.inner, &self.keys, branch, Some(at))?;
                view.context = Some(context.clone());
            } else if at > view.revision {
                // A private branch advancing the vault clock cannot make a previously
                // invalid revision query succeed for a reader who cannot see that branch.
                if at > view.catalog_revision || !view.visible_branch_reaches(at, context)? {
                    return Err(Error::Invalid("revision outside branch history"));
                }
            }
            view.catalog_revision = at;
        }
        view.orthogonal_guard(anchor)
    }
}

#[derive(Clone, Default)]
pub(crate) struct Overlay {
    pub(crate) added: RoaringTreemap,
    pub(crate) removed: RoaringTreemap,
}

impl Overlay {
    pub(crate) fn apply(&mut self, added: &RoaringTreemap, removed: &RoaringTreemap) {
        self.added -= removed;
        self.removed |= removed;
        self.removed -= added;
        self.added |= added;
    }

    pub(crate) fn encode(&self, checkpoint: bool) -> Result<PostingPatch> {
        Ok(PostingPatch {
            is_branch_checkpoint: checkpoint,
            added_bytes: bitmap_bytes(&self.added)?,
            removed_bytes: bitmap_bytes(&self.removed)?,
        })
    }
}

struct SeriesEntry {
    prefix: Vec<u8>,
    revision: RevSeq,
    overlay: Arc<Overlay>,
}

// An entry describes the immutable local series up to its actual last patch.
// Exact revision keys let readers share a result through unrelated commits.
#[derive(Default)]
pub(crate) struct SeriesCache(Mutex<VecDeque<SeriesEntry>>);

impl SeriesCache {
    pub(crate) fn clear(&self) {
        if let Ok(mut entries) = self.0.lock() {
            entries.clear();
        }
    }

    pub(crate) fn get(&self, prefix: &[u8], revision: RevSeq) -> Option<Arc<Overlay>> {
        self.0.try_lock().ok()?.iter().rev().find_map(|entry| {
            (entry.revision == revision && entry.prefix == prefix)
                .then(|| Arc::clone(&entry.overlay))
        })
    }

    pub(crate) fn insert(&self, prefix: &[u8], revision: RevSeq, overlay: &Arc<Overlay>) {
        const LIMIT: usize = 96;
        const BITMAP_BYTES: usize = 256 * 1024;
        if overlay.added.serialized_size() + overlay.removed.serialized_size() > BITMAP_BYTES {
            return;
        }
        let Ok(mut entries) = self.0.try_lock() else {
            return;
        };
        if entries
            .iter()
            .any(|entry| entry.revision == revision && entry.prefix == prefix)
        {
            return;
        }
        if entries.len() == LIMIT {
            entries.pop_front();
        }
        entries.push_back(SeriesEntry {
            prefix: prefix.to_vec(),
            revision,
            overlay: Arc::clone(overlay),
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct DenseKey {
    branch: BranchId,
    space: &'static str,
    predicate: PredId,
    first: Uid,
    last: Uid,
}

type PostingChanges<'a> = Vec<((PredId, Uid), Cow<'a, RoaringTreemap>)>;

#[derive(Default)]
pub(crate) struct DenseHints(VecDeque<(DenseKey, Vec<u8>)>);

impl DenseHints {
    pub(crate) fn clear_branch(&mut self, branch: BranchId) {
        self.0.retain(|(key, _)| key.branch != branch);
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    fn take(&mut self, key: DenseKey) -> Option<Vec<u8>> {
        let exact = self
            .0
            .iter()
            .position(|(old, _)| *old == key)
            .and_then(|index| self.0.remove(index));
        self.0.retain(|(old, _)| {
            old.branch != key.branch
                || old.space != key.space
                || old.predicate != key.predicate
                || old.first > key.last
                || key.first > old.last
        });
        exact.map(|(_, counts)| counts)
    }

    fn insert(&mut self, key: DenseKey, counts: Vec<u8>) {
        const ENTRIES: usize = 24;
        if self.0.len() >= ENTRIES {
            self.0.pop_front();
        }
        self.0.push_back((key, counts));
    }
}

struct PostingRange {
    entries: std::iter::Rev<fjall::Iter>,
    revision: RevSeq,
    pending: Option<(Uid, RevSeq, fjall::UserValue)>,
}

impl PostingRange {
    fn read_for(&mut self, uid: Uid) -> Result<Overlay> {
        read_overlay(std::iter::from_fn(|| self.next_patch(uid).transpose()))
    }

    fn checkpoint_for(
        &mut self,
        uid: Uid,
        cache: &mut Option<CheckpointReplay>,
    ) -> Result<PostingPlan> {
        checkpoint_overlay(
            std::iter::from_fn(|| self.next_patch(uid).transpose()),
            DENSE_CHECKPOINT_INTERVAL,
            Some(cache),
        )
    }

    fn next_patch(&mut self, uid: Uid) -> Result<Option<fjall::UserValue>> {
        loop {
            let (source, at, bytes) = match self.pending.take() {
                Some(row) => row,
                None => {
                    let Some(entry) = self.entries.next() else {
                        return Ok(None);
                    };
                    let (key, bytes) = entry.into_inner()?;
                    let key: [u8; 28] = crate::number(&key)?;
                    let source = Uid::from_be_bytes(crate::number(&key[12..20])?);
                    let at = RevSeq::from_be_bytes(crate::number(&key[20..])?);
                    (source, at, bytes)
                }
            };
            if source < uid {
                self.pending = Some((source, at, bytes));
                return Ok(None);
            }
            if source == uid && at <= self.revision {
                return Ok(Some(bytes));
            }
        }
    }
}

impl<'a> GraphSnapshot<'a> {
    fn visible_branch_reaches(&self, revision: RevSeq, context: &ReadContext) -> Result<bool> {
        for entry in self.inner.iter(&self.keys[BRANCHES]) {
            let record = rkyv::from_bytes::<BranchRecord, ArchiveError>(&aligned(&entry.value()?))?;
            if record.head_rev >= revision && acl::branch_visible(&record, context) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn open(
        inner: Snapshot,
        keys: &'a Keyspaces,
        branch: BranchId,
        requested: Option<RevSeq>,
    ) -> Result<Self> {
        let mut record = branch_record(&inner, keys, branch)?;
        let revision = requested.unwrap_or(record.head_rev);
        if requested.is_some() && (record.min_queryable_rev..=record.head_rev).contains(&revision) {
            crate::retention::validate_revision(&inner, keys, branch, revision)?;
        }

        let catalog_revision = match requested {
            Some(requested) => requested,
            None => RevSeq::from_be_bytes(crate::counter(&inner, keys, crate::HEAD)?),
        };
        let mut at = revision;
        let mut lineage = Vec::new();
        loop {
            if !(record.min_queryable_rev..=record.head_rev).contains(&at) {
                return Err(Error::Invalid("revision outside branch history"));
            }
            lineage.push((record.branch_id, at));
            if record.branch_id == MAIN {
                break;
            }
            if record.parent_branch >= record.branch_id {
                return Err(Error::Corrupt("invalid branch ancestor"));
            }
            at = record.fork_rev;
            record = branch_record(&inner, keys, record.parent_branch)?;
        }
        lineage.reverse();
        Ok(Self {
            inner,
            revision,
            catalog_revision,
            lineage,
            context: None,
            visibility: None,
            series: None,
            full_branch_access: false,
            acl_epochs: false,
            forward_cache: None,
            active_cache: None,
            active_generation: 0,
            keys,
        })
    }

    pub(crate) fn adjacency(
        &self,
        space: &str,
        predicate: PredId,
        uid: Uid,
        lineage: &[(BranchId, RevSeq)],
    ) -> Result<RoaringTreemap> {
        self.adjacency_layers(space, predicate, uid, lineage.iter().copied())
    }

    pub(crate) fn adjacency_layers(
        &self,
        space: &str,
        predicate: PredId,
        uid: Uid,
        lineage: impl IntoIterator<Item = (BranchId, RevSeq)>,
    ) -> Result<RoaringTreemap> {
        let mut result = RoaringTreemap::new();
        for (branch, revision) in lineage {
            self.apply_adjacency_layer(space, predicate, uid, (branch, revision), &mut result)?;
        }
        Ok(result)
    }

    pub(crate) fn apply_adjacency_layer(
        &self,
        space: &str,
        predicate: PredId,
        uid: Uid,
        (branch, revision): (BranchId, RevSeq),
        result: &mut RoaringTreemap,
    ) -> Result<()> {
        if space == crate::storage::REVERSE {
            self.add_compact_reverse_base(branch, revision, predicate, uid, result)?;
        }
        let local = read_overlay(self.posting_history(space, predicate, uid, branch, revision))?;
        *result -= local.removed;
        *result |= local.added;
        Ok(())
    }

    pub(crate) fn posting_patch(
        &self,
        space: &str,
        predicate: PredId,
        uid: Uid,
        added: &RoaringTreemap,
        removed: &RoaringTreemap,
    ) -> Result<PostingPatch> {
        let (&(branch, revision), ancestors) = self
            .lineage
            .split_last()
            .ok_or(Error::Corrupt("missing branch lineage"))?;
        let local = checkpoint_overlay(
            self.posting_history(space, predicate, uid, branch, revision),
            CHECKPOINT_INTERVAL,
            None,
        )?;
        patch_with_overlay(added, removed, local.checkpoint, || {
            let mut inherited = self.adjacency(space, predicate, uid, ancestors)?;
            // Reverse births in this layer also precede its point overlays.
            if space == crate::storage::REVERSE {
                self.add_compact_reverse_base(branch, revision, predicate, uid, &mut inherited)?;
            }
            Ok(inherited)
        })
    }

    pub(crate) fn for_each_posting_patch(
        &self,
        space: &'static str,
        postings: PostingChanges<'_>,
        remove: bool,
        hints: &mut Option<&mut DenseHints>,
        mut stage: impl FnMut(
            PredId,
            Uid,
            &RoaringTreemap,
            &RoaringTreemap,
            fjall::UserValue,
        ) -> Result<()>,
    ) -> Result<()> {
        let (&(branch, revision), ancestors) = self
            .lineage
            .split_last()
            .ok_or(Error::Corrupt("missing branch lineage"))?;
        let empty = RoaringTreemap::new();
        for run in postings
            .chunk_by(|&((a, from), _), &((b, to), _)| a == b && from.checked_add(1) == Some(to))
        {
            let (predicate, first) = run[0].0;
            let last = run[run.len() - 1].0.1;
            let dense_key = DenseKey {
                branch,
                space,
                predicate,
                first,
                last,
            };
            let prior = hints.as_deref_mut().and_then(|hints| hints.take(dense_key));
            let mut counts =
                (hints.is_some() && (128..=32768).contains(&run.len())).then(|| vec![0; run.len()]);
            let open = |(branch, revision)| PostingRange {
                entries: self
                    .inner
                    .range(
                        &self.keys[space],
                        posting_key(branch, predicate, first).to_vec()
                            ..=revised(&posting_key(branch, predicate, last), RevSeq::MAX),
                    )
                    .rev(),
                revision,
                pending: None,
            };
            let mut dense = (run.len() >= MIN_POSTING_RUN).then(|| open((branch, revision)));
            let mut inherited_ranges = None;
            let mut singleton_delta: Option<(Uid, fjall::UserValue)> = None;
            let mut cached_checkpoint = None;
            for (index, &((predicate, uid), ref changed)) in run.iter().enumerate().rev() {
                let changed = changed.as_ref();
                let (added, removed) = if remove {
                    (&empty, changed)
                } else {
                    (changed, &empty)
                };
                let patch = match &mut dense {
                    Some(history) => {
                        let plan = if let Some(prior) = &prior
                            && usize::from(prior[index]) + 1 < DENSE_CHECKPOINT_INTERVAL
                        {
                            PostingPlan {
                                checkpoint: None,
                                next_count: prior[index] + 1,
                            }
                        } else {
                            history.checkpoint_for(uid, &mut cached_checkpoint)?
                        };
                        if let Some(counts) = &mut counts {
                            counts[index] = plan.next_count;
                        }
                        if plan.checkpoint.is_none() && changed.len() == 1 {
                            let target = changed.min().ok_or(Error::Corrupt("empty posting"))?;
                            let encoded = match &singleton_delta {
                                Some((cached, bytes)) if *cached == target => bytes.clone(),
                                _ => {
                                    let bytes =
                                        fjall::UserValue::from(encode_delta(added, removed)?);
                                    singleton_delta = Some((target, bytes.clone()));
                                    bytes
                                }
                            };
                            stage(predicate, uid, added, removed, encoded)?;
                            continue;
                        }
                        patch_with_overlay(added, removed, plan.checkpoint, || {
                            let ranges = inherited_ranges.get_or_insert_with(|| {
                                ancestors.iter().copied().map(open).collect::<Vec<_>>()
                            });
                            let mut inherited = RoaringTreemap::new();
                            for (&(ancestor, at), range) in ancestors.iter().zip(ranges) {
                                if space == crate::storage::REVERSE {
                                    self.add_compact_reverse_base(
                                        ancestor,
                                        at,
                                        predicate,
                                        uid,
                                        &mut inherited,
                                    )?;
                                }
                                let layer = range.read_for(uid)?;
                                inherited -= layer.removed;
                                inherited |= layer.added;
                            }
                            if space == crate::storage::REVERSE {
                                self.add_compact_reverse_base(
                                    branch,
                                    revision,
                                    predicate,
                                    uid,
                                    &mut inherited,
                                )?;
                            }
                            Ok(inherited)
                        })?
                    }
                    None => self.posting_patch(space, predicate, uid, added, removed)?,
                };
                let encoded =
                    fjall::UserValue::from(rkyv::to_bytes::<ArchiveError>(&patch)?.to_vec());
                stage(predicate, uid, added, removed, encoded)?;
            }
            if let (Some(hints), Some(counts)) = (hints.as_deref_mut(), counts) {
                hints.insert(dense_key, counts);
            }
        }
        Ok(())
    }

    pub(crate) fn acl_series_patch(
        &self,
        prefix: &[u8],
        revision: RevSeq,
        added: &RoaringTreemap,
        removed: &RoaringTreemap,
    ) -> Result<Vec<u8>> {
        // At most one checkpoint per revision window per series. Older vaults consist of
        // deltas and acquire a checkpoint with their first write across a window boundary.
        const WINDOW: RevSeq = 32;
        let mut history = self.acl_series(prefix, revision - 1);
        let Some(latest) = history.next() else {
            return encode_delta(added, removed);
        };
        let (key, bytes) = latest.into_inner()?;
        let at = RevSeq::from_be_bytes(crate::number(&key[prefix.len()..])?);
        if at / WINDOW == revision / WINDOW {
            return encode_delta(added, removed);
        }
        let mut local = read_overlay(
            std::iter::once(Ok(bytes)).chain(history.map(|entry| Ok(entry.value()?))),
        )?;
        local.apply(added, removed);
        Ok(rkyv::to_bytes::<ArchiveError>(&local.encode(true)?)?.to_vec())
    }

    pub(crate) fn replay_acl_series(
        &self,
        prefix: &[u8],
        revision: RevSeq,
        matching: &mut RoaringTreemap,
    ) -> Result<()> {
        if let Some(local) = self.local_series(prefix, revision)? {
            *matching -= &local.removed;
            *matching |= &local.added;
        }
        Ok(())
    }

    pub(crate) fn local_series(
        &self,
        prefix: &[u8],
        revision: RevSeq,
    ) -> Result<Option<Arc<Overlay>>> {
        let mut history = self.acl_series(prefix, revision);
        let Some(latest) = history.next() else {
            return Ok(None);
        };
        let (key, bytes) = latest.into_inner()?;
        let at = RevSeq::from_be_bytes(crate::number(&key[prefix.len()..])?);
        let local = if let Some(cached) = self.series.and_then(|cache| cache.get(prefix, at)) {
            cached
        } else {
            let overlay = Arc::new(read_overlay(
                std::iter::once(Ok(bytes)).chain(history.map(|entry| Ok(entry.value()?))),
            )?);
            if let Some(cache) = self.series {
                cache.insert(prefix, at, &overlay);
            }
            overlay
        };
        Ok(Some(local))
    }

    pub(crate) fn acl_series(
        &self,
        prefix: &[u8],
        revision: RevSeq,
    ) -> impl Iterator<Item = fjall::Guard> {
        self.inner
            .range(&self.keys[ACL], prefix.to_vec()..=revised(prefix, revision))
            .rev()
    }

    fn posting_history(
        &self,
        space: &str,
        predicate: PredId,
        uid: Uid,
        branch: BranchId,
        revision: RevSeq,
    ) -> impl Iterator<Item = Result<fjall::UserValue>> {
        let prefix = posting_key(branch, predicate, uid);
        self.inner
            .range(
                &self.keys[space],
                prefix.to_vec()..=revised(&prefix, revision),
            )
            .rev()
            .map(|entry| Ok(entry.value()?))
    }
}

fn patch_with_overlay(
    added: &RoaringTreemap,
    removed: &RoaringTreemap,
    local: Option<Overlay>,
    inherited: impl FnOnce() -> Result<RoaringTreemap>,
) -> Result<PostingPatch> {
    let Some(mut local) = local else {
        return Ok(PostingPatch {
            is_branch_checkpoint: false,
            added_bytes: bitmap_bytes(added)?,
            removed_bytes: bitmap_bytes(removed)?,
        });
    };
    local.apply(added, removed);
    let inherited = inherited()?;
    local.added -= &inherited;
    local.removed &= &inherited;
    local.encode(true)
}

pub(crate) fn encode_delta(added: &RoaringTreemap, removed: &RoaringTreemap) -> Result<Vec<u8>> {
    let patch = PostingPatch {
        is_branch_checkpoint: false,
        added_bytes: bitmap_bytes(added)?,
        removed_bytes: bitmap_bytes(removed)?,
    };
    Ok(rkyv::to_bytes::<ArchiveError>(&patch)?.to_vec())
}

fn with_posting_patch<T>(
    bytes: &[u8],
    read: impl FnOnce(&ArchivedPostingPatch) -> Result<T>,
) -> Result<T> {
    let owned;
    let bytes = if bytes
        .as_ptr()
        .align_offset(align_of::<ArchivedPostingPatch>())
        == 0
    {
        bytes
    } else {
        owned = aligned(bytes);
        &owned
    };
    read(rkyv::access::<ArchivedPostingPatch, ArchiveError>(bytes)?)
}

pub(crate) fn decode_posting_patch(bytes: &[u8]) -> Result<(bool, Overlay)> {
    with_posting_patch(bytes, |patch| {
        Ok((
            patch.is_branch_checkpoint,
            Overlay {
                added: RoaringTreemap::deserialize_from(patch.added_bytes.as_slice())?,
                removed: RoaringTreemap::deserialize_from(patch.removed_bytes.as_slice())?,
            },
        ))
    })
}

struct CheckpointReplay {
    deltas: [Option<fjall::UserValue>; DENSE_CHECKPOINT_INTERVAL],
    local: Overlay,
}

struct PostingPlan {
    checkpoint: Option<Overlay>,
    next_count: u8,
}

fn checkpoint_overlay(
    mut history: impl Iterator<Item = Result<fjall::UserValue>>,
    interval: usize,
    cache: Option<&mut Option<CheckpointReplay>>,
) -> Result<PostingPlan> {
    let mut recent: [Option<_>; DENSE_CHECKPOINT_INTERVAL] = std::array::from_fn(|_| None);
    for (count, delta) in recent[..interval - 1].iter_mut().enumerate() {
        let Some(entry) = history.next() else {
            return Ok(PostingPlan {
                checkpoint: None,
                next_count: (count + 1) as u8,
            });
        };
        let bytes = entry?;
        if with_posting_patch(&bytes, |patch| Ok(patch.is_branch_checkpoint))? {
            return Ok(PostingPlan {
                checkpoint: None,
                next_count: (count + 1) as u8,
            });
        }
        *delta = Some(bytes);
    }

    // Dense fan-out often gives adjacent reverse postings identical recent deltas.
    // Compare the complete small history, including the preceding checkpoint.
    if let Some(cache) = cache
        && recent.iter().flatten().all(|bytes| bytes.len() <= 128)
    {
        let preceding = history.next().transpose()?;
        let at_base = match &preceding {
            Some(bytes) => {
                bytes.len() <= 128
                    && with_posting_patch(bytes, |patch| Ok(patch.is_branch_checkpoint))?
            }
            None => true,
        };
        recent[interval - 1] = preceding;
        if at_base {
            if let Some(replay) = cache.as_ref()
                && replay.deltas == recent
            {
                return Ok(PostingPlan {
                    checkpoint: Some(replay.local.clone()),
                    next_count: 0,
                });
            }
            let local = read_overlay(recent.iter().flatten().cloned().map(Ok))?;
            *cache = Some(CheckpointReplay {
                deltas: recent,
                local: local.clone(),
            });
            return Ok(PostingPlan {
                checkpoint: Some(local),
                next_count: 0,
            });
        }
    }
    Ok(PostingPlan {
        checkpoint: Some(read_overlay(
            recent.into_iter().flatten().map(Ok).chain(history),
        )?),
        next_count: 0,
    })
}

fn read_overlay(history: impl Iterator<Item = Result<fjall::UserValue>>) -> Result<Overlay> {
    let mut patches = Vec::new();
    let mut checkpoint = Overlay::default();
    for entry in history {
        let (is_checkpoint, patch) = decode_posting_patch(&entry?)?;
        if is_checkpoint {
            checkpoint = patch;
            break;
        }
        patches.push(patch);
    }
    for patch in patches.into_iter().rev() {
        checkpoint.apply(&patch.added, &patch.removed);
    }
    Ok(checkpoint)
}

/// A sorted forward posting stream for one predicate at one branch revision.
struct SourceStream {
    iter: fjall::Iter,
    revision: RevSeq,
    current: Option<(Uid, fjall::UserValue)>,
}

impl SourceStream {
    fn advance(&mut self, candidates: &RoaringTreemap) -> Result<()> {
        self.current = None;
        for entry in &mut self.iter {
            let (key, value) = entry.into_inner()?;
            let key: [u8; 28] = crate::number(&key)?;
            let source = Uid::from_be_bytes(crate::number(&key[12..20])?);
            let at = RevSeq::from_be_bytes(crate::number(&key[20..])?);
            if at <= self.revision && candidates.contains(source) {
                self.current = Some((source, value));
                break;
            }
        }
        Ok(())
    }

    fn overlay_for(&mut self, uid: Uid, candidates: &RoaringTreemap) -> Result<Overlay> {
        let mut local = Overlay::default();
        while self
            .current
            .as_ref()
            .is_some_and(|(source, _)| *source == uid)
        {
            let (_, bytes) = self
                .current
                .take()
                .ok_or(Error::Corrupt("missing posting"))?;
            let (is_checkpoint, patch) = decode_posting_patch(&bytes)?;
            if is_checkpoint {
                local = patch;
            } else {
                local.apply(&patch.added, &patch.removed);
            }
            self.advance(candidates)?;
        }
        Ok(local)
    }
}

impl GraphSnapshot<'_> {
    pub(crate) fn sources_with_visible_targets(
        &self,
        predicate: PredId,
        candidates: &RoaringTreemap,
        visible_targets: &RoaringTreemap,
    ) -> Result<RoaringTreemap> {
        let mut streams = Vec::with_capacity(self.lineage.len());
        for &(branch, at) in &self.lineage {
            let key = posting_key(branch, predicate, 0);
            let mut stream = SourceStream {
                iter: self
                    .inner
                    .prefix(&self.keys[crate::storage::FORWARD], &key[..12]),
                revision: at,
                current: None,
            };
            stream.advance(candidates)?;
            streams.push(stream);
        }

        let mut result = RoaringTreemap::new();
        while let Some(uid) = streams
            .iter()
            .filter_map(|s| s.current.as_ref().map(|(uid, _)| *uid))
            .min()
        {
            let mut outgoing = RoaringTreemap::new();
            for stream in &mut streams {
                let overlay = stream.overlay_for(uid, candidates)?;
                outgoing -= overlay.removed;
                outgoing |= overlay.added;
            }
            if !outgoing.is_disjoint(visible_targets) {
                result.insert(uid);
            }
        }
        Ok(result)
    }
}
