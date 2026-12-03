//! Optional immutable read tables for forward postings at flushed predicate epochs.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use arco_proto::{BranchId, PredId, RevSeq, Uid};
use fjall::{OwnedWriteBatch, Readable};
use roaring::RoaringTreemap;

use crate::history::{Overlay, decode_posting_patch};
use crate::predicate_index::bitmap_key;
use crate::storage::{ACL, FORWARD, FORWARD_READ, META};
use crate::{ArchiveError, Error, GraphSnapshot, Result, Vault, number};

const MANIFEST: &[u8] = b"forward_read_v4:";
const MIN_SOURCES: u64 = 128;
const CHUNK: usize = 8192;
const PAGE_SLOTS: usize = 64;
const HEADER_BYTES: usize = (PAGE_SLOTS + 1) * 4;
const SUMMARY: Uid = Uid::MAX;
const CACHE_SHARDS: usize = 16;
const CACHE_SLOTS: usize = 128;
const CACHE_ROW_MAX: usize = 8192;

type CacheSlot = Option<([u8; 28], fjall::UserValue)>;
pub(crate) struct ForwardCache {
    primed: HashMap<[u8; 28], fjall::UserValue>,
    prime_bytes: usize,
    slot_mask: usize,
    max_row_bytes: usize,
    slots: [Mutex<Vec<CacheSlot>>; CACHE_SHARDS],
}

impl ForwardCache {
    pub(crate) fn new(budget: usize) -> Self {
        // Keep the original 48 MiB prefetch and 16 MiB runtime split by default.
        // A small budget shrinks both the retained pages and the slot tables.
        let runtime = (budget / 4).min(CACHE_SHARDS * CACHE_SLOTS * CACHE_ROW_MAX);
        let per_shard = runtime / CACHE_SHARDS;
        let slots = per_shard.div_ceil(CACHE_ROW_MAX).next_power_of_two();
        let max_row_bytes = (per_shard / slots).min(CACHE_ROW_MAX);
        Self {
            primed: HashMap::new(),
            prime_bytes: budget - runtime,
            slot_mask: slots - 1,
            max_row_bytes,
            slots: std::array::from_fn(|_| {
                Mutex::new(if max_row_bytes == 0 {
                    Vec::new()
                } else {
                    vec![None; slots]
                })
            }),
        }
    }
    /// The root is shared by forked readers. Prefetch only a bounded
    /// amount of compact, immutable read pages at open.
    pub(crate) fn seed(
        &mut self,
        snapshot: &fjall::Snapshot,
        keys: &crate::storage::Keyspaces,
    ) -> Result<()> {
        const MAX_PAGES: usize = 65536;
        if self.prime_bytes == 0 {
            return Ok(());
        }
        let mut total = 0usize;
        let mut predicate_marker = None;
        for item in snapshot.prefix(&keys[FORWARD_READ], crate::MAIN.to_be_bytes()) {
            let (key, value) = item.into_inner()?;
            let key: [u8; 28] = number(&key)?;
            let predicate = PredId::from_be_bytes(number(&key[8..12])?);
            let epoch = RevSeq::from_be_bytes(number(&key[12..20])?);
            if predicate_marker
                .as_ref()
                .is_none_or(|(current, _)| *current != predicate)
            {
                let marker = snapshot
                    .get(&keys[META], manifest_key(crate::MAIN, predicate))?
                    .map(|bytes| number(&bytes).map(RevSeq::from_be_bytes))
                    .transpose()?;
                predicate_marker = Some((predicate, marker));
            }
            if predicate_marker != Some((predicate, Some(epoch))) {
                continue;
            }
            if value.len() > self.prime_bytes - total || self.primed.len() == MAX_PAGES {
                break;
            }
            total += value.len();
            // Copy just this value to avoid pinning unrelated SST block bytes.
            self.primed.insert(key, value.to_vec().into());
        }
        Ok(())
    }

