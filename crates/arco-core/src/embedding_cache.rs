//! Derived passage vectors. Graph revisions and portable snapshots never depend on this keyspace.

use fjall::config::CompressionPolicy;
use fjall::{CompressionType, Database, Keyspace, KeyspaceCreateOptions, Readable};

use crate::{Error, PersistMode, Result, Vault};

const KEYSPACE: &str = "ks_passage_vectors_v1";
const CHECKSUM_BYTES: usize = blake3::OUT_LEN;
/// Bound the amount of derived data held by a single lookup or atomic commit.
pub const MAX_EMBEDDING_BATCH: usize = 256;
/// At most 4,096 little-endian float32 components per passage.
pub const MAX_EMBEDDING_BYTES: usize = 4 * 4096;

/// Trusted model runtime storage, scoped to one vault. The caller must take text
/// digests exclusively from passages already visible in its authorized snapshot.
/// The cache cannot enumerate passages or associate a digest with a document.
pub struct PassageEmbeddingCache {
    db: Database,
    vectors: Keyspace,
    durability: PersistMode,
}

impl Vault {
    /// Open on first semantic use. Existing vaults and lexical-only installations
    /// need no backfill or graph revisions.
    pub fn passage_embedding_cache(&self) -> Result<PassageEmbeddingCache> {
        let vectors = self.db.keyspace(KEYSPACE, || {
            KeyspaceCreateOptions::default()
                .data_block_compression_policy(CompressionPolicy::all(CompressionType::None))
        })?;
        Ok(PassageEmbeddingCache {
            db: self.db.clone(),
            vectors,
            durability: self.durability,
        })
    }
}

fn cache_key(fingerprint: &[u8; 32], text_hash: &[u8; 32]) -> [u8; 64] {
    let mut key = [0; 64];
    key[..32].copy_from_slice(fingerprint);
    key[32..].copy_from_slice(text_hash);
    key
}

// Bind the checksum to the complete key so a row copied to another text or
// model cannot silently rank the wrong passage. This is corruption detection.
fn checksum(key: &[u8; 64], vector: &[u8]) -> blake3::Hash {
    blake3::Hasher::new().update(key).update(vector).finalize()
}

fn valid_size(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.len() <= MAX_EMBEDDING_BYTES && bytes.len().is_multiple_of(4)
}

impl PassageEmbeddingCache {
    /// Return one slot per requested text in the same order. A malformed record
    /// is a miss; the next successful encode and put replace it atomically.
    pub fn get(
        &self,
        fingerprint: &[u8; 32],
        text_hashes: &[[u8; 32]],
    ) -> Result<Vec<Option<Vec<u8>>>> {
        if text_hashes.len() > MAX_EMBEDDING_BATCH {
            return Err(Error::Invalid("embedding cache read exceeds batch limit"));
        }
        let snapshot = self.db.snapshot();
        let mut results = Vec::with_capacity(text_hashes.len());
        for text in text_hashes {
            let key = cache_key(fingerprint, text);
            let record = snapshot.get(&self.vectors, key)?;
            let vector = record.as_deref().and_then(|record| {
                let (stored_checksum, bytes) = record.split_at_checked(CHECKSUM_BYTES)?;
                (valid_size(bytes) && checksum(&key, bytes).as_bytes() == stored_checksum)
                    .then(|| bytes.to_vec())
            });
            results.push(vector);
        }
        Ok(results)
    }

