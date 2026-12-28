//! Opening a vault with its options, its branches and their policies, the snapshots it
//! reads from, and publishing a branch's new head.
use std::path::Path;

use arco_proto::{
    AccessRing, BranchId, BranchPolicy, BranchRecord, BranchState, NodeEnvelope, ReadContext,
    RevSeq, Uid,
};
use fjall::{Database, PersistMode, Readable};
use rkyv::rancor::Error as ArchiveError;

use crate::storage::{BRANCHES, CORPUS, META, NODES, number, open_keyspaces};

/// How many names a refused shared zone gives in its error (E-94e0b29d0a08).
const SHARED_ZONE_NAMES: usize = 20;
use crate::{
    Error, GraphSnapshot, HEAD, MAIN, NEXT_BRANCH, NEXT_PRED, NEXT_UID, Result, Vault, acl,
    aligned, change_log, counter, forward_read, history, main_branch, next_revision,
    predicate_index, projection, retention, writer,
};

const LAYER_COPY: &str = "layer_copy";
const LAYER_RETIRED: &str = "layer_retired";
/// The mark that changes when history is removed: see [`Vault::purges`].
pub(crate) const PURGES: &str = "purges";

/// Storage and in-memory read policies for a single vault.
/// Default of [`VaultOptions::block_cache_bytes`]: 64 MiB. Vaults created from G10 have small
/// index and filter blocks and are fast with less; an older large vault is rebuilt instead.
pub const DEFAULT_BLOCK_CACHE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct VaultOptions {
    /// Applies when creating a vault's blob keyspace.
    pub compress_blobs: bool,
    /// Total bytes of forward read pages retained by this vault. Zero disables caching.
    pub forward_cache_bytes: usize,
    /// Originals longer than this get no normalized text copy, so native text search
    /// (`Pattern::Text`) does not see them. `None` keeps a copy of every UTF-8 original.
    pub native_text_max_bytes: Option<usize>,
    /// Read the set of active document versions in full at every new revision instead of
    /// updating the one of an earlier revision. For comparing the two.
    pub full_active_set_recompute: bool,
    /// Let the main branch hold documents of every scope up to this ring. `None` keeps the
    /// main branch to its own policy (public, global scope only).
    pub main_branch_ring: Option<AccessRing>,
    /// K2: the vault is the shared zone of a project (`<progetto>.condivisa`). Every write, every
    /// branch and the main branch stay at Public or Operational.
    pub shared_zone: bool,
    /// Bytes of Fjall's block cache for this vault (G10). Memory is taken only by the blocks
    /// read. Fjall splits the cache in shards (four per thread), and a block larger than a
    /// shard is never kept: with the 32 MiB of Fjall's default, the whole index and filter
    /// blocks of a large table are read from disk at every point read.
    pub block_cache_bytes: u64,
}

impl Default for VaultOptions {
    fn default() -> Self {
        Self {
            compress_blobs: true,
            forward_cache_bytes: 64 * 1024 * 1024,
            native_text_max_bytes: None,
            full_active_set_recompute: false,
            main_branch_ring: None,
            shared_zone: false,
            block_cache_bytes: DEFAULT_BLOCK_CACHE_BYTES,
        }
    }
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

    /// Retirements a copy of a layer received for keys it never held, with when each was made:
    /// there is no node to retire, and its export must still carry them.
    /// 0 in a vault never purged nor restored; it grows at every purge and at a restore from
    /// a backup, without a new revision. It is not a count: who keeps what it has read keeps
    /// it only while this number and the revision are the ones it saw.
    pub fn purges(&self) -> Result<u64> {
        let Some(value) = self.db.snapshot().get(&self.keys[META], PURGES)? else {
            return Ok(0);
        };
        let bytes = <[u8; 8]>::try_from(&*value)
            .map_err(|_| Error::Invalid("the purges mark is damaged"))?;
        Ok(u64::from_be_bytes(bytes))
    }