    fn slot(&self, key: &[u8; 28]) -> (usize, usize) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        key.hash(&mut hash);
        let hash = hash.finish() as usize;
        (hash % CACHE_SHARDS, (hash / CACHE_SHARDS) & self.slot_mask)
    }

    fn get(&self, key: &[u8; 28]) -> Option<fjall::UserValue> {
        if let Some(value) = self.primed.get(key) {
            return Some(value.clone());
        }
        if self.max_row_bytes == 0 {
            return None;
        }
        let (shard, slot) = self.slot(key);
        let positions = self.slots[shard].try_lock().ok()?;
        let (existing, bytes) = positions[slot].as_ref()?;
        (existing == key).then(|| bytes.clone())
    }

    fn put(&self, key: [u8; 28], bytes: &fjall::UserValue) {
        if self.max_row_bytes == 0 || bytes.len() > self.max_row_bytes {
            return;
        }
        let (shard, slot) = self.slot(&key);
        if let Ok(mut positions) = self.slots[shard].try_lock() {
            // Fjall may return a slice into a much larger block. Retain the
            // page alone, so that its charged length bounds the cached data.
            positions[slot] = Some((key, bytes.to_vec().into()));
        }
    }
}

struct Page {
    offsets: [u32; PAGE_SLOTS + 1],
    data: Vec<u8>,
    cursor: usize,
}

impl Page {
    fn new() -> Self {
        Self {
            offsets: [0; PAGE_SLOTS + 1],
            data: Vec::new(),
            cursor: 0,
        }
    }

    fn push(&mut self, slot: usize, overlay: &Overlay) -> Result<()> {
        let start = u32::try_from(self.data.len())
            .map_err(|_| Error::Invalid("forward read page too large"))?;
        self.offsets[self.cursor + 1..slot + 1].fill(start);
        if overlay.added.len() + overlay.removed.len() <= 16 {
            self.data.push(
                u8::try_from(overlay.added.len())
                    .map_err(|_| Error::Corrupt("invalid small posting"))?,
            );
            self.data.push(
                u8::try_from(overlay.removed.len())
                    .map_err(|_| Error::Corrupt("invalid small posting"))?,
            );
            for uid in overlay.added.iter().chain(overlay.removed.iter()) {
                self.data.extend(uid.to_be_bytes());
            }
        } else {
            self.data.push(u8::MAX);
            self.data
                .extend_from_slice(&rkyv::to_bytes::<ArchiveError>(&overlay.encode(true)?)?);
        }
        self.cursor = slot + 1;
        self.offsets[self.cursor] = u32::try_from(self.data.len())
            .map_err(|_| Error::Invalid("forward read page too large"))?;
        Ok(())
    }

    fn encode(mut self) -> Vec<u8> {
        self.offsets[self.cursor + 1..].fill(self.data.len() as u32);
        let mut bytes = Vec::with_capacity(HEADER_BYTES + self.data.len());
        for offset in self.offsets {
            bytes.extend(offset.to_be_bytes());
        }
        bytes.append(&mut self.data);
        bytes
    }
}

fn page_location(uid: Uid) -> (u64, usize) {
    (uid / PAGE_SLOTS as u64, (uid % PAGE_SLOTS as u64) as usize)
}

fn page_posting(page: &[u8], slot: usize) -> Result<&[u8]> {
    if page.len() < HEADER_BYTES {
        return Err(Error::Corrupt("short forward read page"));
    }
    let position = slot * 4;
    let start = u32::from_be_bytes(number(&page[position..position + 4])?) as usize;
    let end = u32::from_be_bytes(number(&page[position + 4..position + 8])?) as usize;
    page[HEADER_BYTES..]
        .get(start..end)
        .filter(|patch| !patch.is_empty())
        .ok_or(Error::Corrupt("missing forward page posting"))
}