    /// Publish a batch of model outputs without touching the graph coordinator,
    /// branch state, citations or revision. Values are opaque float32 bytes.
    pub fn put(&self, fingerprint: &[u8; 32], entries: &[([u8; 32], Vec<u8>)]) -> Result<()> {
        if entries.len() > MAX_EMBEDDING_BATCH {
            return Err(Error::Invalid("embedding cache write exceeds batch limit"));
        }
        let mut batch = self.db.batch().durability(Some(self.durability));
        for (text, bytes) in entries {
            if !valid_size(bytes) {
                return Err(Error::Invalid("invalid passage embedding byte length"));
            }
            let key = cache_key(fingerprint, text);
            let mut record = Vec::with_capacity(CHECKSUM_BYTES + bytes.len());
            record.extend_from_slice(checksum(&key, bytes).as_bytes());
            record.extend_from_slice(bytes);
            batch.insert(&self.vectors, key.as_slice(), record);
        }
        batch.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(label: &str) -> [u8; 32] {
        *blake3::hash(label.as_bytes()).as_bytes()
    }

    #[test]
    fn old_vault_opens_lazily_and_reopened_cache_is_model_and_vault_local() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = digest("model and tokenizer revision");
        let a = digest("first passage");
        let b = digest("second passage");
        let vector = vec![0, 0, 128, 63];
        {
            let vault = Vault::open(dir.path(), PersistMode::SyncAll)?;
            // A vault used only for graph operations has the pre-cache layout.
            assert!(!vault.db.keyspace_exists(KEYSPACE));
            assert_eq!(vault.snapshot()?.revision(), 0);
        }
        {
            let vault = Vault::open(dir.path(), PersistMode::SyncAll)?;
            let old = vault.snapshot()?;
            let cache = vault.passage_embedding_cache()?;
            assert_eq!(cache.get(&model, &[a])?, [None]);
            cache.put(&model, &[(a, vector.clone())])?;
            assert_eq!(old.revision(), vault.snapshot()?.revision());
            assert!(vault.snapshot()?.native_snapshot()?.nodes.is_empty());
        }
        let vault = Vault::open(dir.path(), PersistMode::SyncAll)?;
        assert_eq!(vault.snapshot()?.revision(), 0);
        let cache = vault.passage_embedding_cache()?;
        assert_eq!(
            cache.get(&model, &[a, b, a])?,
            [Some(vector.clone()), None, Some(vector)]
        );
        assert_eq!(cache.get(&digest("changed tokenizer"), &[a])?, [None]);
        let other_dir = tempfile::tempdir()?;
        let other = Vault::open(other_dir.path(), PersistMode::Buffer)?;
        assert_eq!(other.passage_embedding_cache()?.get(&model, &[a])?, [None]);
        Ok(())
    }

    #[test]
    fn invalid_or_misaddressed_values_are_misses_and_can_be_repaired() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
        let cache = vault.passage_embedding_cache()?;
        let model = digest("encoder");
        let a = digest("A");
        let b = digest("B");
        let c = digest("C");
        let vector = 1.0_f32.to_le_bytes().to_vec();
        cache.put(&model, &[(a, vector.clone())])?;
        let key_a = cache_key(&model, &a);
        let record = cache.vectors.get(key_a)?.unwrap();
        let mut damaged = record.to_vec();
        *damaged.last_mut().unwrap() ^= 1;
        let mut batch = vault.db.batch();
        batch.insert(&cache.vectors, key_a.as_slice(), damaged);
        batch.insert(&cache.vectors, cache_key(&model, &b).as_slice(), record);
        batch.insert(&cache.vectors, cache_key(&model, &c).as_slice(), [1]);
        batch.commit()?;
        assert_eq!(cache.get(&model, &[a, b, c])?, [None, None, None]);
        cache.put(&model, &[(a, vector.clone())])?;
        assert_eq!(cache.get(&model, &[a])?, [Some(vector)]);
        Ok(())
    }

    #[test]
    fn invalid_batches_leave_no_partial_vectors_or_revisions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
        let cache = vault.passage_embedding_cache()?;
        let model = digest("encoder");
        let a = digest("A");
        let b = digest("B");
        let entry = (a, vec![1; 4]);
        for invalid_length in [0, 3, MAX_EMBEDDING_BYTES + 4] {
            let entries = [entry.clone(), (b, vec![0; invalid_length])];
            assert!(cache.put(&model, &entries).is_err());
            assert_eq!(cache.get(&model, &[a, b])?, [None, None]);
        }
        assert!(cache.get(&model, &[a; MAX_EMBEDDING_BATCH + 1]).is_err());
        assert!(
            cache
                .put(&model, &vec![entry; MAX_EMBEDDING_BATCH + 1])
                .is_err()
        );
        assert_eq!(cache.get(&model, &[a])?, [None]);
        assert_eq!(vault.snapshot()?.revision(), 0);
        Ok(())
    }
}