    /// The mark after one more removal: above the last one and not below the time, so a copy
    /// restored from a backup does not give again a number already seen.
    pub(crate) fn next_purges(&self) -> Result<u64> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| u64::try_from(time.as_millis()).unwrap_or(0));
        Ok(self.purges()?.saturating_add(1).max(now))
    }

    pub(crate) fn mark_restored(&self) -> Result<()> {
        let mut batch = self.db.batch().durability(Some(PersistMode::SyncAll));
        batch.insert(&self.keys[META], PURGES, self.next_purges()?.to_be_bytes());
        batch.commit()?;
        Ok(())
    }

    pub fn layer_retired(&self) -> Result<Vec<(String, i64)>> {
        let Some(value) = self.db.snapshot().get(&self.keys[META], LAYER_RETIRED)? else {
            return Ok(Vec::new());
        };
        Ok(String::from_utf8_lossy(&value)
            .lines()
            .filter_map(|line| line.rsplit_once('\t'))
            .filter_map(|(key, when)| Some((key.to_owned(), when.parse().ok()?)))
            .collect())
    }

    /// Replaces that list; on disk when this returns.
    pub fn set_layer_retired(&self, retired: &[(String, i64)]) -> Result<()> {
        if self.layer_retired()? == retired {
            return Ok(());
        }
        let text: String = retired
            .iter()
            .map(|(key, when)| format!("{key}\t{when}\n"))
            .collect();
        let mut batch = self.db.batch().durability(Some(PersistMode::SyncAll));
        batch.insert(&self.keys[META], LAYER_RETIRED, text.into_bytes());
        batch.commit()?;
        Ok(())
    }

    /// The mark of the copy of a knowledge layer that this computer does not publish: the
    /// layer and the notebook where to write instead. It lives in the data, so it follows the
    /// vault under any name and folder. This crate does not enforce it: the service does.
    pub fn layer_copy(&self) -> Result<Option<(String, String)>> {
        let Some(value) = self.db.snapshot().get(&self.keys[META], LAYER_COPY)? else {
            return Ok(None);
        };
        let text = String::from_utf8_lossy(&value);
        let (layer, notebook) = text.split_once('\n').unwrap_or((&text, ""));
        Ok(Some((layer.to_owned(), notebook.to_owned())))
    }

    /// Writes the mark, or takes it away with `None`; on disk when this returns.
    pub fn mark_layer_copy(&self, copy: Option<(&str, &str)>) -> Result<()> {
        let wanted = copy.map(|(layer, notebook)| (layer.to_owned(), notebook.to_owned()));
        if self.layer_copy()? == wanted {
            return Ok(());
        }
        let mut batch = self.db.batch().durability(Some(PersistMode::SyncAll));
        match copy {
            Some((layer, notebook)) => batch.insert(
                &self.keys[META],
                LAYER_COPY,
                format!("{layer}\n{notebook}").into_bytes(),
            ),
            None => batch.remove(&self.keys[META], LAYER_COPY),
        }
        batch.commit()?;
        Ok(())
    }

    pub fn open_with_options(
        path: impl AsRef<Path>,
        durability: PersistMode,
        options: VaultOptions,
    ) -> Result<Self> {
        let path = path.as_ref();
        let db = Database::builder(path)
            .cache_size(options.block_cache_bytes.max(1))
            .open()?;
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
            active_cache: crate::fields::ActiveCache::new(options.full_active_set_recompute),
            forward_cache,
            durability,
            native_text_max_bytes: options.native_text_max_bytes,
            pack_state: std::sync::Mutex::default(),
            main_branch_ring: options.main_branch_ring,
            ring_ceiling: options.shared_zone.then_some(crate::SHARED_ZONE_CEILING),
        })
        .and_then(|vault| {
            vault.check_shared_zone()?;
            Ok(vault)
        })
    }

    /// A shared zone refuses a main branch, or a branch already in the vault, above Operational.
    fn check_shared_zone(&self) -> Result<()> {
        let Some(ceiling) = self.ring_ceiling else {
            return Ok(());
        };
        if let Some(ring) = self.main_branch_ring.filter(|ring| *ring > ceiling) {
            return Err(Error::SharedZoneRing { ring });
        }
        let snapshot = self.db.snapshot();
        for entry in snapshot.iter(&self.keys[BRANCHES]) {
            let (_, value) = entry.into_inner()?;
            let record = rkyv::from_bytes::<BranchRecord, ArchiveError>(&aligned(&value))?;
            if record.branch_ring > ceiling {
                return Err(Error::SharedZoneRing {
                    ring: record.branch_ring,
                });
            }
        }
        let (count, names) = self.scan_above(&snapshot, ceiling)?;
        if count == 0 {
            return Ok(());
        }
        Err(Error::SharedZoneHolds { count, names })
    }

    /// K3a (coord-01, 1672471f): how many documents or nodes are above Operational, in any
    /// branch or revision, deleted ones too, and the first 20 names. Edges have no ring of their
    /// own: an edge is above Operational through a node it touches, which this counts.
    pub fn above_operational(&self) -> Result<(usize, Vec<String>)> {
        self.scan_above(&self.db.snapshot(), crate::SHARED_ZONE_CEILING)
    }

    /// K3c: how many nodes the vault holds, in every branch and revision, deleted ones too,
    /// besides the documents whose key starts with `reserved` (the vault's own: project, register).
    /// A discarded branch does not count: what it held never reached main, and a failed import
    /// discards its staging branch.
    pub fn nodes_besides(&self, reserved: &str) -> Result<usize> {
        let snapshot = self.db.snapshot();
        let mut own = std::collections::BTreeSet::new();
        for entry in snapshot.prefix(&self.keys[CORPUS], [crate::corpus::DOCUMENT]) {
            let (_, value) = entry.into_inner()?;
            let document =
                rkyv::from_bytes::<crate::corpus::CorpusDocument, ArchiveError>(&aligned(&value))?;
            if document.key.starts_with(reserved) {
                own.insert(document.uid);
            }
        }
        let mut others = std::collections::BTreeSet::new();
        let mut states = std::collections::BTreeMap::new();
        for entry in snapshot.iter(&self.keys[NODES]) {
            let (key, _) = entry.into_inner()?;
            let branch = BranchId::from_be_bytes(number(&key[0..8])?);
            let state = match states.get(&branch) {
                Some(state) => *state,
                None => {
                    let state = history::branch_record(&snapshot, &self.keys, branch)?.state;
                    states.insert(branch, state);
                    state
                }
            };
            let uid = Uid::from_be_bytes(number(&key[8..16])?);
            if state != BranchState::Discarded && !own.contains(&uid) {
                others.insert(uid);
            }
        }
        Ok(others.len())
    }

    /// E-94e0b29d0a08: every version of every node, in every branch, deleted ones too.
    /// Documents have their node, so this sees documents, nodes and old revisions alike.
    fn scan_above(
        &self,
        snapshot: &fjall::Snapshot,
        ceiling: AccessRing,
    ) -> Result<(usize, Vec<String>)> {
        let mut above = std::collections::BTreeSet::new();
        for entry in snapshot.iter(&self.keys[NODES]) {
            let (key, value) = entry.into_inner()?;
            let node = rkyv::from_bytes::<NodeEnvelope, ArchiveError>(&aligned(&value))?;
            if node.access_ring > ceiling {
                above.insert(Uid::from_be_bytes(number(&key[8..16])?));
            }
        }
        if above.is_empty() {
            return Ok((0, Vec::new()));
        }
        Ok((
            above.len(),
            self.names_of(snapshot, &above, SHARED_ZONE_NAMES)?,
        ))
    }

    /// Up to `limit` names for these nodes, in UID order: a document key, a node key, or the UID.
    fn names_of(
        &self,
        snapshot: &fjall::Snapshot,
        uids: &std::collections::BTreeSet<Uid>,
        limit: usize,
    ) -> Result<Vec<String>> {
        let wanted: std::collections::BTreeSet<Uid> = uids.iter().copied().take(limit).collect();
        let mut names = std::collections::BTreeMap::new();
        for entry in snapshot.prefix(&self.keys[CORPUS], [crate::corpus::DOCUMENT]) {
            let (_, value) = entry.into_inner()?;
            let document =
                rkyv::from_bytes::<crate::corpus::CorpusDocument, ArchiveError>(&aligned(&value))?;
            if wanted.contains(&document.uid) {
                names.insert(document.uid, document.key);
            }
        }
        for entry in snapshot.prefix(&self.keys[CORPUS], [crate::node_keys::KEY_OF_NODE]) {
            let (key, value) = entry.into_inner()?;
            let uid = Uid::from_be_bytes(number(&key[33..41])?);
            if wanted.contains(&uid) && !names.contains_key(&uid) {
                names.insert(uid, String::from_utf8_lossy(&value).into_owned());
            }
        }
        Ok(wanted
            .into_iter()
            .map(|uid| names.remove(&uid).unwrap_or_else(|| format!("uid {uid}")))
            .collect())
    }

    /// K2: in a shared zone a write above Operational is refused, with its own error, before the
    /// branch policy is looked at.
    pub(crate) fn zone_accepts(&self, ring: AccessRing) -> Result<()> {
        match self.ring_ceiling {
            Some(ceiling) if ring > ceiling => Err(Error::SharedZoneRing { ring }),
            _ => Ok(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn disk_space(&self) -> Result<u64> {
        Ok(self.db.disk_space()?)
    }

    /// Bytes of the block cache this vault was opened with (G10, `block_cache_bytes`).
    pub fn block_cache_capacity(&self) -> u64 {
        self.db.cache_capacity()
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
        let active_generation = self.active_cache.generation();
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
        snapshot.active_cache = Some(&self.active_cache);
        snapshot.active_generation = active_generation;
        // A closed branch policy bounds the scopes in its monotone lineage. An open main
        // admits scopes outside that record, inherited by its forks as well: use ACL masks.
        snapshot.full_branch_access = self.posting_touches && self.main_branch_ring.is_none();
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

    pub(crate) fn create_branch(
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
        self.zone_accepts(policy.ring)?;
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
}

impl Vault {
    pub(crate) fn publish(
        &self,
        batch: &mut fjall::OwnedWriteBatch,
        branch: &BranchRecord,
    ) -> Result<()> {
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