fn prefix(branch: BranchId, predicate: PredId) -> [u8; 12] {
    let mut key = [0; 12];
    key[..8].copy_from_slice(&branch.to_be_bytes());
    key[8..].copy_from_slice(&predicate.to_be_bytes());
    key
}

fn manifest_key(branch: BranchId, predicate: PredId) -> Vec<u8> {
    [MANIFEST, &prefix(branch, predicate)].concat()
}

fn row_key(branch: BranchId, predicate: PredId, epoch: RevSeq, uid: Uid) -> [u8; 28] {
    let mut key = [0; 28];
    key[..12].copy_from_slice(&prefix(branch, predicate));
    key[12..20].copy_from_slice(&epoch.to_be_bytes());
    key[20..].copy_from_slice(&uid.to_be_bytes());
    key
}

fn apply_page_patch(patch: &[u8], output: &mut RoaringTreemap, union_only: bool) -> Result<()> {
    let (&first, rest) = patch
        .split_first()
        .ok_or(Error::Corrupt("empty forward page posting"))?;
    if first == u8::MAX {
        let (_, local) = decode_posting_patch(rest)?;
        if !union_only {
            *output -= local.removed;
        }
        *output |= local.added;
        return Ok(());
    }
    let (&removed, values) = rest
        .split_first()
        .ok_or(Error::Corrupt("short forward page posting"))?;
    let added = usize::from(first);
    let removed = usize::from(removed);
    if added + removed > 16 || values.len() != (added + removed) * 8 {
        return Err(Error::Corrupt("invalid small forward posting"));
    }
    if !union_only {
        for uid in values[added * 8..].chunks_exact(8) {
            output.remove(Uid::from_be_bytes(number(uid)?));
        }
    }
    for uid in values[..added * 8].chunks_exact(8) {
        output.insert(Uid::from_be_bytes(number(uid)?));
    }
    Ok(())
}

pub(crate) fn matching_epoch(
    view: &GraphSnapshot<'_>,
    branch: BranchId,
    predicate: PredId,
    revision: RevSeq,
) -> Result<Option<RevSeq>> {
    let Some(value) = view
        .inner
        .get(&view.keys[META], manifest_key(branch, predicate))?
    else {
        return Ok(None);
    };
    let complete = RevSeq::from_be_bytes(number(&value)?);
    let touch = bitmap_key(4, branch, predicate);
    let Some(last) = view.acl_series(&touch, revision).next() else {
        return Ok(None);
    };
    let key = last.key()?;
    let epoch = RevSeq::from_be_bytes(number(&key[touch.len()..])?);
    Ok((epoch == complete).then_some(epoch))
}

impl GraphSnapshot<'_> {
    fn forward_row(&self, key: [u8; 28]) -> Result<fjall::UserValue> {
        if let Some(value) = self.forward_cache.and_then(|cache| cache.get(&key)) {
            return Ok(value);
        }
        let value = self
            .inner
            .get(&self.keys[FORWARD_READ], key)?
            .ok_or(Error::Corrupt("missing materialized forward posting"))?;
        if let Some(cache) = self.forward_cache {
            cache.put(key, &value);
        }
        Ok(value)
    }

    pub(crate) fn forward_summary(
        &self,
        branch: BranchId,
        predicate: PredId,
        epoch: RevSeq,
    ) -> Result<std::sync::Arc<Overlay>> {
        let key = row_key(branch, predicate, epoch, SUMMARY);
        if let Some(local) = self.series.and_then(|cache| cache.get(&key, epoch)) {
            return Ok(local);
        }
        let (_, local) = decode_posting_patch(&self.forward_row(key)?)?;
        let local = std::sync::Arc::new(local);
        if let Some(cache) = self.series {
            cache.insert(&key, epoch, &local);
        }
        Ok(local)
    }

    pub(crate) fn union_forward_targets(
        &self,
        branch: BranchId,
        predicate: PredId,
        uid: Uid,
        epoch: RevSeq,
        output: &mut RoaringTreemap,
    ) -> Result<()> {
        let (bucket, slot) = page_location(uid);
        let bytes = self.forward_row(row_key(branch, predicate, epoch, bucket))?;
        apply_page_patch(page_posting(&bytes, slot)?, output, true)
    }

    pub(crate) fn apply_forward_checkpoint(
        &self,
        branch: BranchId,
        predicate: PredId,
        uid: Uid,
        epoch: RevSeq,
        output: &mut RoaringTreemap,
    ) -> Result<()> {
        if uid == 0 {
            let local = self.forward_summary(branch, predicate, epoch)?;
            *output -= &local.removed;
            *output |= &local.added;
        } else {
            let (bucket, slot) = page_location(uid);
            let bytes = self.forward_row(row_key(branch, predicate, epoch, bucket))?;
            apply_page_patch(page_posting(&bytes, slot)?, output, false)?;
        }
        Ok(())
    }
}

