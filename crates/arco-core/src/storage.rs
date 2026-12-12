use std::collections::HashMap;

use fjall::config::{CompressionPolicy, PartitioningPolicy};
use fjall::{
    CompressionType, Database, Keyspace, KeyspaceCreateOptions, KvSeparationOptions, Readable,
    Snapshot,
};
use roaring::RoaringTreemap;

use crate::{Error, Result};

pub(crate) const META: &str = "ks_meta";
pub(crate) const BLOBS: &str = "ks_blobs";
/// Originals recompressed after ingestion; values live in blob files, already compressed.
pub(crate) const PACKED: &str = "ks_blobs_packed";
pub(crate) const TEXT: &str = "ks_norm_text";
pub(crate) const PRED: &str = "ks_pred";
pub(crate) const NODES: &str = "ks_nodes";
pub(crate) const FORWARD_READ: &str = "ks_forward_read";
pub(crate) const FORWARD: &str = "ks_post_fwd";
pub(crate) const REVERSE: &str = "ks_post_rev";
pub(crate) const EDGES: &str = "ks_edge_meta";
pub(crate) const BRANCHES: &str = "ks_branches";
pub(crate) const CORPUS: &str = "ks_corpus";
pub(crate) const ACL: &str = "ks_acl_motifs";

const LAYOUT: [(&str, CompressionType); 14] = [
    (META, CompressionType::None),
    (BLOBS, CompressionType::Lz4),
    (TEXT, CompressionType::Lz4),
    ("ks_dict_g2u", CompressionType::None),
    (PRED, CompressionType::None),
    ("ks_scopes", CompressionType::None),
    (NODES, CompressionType::Lz4),
    (FORWARD, CompressionType::Lz4),
    (FORWARD_READ, CompressionType::Lz4),
    (REVERSE, CompressionType::Lz4),
    (EDGES, CompressionType::Lz4),
    (BRANCHES, CompressionType::None),
    (ACL, CompressionType::Lz4),
    (CORPUS, CompressionType::Lz4),
];

pub(crate) type Keyspaces = HashMap<&'static str, Keyspace>;

pub(crate) fn open_keyspaces(db: &Database, blob_compression: bool) -> Result<Keyspaces> {
    LAYOUT
        .into_iter()
        .map(|(name, compression)| {
            let compression = if name == BLOBS && !blob_compression {
                CompressionType::None
            } else {
                compression
            };
            let keyspace = db.keyspace(name, || {
                small_blocks(
                    KeyspaceCreateOptions::default()
                        .data_block_compression_policy(CompressionPolicy::all(compression)),
                )
            })?;
            Ok((name, keyspace))
        })
        .chain(std::iter::once((|| {
            let keyspace = db.keyspace(PACKED, || {
                small_blocks(KeyspaceCreateOptions::default())
                    .data_block_compression_policy(CompressionPolicy::all(CompressionType::None))
                    .with_kv_separation(Some(
                        KvSeparationOptions::default().compression(CompressionType::None),
                    ))
            })?;
            Ok((PACKED, keyspace))
        })()))
        .collect()
}

/// G10: index and filter blocks split in small partitions at every level. Fjall's default
/// keeps one whole index and filter block per table on the first levels; on a large table
/// they are megabytes, larger than a shard of the block cache, so every point read loads them
/// from disk. Small partitions go through the cache like data blocks. Fjall keeps the policy
/// a keyspace was created with: vaults created before keep theirs.
fn small_blocks(options: KeyspaceCreateOptions) -> KeyspaceCreateOptions {
    options
        .index_block_partitioning_policy(PartitioningPolicy::all(true))
        .filter_block_partitioning_policy(PartitioningPolicy::all(true))
}

pub(crate) fn revised(prefix: &[u8], revision: u64) -> Vec<u8> {
    let mut key = Vec::with_capacity(prefix.len() + 8);
    key.extend_from_slice(prefix);
    key.extend_from_slice(&revision.to_be_bytes());
    key
}

pub(crate) fn node_key(branch: u64, uid: u64) -> [u8; 16] {
    let mut key = [0; 16];
    key[..8].copy_from_slice(&branch.to_be_bytes());
    key[8..].copy_from_slice(&uid.to_be_bytes());
    key
}

pub(crate) fn posting_key(branch: u64, predicate: u32, uid: u64) -> [u8; 20] {
    let mut key = [0; 20];
    key[..8].copy_from_slice(&branch.to_be_bytes());
    key[8..12].copy_from_slice(&predicate.to_be_bytes());
    key[12..].copy_from_slice(&uid.to_be_bytes());
    key
}

pub(crate) fn edge_key(branch: u64, predicate: u32, from: u64, to: u64) -> [u8; 28] {
    let mut key = [0; 28];
    key[..20].copy_from_slice(&posting_key(branch, predicate, from));
    key[20..].copy_from_slice(&to.to_be_bytes());
    key
}

pub(crate) fn latest(
    snapshot: &Snapshot,
    keyspace: &Keyspace,
    prefix: &[u8],
    revision: u64,
) -> Result<Option<fjall::UserValue>> {
    let Some(entry) = snapshot
        .range(keyspace, prefix.to_vec()..=revised(prefix, revision))
        .next_back()
    else {
        return Ok(None);
    };
    let (key, value) = entry.into_inner()?;
    if key.len() != prefix.len() + 8 {
        return Err(Error::Corrupt("invalid revision key"));
    }
    Ok(Some(value))
}

pub(crate) fn number<const N: usize>(bytes: &[u8]) -> Result<[u8; N]> {
    bytes
        .try_into()
        .map_err(|_| Error::Corrupt("invalid counter length"))
}

pub(crate) fn bitmap_bytes(bitmap: &RoaringTreemap) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(bitmap.serialized_size());
    bitmap.serialize_into(&mut data)?;
    Ok(data)
}
