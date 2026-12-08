#![forbid(unsafe_code)]

mod acl;
mod change_log;
pub mod codec;
mod compact_fanout;
mod corpus;
mod document_links;
mod embedding_cache;
mod evidence;
mod evidence_path;
mod fields;
mod forward_read;
mod history;
mod merge;
mod motif;
mod packed;
mod predicate_index;
mod projection;
mod purge;
mod query;
mod retention;
mod scopes;
mod search;
mod sequence;
mod storage;
mod text;
mod verify;
mod writer;

pub use corpus::{
    Claim, CorpusDocument, CorpusInput, DocumentWrite, Entity, EntityRef, Expected, ResolvedClaim,
    Segment, SourceLocation, Written,
};
pub use document_links::{
    DOCUMENT_LINK_PREDICATE, DocumentLinkInput, DocumentReference, DocumentTarget,
};
pub use embedding_cache::{MAX_EMBEDDING_BATCH, MAX_EMBEDDING_BYTES, PassageEmbeddingCache};
pub use evidence_path::{EvidenceEdge, EvidenceNative, EvidencePath, EvidenceSource, EvidenceView};
pub use fields::{
    Condition, DocumentFields, FIELD_NAME_BYTES, FieldCount, FieldValue, Select, SelectPage,
    SelectRow, SelectSource,
};
pub use merge::{DiffCounts, GraphDiff, NativeEdge, NativeSnapshot};
pub use motif::MotifHash;
pub use packed::PackReport;
pub use projection::{
    CorpusCitation, CorpusPaths, CorpusRelation, ENTITY_RELATIONS_MAX, EntityRelations,
};
pub use purge::PurgeReport;
pub use retention::{PruneResult, Windowed};
pub use search::{SearchHit, SearchIndex, SimilarHit};
pub use sequence::{NUMBER_PLACEHOLDER, SEQUENCE_NAME_BYTES, SequencePage};
pub use text::canonical_label;
pub use verify::{KeyspaceCheck, StorageCheck};

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use arco_proto::NormTextRecord;
use arco_proto::{
    AccessRing, BranchId, BranchPolicy, BranchRecord, BranchState, Commit, EdgeMeta, Endpoint,
    EpistemicStatus, GraphBatch, NewEdge, NodeEnvelope, PredId, RawBlobRecord, ReadContext, RevSeq,
    Uid,
};
pub use evidence::validate_edge_properties;
pub use fjall::PersistMode;
use fjall::{Database, Readable, Snapshot};
use rkyv::rancor::Error as ArchiveError;
use rkyv::util::AlignedVec;
use roaring::RoaringTreemap;

use storage::{
    ACL, BLOBS, BRANCHES, EDGES, FORWARD, Keyspaces, META, NODES, PACKED, PRED, REVERSE, TEXT,
    latest, node_key, number, open_keyspaces, posting_key, revised,
};