pub(crate) fn refresh(vault: &Vault) -> Result<()> {
    let snapshot = vault.db.snapshot();
    let mut epochs = BTreeMap::new();
    for item in snapshot.prefix(&vault.keys[ACL], [4]) {
        let key: [u8; 21] = number(&item.key()?)?;
        let branch = BranchId::from_be_bytes(number(&key[1..9])?);
        let predicate = PredId::from_be_bytes(number(&key[9..13])?);
        let epoch = RevSeq::from_be_bytes(number(&key[13..])?);
        epochs.insert((branch, predicate), epoch);
    }
    for ((branch, predicate), epoch) in epochs {
        let view = GraphSnapshot::open(snapshot.clone(), &vault.keys, branch, None)?;
        if matching_epoch(&view, branch, predicate, view.revision())?.is_some() {
            continue;
        }
        let mut touched = RoaringTreemap::new();
        view.replay_acl_series(&bitmap_key(4, branch, predicate), epoch, &mut touched)?;
        if touched.len() < MIN_SOURCES {
            continue;
        }
        build(vault, &view, branch, predicate, epoch)?;
    }
    Ok(())
}

fn buffer(vault: &Vault) -> OwnedWriteBatch {
    OwnedWriteBatch::with_capacity(vault.db.clone(), CHUNK).durability(Some(vault.durability))
}

fn save(vault: &Vault, batch: &mut OwnedWriteBatch, key: [u8; 28], bytes: Vec<u8>) -> Result<()> {
    batch.insert(&vault.keys[FORWARD_READ], key, bytes);
    if batch.len() >= CHUNK {
        std::mem::replace(batch, buffer(vault)).commit()?;
    }
    Ok(())
}

struct Pages {
    bucket: Option<u64>,
    page: Page,
}

impl Pages {
    fn push(
        &mut self,
        vault: &Vault,
        batch: &mut OwnedWriteBatch,
        (branch, predicate, epoch): (BranchId, PredId, RevSeq),
        uid: Uid,
        local: &Overlay,
    ) -> Result<()> {
        let (bucket, slot) = page_location(uid);
        if self.bucket != Some(bucket) {
            if let Some(previous) = self.bucket {
                let page = std::mem::replace(&mut self.page, Page::new()).encode();
                save(
                    vault,
                    batch,
                    row_key(branch, predicate, epoch, previous),
                    page,
                )?;
            }
            self.bucket = Some(bucket);
        }
        self.page.push(slot, local)
    }
}

