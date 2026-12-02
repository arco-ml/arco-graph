//! An immutable destination set can be reused by many sources. The reverse
//! index first tests exact membership in a bounded shard of that set and only
//! reads source births for sets that contain the requested target.
use std::collections::BTreeMap;

use arco_proto::{BranchId, EdgeMeta, PredId, RevSeq, Uid};
use fjall::{OwnedWriteBatch, Readable, UserValue};
use roaring::RoaringTreemap;

use super::{SOURCE_BLOCK, SOURCES, lookup_key};
use crate::storage::{META, bitmap_bytes, number};
use crate::{Error, GraphSnapshot, Result};

const SHAPES: &[u8] = b"sparse_shape_v1:";
const SHARDS: &[u8] = b"sparse_shard_v1:";
const MEMBERS: &[u8] = b"sparse_members_v1:";
const SHARD_BITS: u32 = 16;
const MAX_SHARDS: usize = 32;
// Normal shard numbers use at most 48 bits. Folded shards retain full target
// UIDs so hashing two address regions to the same bucket cannot create an edge.
const FOLDED: u64 = 1 << 63;
const BITSET_BYTES: usize = (1 << SHARD_BITS) / 8;
const MEMBER_LEN: usize = 9;
pub(super) const BIRTH_LENGTH: usize = 1 + 8 + 8 + 32;

pub(super) struct SparseShape {
    hash: [u8; 32],
    bytes: UserValue,
    folded: bool,
    shards: Vec<(u64, UserValue)>,
}

fn folded_shard(region: u64) -> u64 {
    FOLDED | (region % MAX_SHARDS as u64)
}

fn shape_key(space: &[u8], branch: BranchId, pred: PredId, hash: &[u8; 32]) -> Vec<u8> {
    [space, &branch.to_be_bytes(), &pred.to_be_bytes(), hash].concat()
}

impl SparseShape {
    pub(super) fn prepare(ids: &[Uid], bitmap: &RoaringTreemap) -> Self {
        let bytes = bitmap_bytes(bitmap).expect("serializing a bitmap to a Vec is infallible");
        let hash = *blake3::hash(&bytes).as_bytes();
        let regions = || ids.chunk_by(|a, b| a >> SHARD_BITS == b >> SHARD_BITS);
        let folded = regions().take(MAX_SHARDS + 1).count() > MAX_SHARDS;
        let shards = if folded {
            let mut buckets = BTreeMap::<u64, Vec<u8>>::new();
            for &uid in ids {
                buckets
                    .entry(folded_shard(uid >> SHARD_BITS))
                    .or_default()
                    .extend(uid.to_be_bytes());
            }
            buckets
                .into_iter()
                .map(|(key, bytes)| (key, bytes.into()))
                .collect()
        } else {
            regions()
                .map(|ids| {
                    let key = ids[0] >> SHARD_BITS;
                    let data = if ids.len() * 2 < BITSET_BYTES {
                        let mut data = Vec::with_capacity(ids.len() * 2);
                        for &uid in ids {
                            data.extend((uid as u16).to_be_bytes());
                        }
                        data
                    } else {
                        let mut data = vec![0u8; BITSET_BYTES];
                        for &uid in ids {
                            let offset = uid as u16 as usize;
                            data[offset / 8] |= 1 << (offset % 8);
                        }
                        data
                    };
                    (key, data.into())
                })
                .collect()
        };
        Self {
            hash,
            bytes: bytes.into(),
            folded,
            shards,
        }
    }

    pub(super) fn stage(
        &self,
        base: &GraphSnapshot<'_>,
        batch: &mut OwnedWriteBatch,
        pred: PredId,
        source: Uid,
        revision: RevSeq,
        timestamp: i64,
    ) -> Result<()> {
        let meta = &base.keys[META];
        let branch = base.branch_id();
        let shape = shape_key(SHAPES, branch, pred, &self.hash);
        if !base.inner.contains_key(meta, &shape)? {
            batch.insert(meta, shape, self.bytes.clone());
            for (bucket, mask) in &self.shards {
                let mut key = lookup_key(SHARDS, branch, pred, *bucket);
                key.extend(self.hash);
                batch.insert(meta, key, mask.clone());
            }
        }
        let mut birth = Vec::with_capacity(BIRTH_LENGTH);
        birth.push(u8::from(self.folded));
        birth.extend(revision.to_be_bytes());
        birth.extend(timestamp.to_be_bytes());
        birth.extend(self.hash);
        batch.insert(meta, lookup_key(SOURCES, branch, pred, source), birth);

        let mut block = shape_key(MEMBERS, branch, pred, &self.hash);
        block.extend((source / SOURCE_BLOCK).to_be_bytes());
        let mut births = base
            .inner
            .get(meta, &block)?
            .map_or_else(Vec::new, |v| v.to_vec());
        if !births.len().is_multiple_of(MEMBER_LEN)
            || births.len() / MEMBER_LEN >= SOURCE_BLOCK as usize
        {
            return Err(Error::Corrupt("invalid sparse source block"));
        }
        births.push((source % SOURCE_BLOCK) as u8);
        births.extend(revision.to_be_bytes());
        batch.insert(meta, block, births);
        Ok(())
    }
}