pub(crate) const MAIN: u64 = 0;
const HEAD: &str = "head_rev";
const NEXT_UID: &str = "next_uid";
const NEXT_PRED: &str = "next_pred";
const NEXT_BRANCH: &str = "next_branch";

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Storage(#[from] fjall::Error),
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid batch: {0}")]
    Invalid(&'static str),
    #[error("graph mutation exceeds the branch access policy")]
    AclBranchViolation,
    #[error("merge conflict: {0}")]
    MergeConflict(&'static str),
    #[error("invalid vault data: {0}")]
    Corrupt(&'static str),
    #[error("revision {requested} was compacted (window starts at {min_available})")]
    RevisionCompacted {
        requested: RevSeq,
        min_available: RevSeq,
    },
    #[error("vault writer lock poisoned")]
    WriterPoisoned,
    #[error("{0} counter exhausted")]
    Exhausted(&'static str),
    #[error("document {key} changed: active version is {}", active.map_or_else(|| "absent".to_owned(), |uid| uid.to_string()))]
    DocumentChanged { key: String, active: Option<Uid> },
}

/// Time spent in each phase of a successful graph batch.
#[derive(Debug, Default)]
pub struct BatchTimings {
    pub writer_wait: Duration,
    pub prepare: Duration,
    pub postings: Duration,
    pub commit: Duration,
}

/// Time acquiring the write coordinator and committing a successful branch discard.
#[derive(Debug, Default)]
pub struct DiscardTimings {
    pub writer_wait: Duration,
    pub commit: Duration,
}

pub struct Vault {
    path: PathBuf,
    db: Database,
    keys: Keyspaces,
    writer: writer::Writer,
    visibility: acl::VisibilityCache,
    series: history::SeriesCache,
    forward_cache: forward_read::ForwardCache,
    predicate_index: bool,
    posting_touches: bool,
    acl_epochs: bool,
    durability: PersistMode,
    native_text_max_bytes: Option<usize>,
    pack_state: std::sync::Mutex<packed::PackState>,
    main_branch_ring: Option<AccessRing>,
}

/// Storage and in-memory read policies for a single vault.
#[derive(Debug, Clone, Copy)]
pub struct VaultOptions {
    /// Applies when creating a vault's blob keyspace.
    pub compress_blobs: bool,
    /// Total bytes of forward read pages retained by this vault. Zero disables caching.
    pub forward_cache_bytes: usize,
    /// Originals longer than this get no normalized text copy, so native text search
    /// (`Pattern::Text`) does not see them. `None` keeps a copy of every UTF-8 original.
    pub native_text_max_bytes: Option<usize>,
    /// Let the main branch hold documents of every scope up to this ring. `None` keeps the
    /// main branch to its own policy (public, global scope only).
    pub main_branch_ring: Option<AccessRing>,
}

impl Default for VaultOptions {
    fn default() -> Self {
        Self {
            compress_blobs: true,
            forward_cache_bytes: 64 * 1024 * 1024,
            native_text_max_bytes: None,
            main_branch_ring: None,
        }
    }
}

#[derive(Default)]
struct GraphWrite<'a> {
    remove: bool,
    source: Option<evidence::Sourcing>,
    profile: Option<(&'a mut BatchTimings, Instant, Instant)>,
    hints: Option<&'a mut history::DenseHints>,
}

impl Vault {
    pub fn open(path: impl AsRef<Path>, durability: PersistMode) -> Result<Self> {
        Self::open_with_options(path, durability, VaultOptions::default())
    }

    /// The policy is applied when the blob keyspace is first created.
    pub fn open_with_blob_compression(
        path: impl AsRef<Path>,
        durability: PersistMode,
        compress_blobs: bool,
    ) -> Result<Self> {
        Self::open_with_options(
            path,
            durability,
            VaultOptions {
                compress_blobs,
                ..VaultOptions::default()
            },
        )
    }

    pub fn open_with_options(
        path: impl AsRef<Path>,
        durability: PersistMode,
        options: VaultOptions,
    ) -> Result<Self> {
        let path = path.as_ref();
        let db = Database::builder(path).open()?;
        let path = path.canonicalize()?;
        let keys = open_keyspaces(&db, options.compress_blobs)?;
        if db.snapshot().get(&keys[META], HEAD)?.is_none() {
            let mut batch = db.batch().durability(Some(durability));
            batch.insert(&keys[META], HEAD, 0_u64.to_be_bytes().to_vec());
            batch.insert(
                &keys[META],
                predicate_index::INDEX_HEAD,
                0_u64.to_be_bytes().to_vec(),
            );
            batch.insert(
                &keys[META],
                predicate_index::TOUCH_HEAD,
                0_u64.to_be_bytes().to_vec(),
            );
            batch.insert(&keys[META], acl::EPOCH_HEAD, 0_u64.to_be_bytes().to_vec());
            batch.insert(&keys[META], NEXT_UID, 1_u64.to_be_bytes().to_vec());
            batch.insert(&keys[META], NEXT_PRED, 1_u32.to_be_bytes().to_vec());
            batch.insert(&keys[META], NEXT_BRANCH, 1_u64.to_be_bytes().to_vec());
            batch.insert(&keys[META], "next_scope", 1_u32.to_be_bytes().to_vec());
            batch.insert(
                &keys[META],
                "min_queryable_rev",
                0_u64.to_be_bytes().to_vec(),
            );
            batch.insert(
                &keys[BRANCHES],
                MAIN.to_be_bytes().to_vec(),
                rkyv::to_bytes::<ArchiveError>(&main_branch(0))?.to_vec(),
            );
            batch.commit()?;
        }
        change_log::prepare(&db, &keys, durability)?;
        projection::prepare(&db, &keys, durability)?;
        let snapshot = db.snapshot();
        let posting_touches =
            predicate_index::aligned_head(&snapshot, &keys, predicate_index::TOUCH_HEAD)?;
        let predicate_index = predicate_index::ready(&snapshot, &keys)?;
        let acl_epochs = predicate_index::aligned_head(&snapshot, &keys, acl::EPOCH_HEAD)?;
        let mut forward_cache = forward_read::ForwardCache::new(options.forward_cache_bytes);
        if posting_touches {
            forward_cache.seed(&snapshot, &keys)?;
        }
        drop(snapshot);
        Ok(Self {
            predicate_index,
            path,
            posting_touches,
            acl_epochs,
            db,
            keys,
            writer: writer::Writer::default(),
            visibility: acl::VisibilityCache::default(),
            series: history::SeriesCache::default(),
            forward_cache,
            durability,
            native_text_max_bytes: options.native_text_max_bytes,
            pack_state: std::sync::Mutex::default(),
            main_branch_ring: options.main_branch_ring,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn disk_space(&self) -> Result<u64> {
        Ok(self.db.disk_space()?)
    }

    pub fn branches_for(&self, context: &ReadContext) -> Result<Vec<BranchRecord>> {
        let mut branches = Vec::new();
        for entry in self.db.snapshot().iter(&self.keys[BRANCHES]) {
            let record = rkyv::from_bytes::<BranchRecord, ArchiveError>(&aligned(&entry.value()?))?;
            if acl::branch_visible(&record, context) {
                branches.push(record);
            }
        }
        Ok(branches)
    }

    pub fn flush(&self) -> Result<()> {
        let _turn = self.writer.lock()?;
        if self.posting_touches {
            forward_read::refresh(self)?;
        }
        for keyspace in self.keys.values() {
            keyspace.rotate_memtable_and_wait()?;
        }
        self.db.persist(PersistMode::SyncAll)?;
        Ok(())
    }

    pub fn snapshot(&self) -> Result<GraphSnapshot<'_>> {
        self.snapshot_on(MAIN, None)
    }

    pub fn snapshot_on(
        &self,
        branch: BranchId,
        revision: Option<RevSeq>,
    ) -> Result<GraphSnapshot<'_>> {
        self.snapshot_for(branch, revision, &ReadContext::default())
    }

    pub fn snapshot_for(
        &self,
        branch: BranchId,
        revision: Option<RevSeq>,
        context: &ReadContext,
    ) -> Result<GraphSnapshot<'_>> {
        let inner = self.db.snapshot();
        let record = history::branch_record(&inner, &self.keys, branch)?;
        if !acl::branch_visible(&record, context) {
            return Err(Error::Invalid("unknown branch"));
        }
        let mut snapshot = GraphSnapshot::open(inner, &self.keys, branch, revision)?;
        snapshot.context = Some(context.clone());
        snapshot.visibility = Some(&self.visibility);
        snapshot.series = Some(&self.series);
        snapshot.forward_cache = Some(&self.forward_cache);
        snapshot.full_branch_access = self.posting_touches;
        snapshot.acl_epochs = self.acl_epochs;
        Ok(snapshot)
    }

    pub fn fork(&self, parent: BranchId, name: &str, premise: &str) -> Result<BranchRecord> {
        self.fork_with_policy(parent, name, premise, None)
    }

    pub fn fork_with_policy(
        &self,
        parent: BranchId,
        name: &str,
        premise: &str,
        policy: Option<BranchPolicy>,
    ) -> Result<BranchRecord> {
        self.create_branch(parent, name, premise, None, policy, None)
    }

    pub fn fork_for_node(
        &self,
        parent: BranchId,
        name: &str,
        premise: &str,
        anchor: Uid,
        policy: Option<BranchPolicy>,
    ) -> Result<BranchRecord> {
        self.create_branch(parent, name, premise, Some(anchor), policy, None)
    }

    /// Authorizes the parent, anchor and child policy under the same writer turn as the fork.
    pub fn fork_for_session(
        &self,
        parent: BranchId,
        name: &str,
        premise: &str,
        anchor_uid: Option<Uid>,
        policy: Option<BranchPolicy>,
        context: &ReadContext,
    ) -> Result<BranchRecord> {
        self.create_branch(parent, name, premise, anchor_uid, policy, Some(context))
    }

    fn create_branch(
        &self,
        parent: BranchId,
        name: &str,
        premise: &str,
        anchor_uid: Option<Uid>,
        policy: Option<BranchPolicy>,
        context: Option<&ReadContext>,
    ) -> Result<BranchRecord> {
        let _turn = self.writer.lock()?;
        if name.trim().is_empty() || premise.trim().is_empty() {
            return Err(Error::Invalid("fork requires a name and premise"));
        }
        let snapshot = self.db.snapshot();
        let parent = history::branch_record(&snapshot, &self.keys, parent)?;
        if context.is_some_and(|c| !acl::branch_visible(&parent, c)) {
            return Err(Error::Invalid("unknown branch"));
        }
        if let Some(uid) = anchor_uid {
            let mut view =
                GraphSnapshot::open(snapshot.clone(), &self.keys, parent.branch_id, None)?;
            view.context = context.cloned();
            if view.node(uid)?.is_none() {
                return Err(Error::Invalid("unknown fork anchor"));
            }
        }
        let branch_id = u64::from_be_bytes(counter(&snapshot, &self.keys, NEXT_BRANCH)?);
        let next_branch = branch_id
            .checked_add(1)
            .ok_or(Error::Exhausted(NEXT_BRANCH))?;
        let revision = next_revision(&snapshot, &self.keys)?;
        let policy = acl::fork_policy(&parent, policy)?;
        let record = BranchRecord {
            branch_id,
            parent_branch: parent.branch_id,
            fork_rev: parent.head_rev,
            head_rev: revision,
            min_queryable_rev: revision,
            merged_into_rev: None,
            name: name.to_owned(),
            premise: premise.to_owned(),
            anchor_uid,
            outcome_note: String::new(),
            state: BranchState::Active,
            branch_ring: policy.ring,
            required_scopes: policy.scopes,
        };
        if context.is_some_and(|c| !acl::branch_visible(&record, c)) {
            return Err(Error::AclBranchViolation);
        }
        let mut batch = self.db.batch().durability(Some(self.durability));
        batch.insert(
            &self.keys[META],
            NEXT_BRANCH,
            next_branch.to_be_bytes().to_vec(),
        );
        self.publish(&mut batch, &record)?;
        batch.commit()?;
        Ok(record)
    }

    pub fn graph_put_batch(&self, input: GraphBatch) -> Result<Commit> {
        self.graph_put_batch_on(MAIN, input)
    }

    pub fn graph_put_batch_on(&self, branch: BranchId, input: GraphBatch) -> Result<Commit> {
        self.apply_edges(branch, input, false, None, None)
            .map(|(commit, _)| commit)
    }

    /// Updates the epistemic envelope on an active branch, keeping UID and blob identity stable.
    pub fn update_node_cognition(
        &self,
        branch: BranchId,
        uid: Uid,
        status: Option<EpistemicStatus>,
        horizon: Option<u8>,
        context: &ReadContext,
    ) -> Result<RevSeq> {
        if status.is_none() && horizon.is_none() {
            return Err(Error::Invalid("node update requires status or horizon"));
        }
        let _turn = self.writer.lock()?;
        let view = self.snapshot_for(branch, None, context)?;
        let mut record = history::branch_record(&view.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        let mut node = view.node(uid)?.ok_or(Error::Invalid("unknown node"))?;
        if !acl::branch_accepts(
            &record,
            node.access_ring,
            node.scope_id,
            self.main_branch_ring,
        ) {
            return Err(Error::AclBranchViolation);
        }
        let status = status.unwrap_or(node.status);
        let horizon = horizon.unwrap_or(node.horizon);
        if (node.status, node.horizon) == (status, horizon) {
            return Ok(record.head_rev);
        }
        node.status = status;
        node.horizon = horizon;
        node.updated_at_ms = timestamp_ms();
        record.head_rev = next_revision(&view.inner, &self.keys)?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        batch.insert(
            &self.keys[NODES],
            revised(&node_key(branch, uid), record.head_rev),
            rkyv::to_bytes::<ArchiveError>(&node)?.to_vec(),
        );
        change_log::stage(
            &mut batch,
            &self.keys,
            branch,
            record.head_rev,
            std::iter::once(uid),
            std::iter::empty(),
        )?;
        self.publish(&mut batch, &record)?;
        batch.commit()?;
        Ok(record.head_rev)
    }

    pub fn graph_put_batch_profiled_on(
        &self,
        branch: BranchId,
        input: GraphBatch,
    ) -> Result<(Commit, BatchTimings)> {
        let mut timings = BatchTimings::default();
        let (commit, _) = self.apply_edges(branch, input, false, Some(&mut timings), None)?;
        Ok((commit, timings))
    }

    pub fn remove_edge_on(
        &self,
        branch: BranchId,
        source: Uid,
        predicate: &str,
        target: Uid,
    ) -> Result<RevSeq> {
        let edge = NewEdge {
            properties: Default::default(),
            source: Endpoint::Existing(source),
            predicate: predicate.to_owned(),
            target: Endpoint::Existing(target),
        };
        let (commit, _) = self.apply_edges(
            branch,
            GraphBatch {
                nodes: vec![],
                edges: vec![edge],
            },
            true,
            None,
            None,
        )?;
        Ok(commit.revision)
    }

    fn stage_predicate(&self, batch: &mut fjall::OwnedWriteBatch, label: &str, id: PredId) {
        batch.insert(&self.keys[PRED], predicate_key(label), id.to_be_bytes());
        let mut key = vec![1];
        key.extend(id.to_be_bytes());
        batch.insert(&self.keys[PRED], key, label.as_bytes());
    }

    fn writable_endpoints(
        &self,
        base: &GraphSnapshot<'_>,
        record: &BranchRecord,
    ) -> Result<RoaringTreemap> {
        if self.posting_touches {
            base.ring_mask(record.branch_ring)
        } else {
            base.access_mask(&ReadContext {
                max_ring: record.branch_ring,
                allowed_scopes: record.required_scopes.clone(),
            })
        }
    }

    fn apply_edges(
        &self,
        branch: BranchId,
        input: GraphBatch,
        remove: bool,
        mut timings: Option<&mut BatchTimings>,
        sourcing: Option<evidence::Sourcing>,
    ) -> Result<(Commit, bool)> {
        let start = timings.as_ref().map(|_| Instant::now());
        let mut fanout = if !remove && sourcing.is_none() {
            compact_fanout::PreparedFanout::from_batch(&input)
        } else {
            None
        };
        if let Some(prepared) = &mut fanout {
            prepared.precheck_endpoints(self, branch);
        }
        let waiting = start.map(|_| Instant::now());
        let mut turn = self.writer.lock()?;
        let acquired = waiting.map(|_| Instant::now());
        let mut base = GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, None)?;
        base.series = Some(&self.series);
        if let Some(fanout) = fanout
            && let Some(commit) =
                self.try_compact_fanout(&base, &fanout, timings.as_deref_mut().zip(acquired))?
        {
            drop(turn);
            // The input owns a predicate string per edge. Freeing the caller's
            // allocations is not part of publication and can run alongside the next writer.
            drop(input);
            if let (Some(t), Some(start), Some(waiting), Some(acquired)) =
                (timings, start, waiting, acquired)
            {
                t.writer_wait = acquired - waiting;
                t.prepare += waiting - start;
            }
            return Ok((commit, true));
        }
        let result = self.apply_graph(
            base,
            input,
            GraphWrite {
                remove,
                source: sourcing,
                hints: Some(&mut turn.hints),
                profile: timings
                    .as_deref_mut()
                    .zip(waiting)
                    .zip(acquired)
                    .map(|((stats, waiting), acquired)| (stats, waiting, acquired)),
            },
            |_, _| Ok(()),
        );
        if result.is_err() {
            turn.hints.clear();
        }
        if let (Some(t), Some(start), Some(waiting)) = (timings, start, waiting) {
            t.prepare += waiting - start;
        }
        result
    }

    fn apply_graph(
        &self,
        base: GraphSnapshot<'_>,
        input: GraphBatch,
        options: GraphWrite<'_>,
        stage: impl FnOnce(&mut fjall::OwnedWriteBatch, &Commit) -> Result<()>,
    ) -> Result<(Commit, bool)> {
        let GraphWrite {
            remove,
            source: sourcing,
            profile,
            mut hints,
        } = options;
        let branch = base.branch_id();
        let mut record = history::branch_record(&base.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        if input.nodes.is_empty() && input.edges.is_empty() {
            return Err(Error::Invalid("empty graph batch"));
        }

        if let Some(sourcing) = &sourcing {
            if let Some(commit) = sourcing.previous_commit(&base)? {
                return Ok((commit, false));
            }
            sourcing.validate(&base, &record, self.main_branch_ring)?;
        }

        let revision = next_revision(&base.inner, &self.keys)?;
        let mut next_uid = u64::from_be_bytes(counter(&base.inner, &self.keys, NEXT_UID)?);
        let first_new_pred = u32::from_be_bytes(counter(&base.inner, &self.keys, NEXT_PRED)?);
        let mut next_pred = first_new_pred;
        let capacity = input
            .nodes
            .len()
            .saturating_mul(3)
            .saturating_add(input.edges.len().saturating_mul(3))
            .saturating_add(12);
        let mut batch = fjall::OwnedWriteBatch::with_capacity(self.db.clone(), capacity)
            .durability(Some(self.durability));
        let mut nodes = Vec::with_capacity(input.nodes.len());
        let mut blobs = BTreeSet::new();
        let mut normalized = BTreeSet::new();
        let timestamp = timestamp_ms();
        let mut access_postings = BTreeMap::<_, RoaringTreemap>::new();

        for node in input.nodes {
            if node.kind.trim().is_empty() {
                return Err(Error::Invalid("node kind is empty"));
            }
            if !acl::branch_accepts(
                &record,
                node.access_ring,
                node.scope_id,
                self.main_branch_ring,
            ) {
                return Err(Error::AclBranchViolation);
            }
            let uid = next_uid;
            next_uid = next_uid.checked_add(1).ok_or(Error::Exhausted(NEXT_UID))?;
            let kind = text::canonical_label(&node.kind);
            let indexed = self
                .native_text_max_bytes
                .is_none_or(|limit| node.original.len() <= limit);
            let text_record = if indexed {
                text::normalized(&kind, &node.original)
            } else {
                None
            };
            let norm_text_id = if let Some((id, record)) = text_record {
                if normalized.insert(id) && !base.inner.contains_key(&self.keys[TEXT], id)? {
                    batch.insert(
                        &self.keys[TEXT],
                        id.to_vec(),
                        rkyv::to_bytes::<ArchiveError>(&record)?.to_vec(),
                    );
                }
                Some(id)
            } else {
                None
            };
            let hash = *blake3::hash(&node.original).as_bytes();
            if blobs.insert(hash)
                && !base.inner.contains_key(&self.keys[BLOBS], hash)?
                && !base.inner.contains_key(&self.keys[PACKED], hash)?
            {
                let record = RawBlobRecord {
                    raw_blake3: hash,
                    original_len: node.original.len() as u64,
                    media_hint: String::new(),
                    raw_bytes: node.original,
                };
                batch.insert(
                    &self.keys[BLOBS],
                    hash.to_vec(),
                    rkyv::to_bytes::<ArchiveError>(&record)?.to_vec(),
                );
            }
            let envelope = NodeEnvelope {
                raw_blob_id: hash,
                norm_text_id,
                kind,
                horizon: node.horizon,
                status: node.status,
                access_ring: node.access_ring,
                scope_id: node.scope_id,
                updated_at_ms: timestamp,
                is_deleted: false,
            };
            batch.insert(
                &self.keys[NODES],
                revised(&node_key(branch, uid), revision),
                rkyv::to_bytes::<ArchiveError>(&envelope)?.to_vec(),
            );
            access_postings
                .entry((0, u32::from(node.access_ring as u8)))
                .or_default()
                .insert(uid);
            access_postings
                .entry((1, node.scope_id))
                .or_default()
                .insert(uid);
            nodes.push(uid);
        }

        let existing = if input.edges.iter().any(|edge| {
            matches!(edge.source, Endpoint::Existing(_))
                || matches!(edge.target, Endpoint::Existing(_))
        }) {
            self.writable_endpoints(&base, &record)?
        } else {
            RoaringTreemap::new()
        };
        let mut predicates = BTreeMap::new();
        let mut canonical_predicates = BTreeMap::new();
        let mut forward = BTreeMap::<_, RoaringTreemap>::new();
        // Fan-out to an ordered set shares one reverse bitmap.
        let fanout = input
            .edges
            .first()
            .filter(|first| {
                input.edges.len() >= 128
                    && input.edges.windows(2).all(|pair| {
                        matches!(
                            (pair[0].target, pair[1].target),
                            (Endpoint::Existing(a), Endpoint::Existing(b)) if a < b
                        )
                    })
                    && input.edges.iter().all(|edge| {
                        edge.source == first.source && edge.predicate == first.predicate
                    })
            })
            .map(|first| resolve_endpoint(&existing, &nodes, first.source))
            .transpose()?
            .map(|uid| RoaringTreemap::from_iter([uid]));
        let mut ordered_reverse = Vec::new();
        let mut reverse = BTreeMap::<_, RoaringTreemap>::new();
        let meta = EdgeMeta {
            status: EpistemicStatus::Extracted,
            weight_cost: 0.0,
            confidence: 100,
            attrs_json: Vec::new(),
            updated_at_ms: timestamp,
            is_deleted: remove,
        };
        let encoded_meta = fjall::UserValue::from(rkyv::to_bytes::<ArchiveError>(&meta)?.to_vec());
        let default_properties = arco_proto::EdgeProperties::default();
        let mut custom_edges = BTreeSet::new();
        let mut preserved_approvals = Vec::new();
        let mut previous_edges = history::EdgeReader::new(&base);
        for (index, edge) in input.edges.into_iter().enumerate() {
            let mut properties = edge.properties;
            let custom = properties != default_properties;
            if custom {
                validate_edge_properties(&properties, sourcing.is_some())?;
            }
            let predicate = if let Some(id) = predicates.get(&edge.predicate).copied() {
                id
            } else {
                let label = text::canonical_label(&edge.predicate);
                if label.trim().is_empty() || label.len() >= u16::MAX as usize {
                    return Err(Error::Invalid("invalid predicate length"));
                }
                let id = if let Some(id) = canonical_predicates.get(&label).copied() {
                    id
                } else {
                    let id = if let Some(id) = base.canonical_predicate_id(&label)? {
                        id
                    } else {
                        let id = next_pred;
                        next_pred = next_pred
                            .checked_add(1)
                            .ok_or(Error::Exhausted(NEXT_PRED))?;
                        self.stage_predicate(&mut batch, &label, id);
                        id
                    };
                    canonical_predicates.insert(label, id);
                    id
                };
                predicates.insert(edge.predicate, id);
                id
            };
            let from = resolve_endpoint(&existing, &nodes, edge.source)?;
            let to = resolve_endpoint(&existing, &nodes, edge.target)?;
            if remove
                && !base
                    .adjacency(FORWARD, predicate, from, &base.lineage)?
                    .contains(to)
            {
                return Err(Error::Invalid("edge is not present"));
            }
            if !forward.entry((predicate, from)).or_default().insert(to) {
                if sourcing.is_some() || custom || custom_edges.contains(&(from, predicate, to)) {
                    return Err(Error::Invalid("duplicate edge with metadata"));
                }
                continue;
            }
            if custom {
                custom_edges.insert((from, predicate, to));
            }
            let citation = sourcing
                .as_ref()
                .map(|s| s.citation_at(index, base.revision()));
            if !remove
                && predicate < first_new_pred
                && matches!(
                    (edge.source, edge.target),
                    (Endpoint::Existing(_), Endpoint::Existing(_))
                )
                && let Some(previous) = previous_edges.read((from, predicate, to))?
                && evidence::preserve_approval(
                    previous,
                    &mut properties,
                    citation.as_ref(),
                    custom,
                )?
            {
                preserved_approvals.push((predicate, from, to));
                continue;
            }
            if let Some(source) = &fanout {
                ordered_reverse.push(((predicate, to), Cow::Borrowed(source)));
            } else {
                reverse.entry((predicate, to)).or_default().insert(from);
            }
            let key = storage::edge_key(branch, predicate, from, to);
            let value = if custom || citation.is_some() {
                let attrs_json = match citation {
                    Some(record) => record.encode(),
                    None => properties.attrs_json,
                };
                let metadata = EdgeMeta {
                    status: properties.status,
                    weight_cost: properties.weight_cost,
                    confidence: properties.confidence,
                    attrs_json,
                    ..meta
                };
                rkyv::to_bytes::<ArchiveError>(&metadata)?.to_vec().into()
            } else {
                encoded_meta.clone()
            };
            batch.insert(&self.keys[EDGES], revised(&key, revision), value);
        }

        // Keep preserved triples in the per-batch duplicate check above, but never
        // journal them as changes or write another copy of their approval.
        for (predicate, from, to) in preserved_approvals {
            let group = (predicate, from);
            let targets = forward.get_mut(&group).expect("recorded input edge");
            targets.remove(to);
            if targets.is_empty() {
                forward.remove(&group);
            }
        }
        if forward.is_empty() && nodes.is_empty() {
            let commit = Commit {
                revision: base.revision(),
                nodes,
            };
            if let Some(sourcing) = &sourcing {
                // A distinct request can match existing approvals. Subsequent
                // exact retries must return the same receipt after other writes.
                sourcing.record(&mut batch, &self.keys, &commit)?;
                batch.commit()?;
            }
            if let Some((timings, waiting, acquired)) = profile {
                // A profiled ordinary replay did the checks under the writer
                // turn and submitted no posting or storage commit.
                timings.writer_wait = acquired - waiting;
                timings.prepare = acquired.elapsed();
            }
            return Ok((commit, false));
        }

        let prepared = profile.as_ref().map(|_| Instant::now());
        let mut predicate_changes =
            predicate_index::PredicateChanges::new(self.predicate_index, self.posting_touches);
        change_log::stage(
            &mut batch,
            &self.keys,
            branch,
            revision,
            nodes.iter().copied(),
            forward.iter().flat_map(|(&(pred, src), destinations)| {
                destinations.iter().map(move |dst| (src, pred, dst))
            }),
        )?;
        let forward = forward
            .into_iter()
            .map(|(key, bitmap)| (key, Cow::Owned(bitmap)))
            .collect();
        let reverse = if fanout.is_some() {
            ordered_reverse
        } else {
            reverse
                .into_iter()
                .map(|(key, bitmap)| (key, Cow::Owned(bitmap)))
                .collect()
        };
        for (space, postings) in [(FORWARD, forward), (REVERSE, reverse)] {
            base.for_each_posting_patch(
                space,
                postings,
                remove,
                &mut hints,
                |predicate, uid, added, removed, patch| {
                    if space == FORWARD {
                        predicate_changes.record(&base, predicate, uid, added, removed)?;
                    }
                    batch.insert(
                        &self.keys[space],
                        revised(&posting_key(branch, predicate, uid), revision),
                        patch,
                    );
                    Ok(())
                },
            )?;
        }

        predicate_changes.stage(&mut batch, &base, branch, revision)?;

        if self.acl_epochs && !access_postings.is_empty() {
            acl::stage_epoch(&mut batch, &self.keys, branch, revision);
        }
        for ((dimension, value), added) in access_postings {
            let prefix = acl::access_key(branch, dimension, value);
            batch.insert(
                &self.keys[ACL],
                revised(&prefix, revision),
                base.acl_series_patch(&prefix, revision, &added, &RoaringTreemap::new())?,
            );
        }

        batch.insert(&self.keys[META], NEXT_UID, next_uid.to_be_bytes().to_vec());
        batch.insert(
            &self.keys[META],
            NEXT_PRED,
            next_pred.to_be_bytes().to_vec(),
        );
        let commit = Commit { revision, nodes };
        if let Some(sourcing) = &sourcing {
            sourcing.record(&mut batch, &self.keys, &commit)?;
        }
        stage(&mut batch, &commit)?;
        record.head_rev = revision;
        self.publish(&mut batch, &record)?;
        let staged = profile.as_ref().map(|_| Instant::now());
        batch.commit()?;
        if let (Some((timings, begun, acquired)), Some(prepared), Some(staged)) =
            (profile, prepared, staged)
        {
            *timings = BatchTimings {
                writer_wait: acquired - begun,
                prepare: prepared - acquired,
                postings: staged - prepared,
                commit: staged.elapsed(),
            };
        }
        Ok((commit, true))
    }
}

pub struct GraphSnapshot<'a> {
    inner: Snapshot,
    revision: RevSeq,
    catalog_revision: RevSeq,
    lineage: Vec<(BranchId, RevSeq)>,
    context: Option<ReadContext>,
    visibility: Option<&'a acl::VisibilityCache>,
    series: Option<&'a history::SeriesCache>,
    full_branch_access: bool,
    acl_epochs: bool,
    forward_cache: Option<&'a forward_read::ForwardCache>,
    keys: &'a Keyspaces,
}

impl GraphSnapshot<'_> {
    pub fn branch_id(&self) -> BranchId {
        self.lineage.last().map_or(MAIN, |(branch, _)| *branch)
    }

    pub fn revision(&self) -> RevSeq {
        self.revision
    }

    pub fn node(&self, uid: Uid) -> Result<Option<NodeEnvelope>> {
        Ok(self.stored_node(uid)?.filter(|node| {
            self.context
                .as_ref()
                .is_none_or(|context| acl::node_visible(node, context))
        }))
    }

    /// Resolve tombstones and branch inheritance before applying session ACLs.
    fn stored_node(&self, uid: Uid) -> Result<Option<NodeEnvelope>> {
        for &(branch, revision) in self.lineage.iter().rev() {
            if let Some(bytes) = latest(
                &self.inner,
                &self.keys[NODES],
                &node_key(branch, uid),
                revision,
            )? {
                let node = rkyv::from_bytes::<NodeEnvelope, ArchiveError>(&aligned(&bytes))?;
                return Ok((!node.is_deleted).then_some(node));
            }
        }
        Ok(None)
    }

    pub fn original(&self, uid: Uid) -> Result<Option<Vec<u8>>> {
        let Some(node) = self.node(uid)? else {
            return Ok(None);
        };
        let id = node.raw_blob_id;
        if let Some(value) = self.inner.get(&self.keys[PACKED], id)? {
            return packed::decode(&value, &id).map(Some);
        }
        let bytes = self
            .inner
            .get(&self.keys[BLOBS], id)?
            .ok_or(Error::Corrupt("node references a missing blob"))?;
        packed::unpack_record(&bytes, &id).map(Some)
    }

    pub fn normalized_text(&self, uid: Uid) -> Result<Option<NormTextRecord>> {
        let Some(id) = self.node(uid)?.and_then(|node| node.norm_text_id) else {
            return Ok(None);
        };
        let bytes = self
            .inner
            .get(&self.keys[TEXT], id)?
            .ok_or(Error::Corrupt("node references missing normalized text"))?;
        Ok(Some(rkyv::from_bytes::<NormTextRecord, ArchiveError>(
            &aligned(&bytes),
        )?))
    }

    pub fn outgoing(&self, uid: Uid, predicate: &str) -> Result<RoaringTreemap> {
        self.postings(FORWARD, uid, predicate)
    }

    pub fn incoming(&self, uid: Uid, predicate: &str) -> Result<RoaringTreemap> {
        self.postings(REVERSE, uid, predicate)
    }

    fn predicate_id(&self, predicate: &str) -> Result<Option<PredId>> {
        let predicate = text::canonical_label(predicate);
        if predicate.len() >= u16::MAX as usize {
            // The native dictionary cannot contain this name. The projection index
            // accepts arbitrary UTF-8 predicates through its fixed-width digest.
            return Ok(None);
        }
        self.canonical_predicate_id(&predicate)
    }

    fn canonical_predicate_id(&self, predicate: &str) -> Result<Option<PredId>> {
        self.inner
            .get(&self.keys[PRED], predicate_key(predicate))?
            .map(|value| number(&value).map(u32::from_be_bytes))
            .transpose()
    }

    fn postings(&self, space: &str, uid: Uid, predicate: &str) -> Result<RoaringTreemap> {
        let native_predicate = self.predicate_id(predicate)?;
        let native = |pred| self.adjacency(space, pred, uid, &self.lineage);
        if self.context.is_none() {
            return native_predicate
                .map(native)
                .transpose()
                .map(Option::unwrap_or_default);
        }
        let visibility = self.read_visibility()?;
        let visible = &visibility.bitmap;
        if !visible.contains(uid) {
            return Ok(RoaringTreemap::new());
        }
        let mut result = native_predicate
            .map(native)
            .transpose()?
            .unwrap_or_default()
            & visible;
        let direction = if space == FORWARD {
            arco_proto::Direction::Forward
        } else {
            arco_proto::Direction::Reverse
        };
        result |=
            self.projected_neighbors(uid, &text::canonical_label(predicate), direction, visible)?;
        Ok(result)
    }
}

fn main_branch(revision: RevSeq) -> BranchRecord {
    BranchRecord {
        branch_id: MAIN,
        parent_branch: MAIN,
        fork_rev: 0,
        head_rev: revision,
        min_queryable_rev: 0,
        merged_into_rev: None,
        name: "main".into(),
        premise: String::new(),
        anchor_uid: None,
        outcome_note: String::new(),
        state: BranchState::Active,
        branch_ring: AccessRing::Public,
        required_scopes: Vec::new(),
    }
}

fn counter<const N: usize>(snapshot: &Snapshot, keys: &Keyspaces, name: &str) -> Result<[u8; N]> {
    let value = snapshot
        .get(&keys[META], name)?
        .ok_or(Error::Corrupt("missing counter"))?;
    number(&value)
}

fn predicate_key(name: &str) -> Vec<u8> {
    let mut key = Vec::with_capacity(name.len() + 1);
    key.push(0);
    key.extend(name.as_bytes());
    key
}

fn aligned(bytes: &[u8]) -> AlignedVec<16> {
    let mut result = AlignedVec::with_capacity(bytes.len());
    result.extend_from_slice(bytes);
    result
}

fn resolve_endpoint(existing: &RoaringTreemap, new: &[Uid], endpoint: Endpoint) -> Result<Uid> {
    match endpoint {
        Endpoint::Existing(uid) if existing.contains(uid) => Ok(uid),
        Endpoint::New(index) => new
            .get(index)
            .copied()
            .ok_or(Error::Invalid("unknown batch node")),
        Endpoint::Existing(_) => Err(Error::Invalid("unknown persisted node")),
    }
}

fn next_revision(snapshot: &Snapshot, keys: &Keyspaces) -> Result<RevSeq> {
    u64::from_be_bytes(counter(snapshot, keys, HEAD)?)
        .checked_add(1)
        .ok_or(Error::Exhausted(HEAD))
}

impl Vault {
    fn publish(&self, batch: &mut fjall::OwnedWriteBatch, branch: &BranchRecord) -> Result<()> {
        let keys = &self.keys;
        if self.predicate_index {
            batch.insert(
                &keys[META],
                predicate_index::INDEX_HEAD,
                branch.head_rev.to_be_bytes().to_vec(),
            );
        }
        if self.posting_touches {
            batch.insert(
                &keys[META],
                predicate_index::TOUCH_HEAD,
                branch.head_rev.to_be_bytes().to_vec(),
            );
        }
        if self.acl_epochs {
            batch.insert(&keys[META], acl::EPOCH_HEAD, branch.head_rev.to_be_bytes());
        }
        batch.insert(
            &keys[META],
            change_log::LOG_HEAD,
            branch.head_rev.to_be_bytes(),
        );
        projection::publish_head(batch, keys, branch.head_rev);
        batch.insert(&keys[META], HEAD, branch.head_rev.to_be_bytes().to_vec());
        retention::stage_time(batch, keys, branch.head_rev);
        batch.insert(
            &keys[BRANCHES],
            branch.branch_id.to_be_bytes().to_vec(),
            rkyv::to_bytes::<ArchiveError>(branch)?.to_vec(),
        );
        Ok(())
    }
}

fn timestamp_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

impl Error {
    /// The vault directory is held by another process (Fjall's lock file).
    pub fn is_locked(&self) -> bool {
        matches!(self, Error::Storage(fjall::Error::Locked))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_proto::NewNode;

    #[test]
    fn originals_round_trip_from_flushed_lz4_blocks() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let markdown = b"\xef\xbb\xbfCafe\xcc\x81  \r\n\tindent\n";
        let canonical = "Café\nindent\n";
        let gzip = [
            31, 139, 8, 0, 0, 0, 0, 0, 2, 3, 43, 73, 173, 40, 225, 2, 0, 137, 161, 28, 189, 5, 0,
            0, 0,
        ];
        let mut seed = 0x7654_3210u32;
        let high_entropy: Vec<_> = (0..16384)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        let fixtures: Vec<&[u8]> = vec![
            markdown,
            canonical.as_bytes(),
            br#"{"name":"Arco","value":42}"#,
            b"nome,valore\r\nArco,42\r\n",
            &gzip,
            &high_entropy,
        ];
        let uids;
        {
            let vault = Vault::open(folder.path(), PersistMode::SyncAll)?;
            uids = vault
                .graph_put_batch(GraphBatch {
                    nodes: fixtures
                        .iter()
                        .map(|&bytes| NewNode::public("artifact", bytes))
                        .collect(),
                    edges: vec![],
                })?
                .nodes;
            vault.keys[BLOBS].rotate_memtable_and_wait()?;
            vault.keys[TEXT].rotate_memtable_and_wait()?;
        }
        let vault = Vault::open(folder.path(), PersistMode::SyncAll)?;
        let snapshot = vault.snapshot()?;
        for (uid, original) in uids.iter().zip(fixtures) {
            assert_eq!(snapshot.original(*uid)?.as_deref(), Some(original));
        }
        let one = snapshot.node(uids[0])?.unwrap();
        let two = snapshot.node(uids[1])?.unwrap();
        assert_ne!(one.raw_blob_id, two.raw_blob_id);
        assert_eq!(one.norm_text_id, two.norm_text_id);
        assert_eq!(
            snapshot.normalized_text(uids[0])?.unwrap().normalized_body,
            canonical
        );
        assert!(snapshot.normalized_text(uids[4])?.is_none());
        Ok(())
    }
}