fn build(
    vault: &Vault,
    view: &GraphSnapshot<'_>,
    branch: BranchId,
    predicate: PredId,
    epoch: RevSeq,
) -> Result<()> {
    let prefix = prefix(branch, predicate);
    let mut batch = buffer(vault);
    let mut pages = Pages {
        bucket: None,
        page: Page::new(),
    };
    let identity = (branch, predicate, epoch);
    let mut uid = None;
    let mut local = Overlay::default();
    for item in view.inner.prefix(&vault.keys[FORWARD], prefix) {
        let (key, bytes) = item.into_inner()?;
        let key: [u8; 28] = number(&key)?;
        let current_uid = Uid::from_be_bytes(number(&key[12..20])?);
        if uid != Some(current_uid) {
            if let Some(uid) = uid {
                pages.push(vault, &mut batch, identity, uid, &local)?;
            }
            uid = Some(current_uid);
            local = Overlay::default();
        }
        let (checkpoint, patch) = decode_posting_patch(&bytes)?;
        if checkpoint {
            local = patch;
        } else {
            local.apply(&patch.added, &patch.removed);
        }
    }
    if let Some(uid) = uid {
        pages.push(vault, &mut batch, identity, uid, &local)?;
    }
    if let Some(bucket) = pages.bucket {
        save(
            vault,
            &mut batch,
            row_key(branch, predicate, epoch, bucket),
            pages.page.encode(),
        )?;
    }
    let source_key = bitmap_key(3, branch, predicate);
    let summary = view.local_series(&source_key, epoch)?.unwrap_or_default();
    let bytes = rkyv::to_bytes::<ArchiveError>(&summary.encode(true)?)?.to_vec();
    save(
        vault,
        &mut batch,
        row_key(branch, predicate, epoch, SUMMARY),
        bytes,
    )?;
    // Publish only after all earlier chunks are complete.
    batch.insert(
        &vault.keys[META],
        manifest_key(branch, predicate),
        epoch.to_be_bytes(),
    );
    batch.commit()?;

    // Keep one derived generation. Older pinned graph snapshots fall back to history.
    let mut garbage = buffer(vault);
    for entry in vault
        .db
        .snapshot()
        .prefix(&vault.keys[FORWARD_READ], prefix)
    {
        let key = entry.key()?;
        let previous = RevSeq::from_be_bytes(number(&key[12..20])?);
        if previous != epoch {
            garbage.remove(&vault.keys[FORWARD_READ], key);
            if garbage.len() >= CHUNK {
                std::mem::replace(&mut garbage, buffer(vault)).commit()?;
            }
        }
    }
    if !garbage.is_empty() {
        garbage.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_budget_bounds_prefetched_and_runtime_page_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let vault = Vault::open(directory.path(), crate::PersistMode::Buffer).unwrap();
        let mut batch = vault.db.batch();
        let empty = vec![0u8; 100];
        for page in 0..100 {
            batch.insert(
                &vault.keys[FORWARD_READ],
                row_key(0, 1, 1, page),
                empty.as_slice(),
            );
        }
        batch.insert(&vault.keys[META], manifest_key(0, 1), 1u64.to_be_bytes());
        batch.commit().unwrap();
        let snapshot = vault.db.snapshot();

        for budget in [0, 1, 63, 64, 4096, 123_457, 64 << 20, usize::MAX] {
            let mut cache = ForwardCache::new(budget);
            cache.seed(&snapshot, &vault.keys).unwrap();
            let primed: usize = cache.primed.values().map(|value| value.len()).sum();
            assert_eq!(primed, (cache.prime_bytes / 100).min(100) * 100);
            let slots: usize = cache.slots.iter().map(|s| s.lock().unwrap().len()).sum();
            assert!(slots * cache.max_row_bytes <= budget - cache.prime_bytes);
            let key = row_key(1, 2, 1, 5);
            cache.put(key, &vec![0; cache.max_row_bytes + 1].into());
            assert!(cache.get(&key).is_none());
            cache.put(key, &vec![9; cache.max_row_bytes].into());
            if cache.max_row_bytes > 0 {
                assert_eq!(cache.get(&key).unwrap().len(), cache.max_row_bytes);
            } else {
                assert!(cache.get(&key).is_none());
                assert_eq!(slots, 0);
            }
        }
    }
}