struct Birth {
    folded: bool,
    revision: RevSeq,
    timestamp: i64,
    hash: [u8; 32],
}

impl Birth {
    fn decode(bytes: &[u8]) -> Result<Self> {
        let bytes: &[u8; BIRTH_LENGTH] = bytes
            .try_into()
            .map_err(|_| Error::Corrupt("invalid sparse source record"))?;
        let folded = match bytes[0] {
            0 => false,
            1 => true,
            _ => return Err(Error::Corrupt("invalid sparse shard domain")),
        };
        Ok(Self {
            folded,
            revision: RevSeq::from_be_bytes(number(&bytes[1..9])?),
            timestamp: i64::from_be_bytes(number(&bytes[9..17])?),
            hash: number(&bytes[17..])?,
        })
    }

    fn metadata(&self) -> EdgeMeta {
        super::default_metadata(self.timestamp)
    }
}

// Sorted arrays contain fixed-width big-endian integers. Compare bytes in
// place without allocating or decoding the rest of the bucket for a lookup.
fn contains_sorted<const N: usize>(data: &[u8], needle: [u8; N]) -> Result<bool> {
    let (keys, tail) = data.as_chunks::<N>();
    if !tail.is_empty() || keys.is_empty() {
        return Err(Error::Corrupt("invalid sparse target array"));
    }
    Ok(keys.binary_search(&needle).is_ok())
}

fn contains(data: &[u8], bucket: u64, target: Uid) -> Result<bool> {
    if bucket & FOLDED != 0 {
        return contains_sorted(data, target.to_be_bytes());
    }
    let offset = target as u16;
    match data.len().cmp(&BITSET_BYTES) {
        std::cmp::Ordering::Less => contains_sorted(data, offset.to_be_bytes()),
        std::cmp::Ordering::Equal => Ok(data[usize::from(offset) / 8] & (1 << (offset % 8)) != 0),
        std::cmp::Ordering::Greater => Err(Error::Corrupt("oversized sparse target block")),
    }
}

pub(super) fn metadata(
    view: &GraphSnapshot<'_>,
    branch: BranchId,
    at: RevSeq,
    pred: PredId,
    target: Uid,
    bytes: &[u8],
) -> Result<Option<EdgeMeta>> {
    let birth = Birth::decode(bytes)?;
    if birth.revision > at {
        return Ok(None);
    }
    let region = target >> SHARD_BITS;
    let bucket = if birth.folded {
        folded_shard(region)
    } else {
        region
    };
    let mut key = lookup_key(SHARDS, branch, pred, bucket);
    key.extend(birth.hash);
    let Some(mask) = view.inner.get(&view.keys[META], key)? else {
        return Ok(None);
    };
    Ok(contains(&mask, bucket, target)?.then(|| birth.metadata()))
}

pub(super) fn add_reverse(
    view: &GraphSnapshot<'_>,
    branch: BranchId,
    at: RevSeq,
    pred: PredId,
    target: Uid,
    matching: &mut RoaringTreemap,
) -> Result<()> {
    let region = target >> SHARD_BITS;
    let meta = &view.keys[META];
    for bucket in [region, folded_shard(region)] {
        let prefix = lookup_key(SHARDS, branch, pred, bucket);
        for item in view.inner.prefix(meta, &prefix) {
            let (key, mask) = item.into_inner()?;
            if !contains(&mask, bucket, target)? {
                continue;
            }
            let hash = number(&key[prefix.len()..])?;
            let sources = shape_key(MEMBERS, branch, pred, &hash);
            for item in view.inner.prefix(meta, &sources) {
                let (key, bytes) = item.into_inner()?;
                let block = Uid::from_be_bytes(number(&key[sources.len()..])?);
                let first = block
                    .checked_mul(SOURCE_BLOCK)
                    .ok_or(Error::Corrupt("invalid sparse source block"))?;
                let entries = bytes.chunks_exact(MEMBER_LEN);
                if !entries.remainder().is_empty() || entries.len() > SOURCE_BLOCK as usize {
                    return Err(Error::Corrupt("invalid sparse source block"));
                }
                for row in entries {
                    if RevSeq::from_be_bytes(number(&row[1..])?) <= at {
                        matching.insert(first + u64::from(row[0]));
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn expand(
    view: &GraphSnapshot<'_>,
    branch: BranchId,
    at: RevSeq,
    pred: PredId,
    source: Uid,
    bytes: &[u8],
    edges: &mut BTreeMap<(Uid, PredId, Uid), EdgeMeta>,
) -> Result<()> {
    let birth = Birth::decode(bytes)?;
    if birth.revision > at {
        return Ok(());
    }
    let bytes = view
        .inner
        .get(
            &view.keys[META],
            shape_key(SHAPES, branch, pred, &birth.hash),
        )?
        .ok_or(Error::Corrupt("missing sparse fanout shape"))?;
    if blake3::hash(&bytes).as_bytes() != &birth.hash {
        return Err(Error::Corrupt("sparse target set checksum mismatch"));
    }
    let mut encoded = bytes.as_ref();
    let targets = RoaringTreemap::deserialize_from(&mut encoded)?;
    if !encoded.is_empty() {
        return Err(Error::Corrupt("trailing bytes in sparse target set"));
    }
    let meta = birth.metadata();
    for target in targets {
        edges.insert((source, pred, target), meta.clone());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepare(ids: &[Uid]) -> SparseShape {
        SparseShape::prepare(
            ids,
            &RoaringTreemap::from_sorted_iter(ids.iter().copied()).unwrap(),
        )
    }

    #[test]
    fn exact_membership_at_the_sparse_array_bitset_boundary() {
        for count in [4095usize, 4096] {
            let ids: Vec<_> = (0..count as u64).map(|id| 3 + id * 8).collect();
            let shape = prepare(&ids);
            assert!(!shape.folded);
            let [(bucket, mask)] = &shape.shards[..] else {
                panic!("expected one region")
            };
            assert_eq!(
                mask.len(),
                if count == 4095 {
                    count * 2
                } else {
                    BITSET_BYTES
                }
            );
            for target in 0..=u16::MAX as u64 {
                assert_eq!(
                    contains(mask, *bucket, target).unwrap(),
                    ids.binary_search(&target).is_ok()
                );
            }
            assert_eq!(
                RoaringTreemap::deserialize_from(shape.bytes.as_ref())
                    .unwrap()
                    .iter()
                    .collect::<Vec<_>>(),
                ids
            );
        }
        assert!(contains(&[1, 2, 3], 0, 0).is_err());
        assert!(contains(&vec![0; BITSET_BYTES + 1], 0, 0).is_err());
    }

    #[test]
    fn folded_buckets_compare_all_uid_bits_even_at_the_address_limit() {
        let mut ids: Vec<_> = (0u64..=64)
            .map(|region| (region << SHARD_BITS) + region)
            .collect();
        ids.extend([Uid::MAX - 2, Uid::MAX]);
        let shape = prepare(&ids);
        assert!(shape.folded);
        assert_eq!(shape.shards.len(), MAX_SHARDS);
        assert_eq!(folded_shard(0), folded_shard(32));
        for target in ids.iter().copied().chain([
            1,
            32,
            32 << SHARD_BITS,
            (32 << SHARD_BITS) + 64,
            Uid::MAX - 1,
        ]) {
            let bucket = folded_shard(target >> SHARD_BITS);
            let (_, mask) = shape.shards.iter().find(|(key, _)| *key == bucket).unwrap();
            assert_eq!(
                contains(mask, bucket, target).unwrap(),
                ids.binary_search(&target).is_ok()
            );
        }
        assert!(contains(&[0; 7], FOLDED, 0).is_err());
        assert!(Birth::decode(&[0; BIRTH_LENGTH - 1]).is_err());
        assert!(Birth::decode(&[255; BIRTH_LENGTH]).is_err());
    }
}
