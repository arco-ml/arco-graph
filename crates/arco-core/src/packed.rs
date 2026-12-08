//! Originals recompressed after ingestion.
//!
//! Ingestion stores each original in `ks_blobs` (LZ4 blocks) under its BLAKE3 key. A packer later
//! moves it to `ks_blobs_packed` with a stronger codec: one atomic batch inserts the packed value
//! and removes the LZ4 copy. Blobs are never deleted and keep their key, so a reader sees the same
//! bytes in either keyspace, and every read checks length and BLAKE3 again.

use std::ops::Bound;
use std::time::Instant;

use arco_proto::RawBlobRecord;
use fjall::Readable;
use rkyv::rancor::Error as ArchiveError;

use crate::codec::{self, Codec};
use crate::storage::{BLOBS, PACKED};
use crate::{Error, Result, Vault, aligned};

/// Packed value: codec tag, codec parameter, original length (LE), then the codec payload.
const HEADER: usize = 1 + 1 + 8;

/// Work done by one call of [`Vault::pack_originals`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PackReport {
    /// Originals moved to the packed keyspace.
    pub packed: u64,
    /// Of those, originals stored as-is because the codec did not make them smaller.
    pub stored: u64,
    pub raw_bytes: u64,
    pub packed_bytes: u64,
    /// True when no LZ4 original was left to pack after this call.
    pub done: bool,
    /// True when this call also compacted `ks_blobs`, giving back the space of moved originals.
    pub compacted: bool,
    pub millis: u64,
}

/// Packing position kept between calls, so each call resumes after the last moved key instead of
/// scanning again over the deletions left by earlier calls.
#[derive(Debug, Default)]
pub(crate) struct PackState {
    cursor: Option<[u8; 32]>,
    /// Originals moved since `ks_blobs` was last compacted.
    unreclaimed: u64,
}

pub(crate) fn encode(codec: Codec, raw: &[u8]) -> Result<Vec<u8>> {
    let payload = codec::compress(codec, raw)?;
    let (tag, param, payload) = if payload.len() < raw.len() {
        (codec.tag(), codec.param(), payload)
    } else {
        (codec::STORED, 0, raw.to_vec())
    };
    let mut value = Vec::with_capacity(HEADER + payload.len());
    value.push(tag);
    value.push(param);
    value.extend((raw.len() as u64).to_le_bytes());
    value.extend(payload);
    Ok(value)
}

pub(crate) fn decode(value: &[u8], id: &[u8; 32]) -> Result<Vec<u8>> {
    if value.len() < HEADER {
        return Err(Error::Corrupt("packed original is truncated"));
    }
    let len = u64::from_le_bytes(value[2..HEADER].try_into().expect("eight bytes"));
    let raw = codec::decompress(value[0], &value[HEADER..], len)?;
    if raw.len() as u64 != len || blake3::hash(&raw).as_bytes() != id {
        return Err(Error::Corrupt(
            "original bytes do not match the blob identity",
        ));
    }
    Ok(raw)
}

pub(crate) fn unpack_record(bytes: &[u8], id: &[u8; 32]) -> Result<Vec<u8>> {
    let record = rkyv::from_bytes::<RawBlobRecord, ArchiveError>(&aligned(bytes))?;
    if record.original_len != record.raw_bytes.len() as u64
        || &record.raw_blake3 != id
        || blake3::hash(&record.raw_bytes).as_bytes() != id
    {
        return Err(Error::Corrupt(
            "original bytes do not match the blob identity",
        ));
    }
    Ok(record.raw_bytes)
}

/// Pack and verify each original of a group, on up to `threads` threads, keeping the order.
fn encode_group(
    codec: Codec,
    group: &[([u8; 32], Vec<u8>)],
    threads: usize,
) -> Result<Vec<Vec<u8>>> {
    let one = |(id, raw): &([u8; 32], Vec<u8>)| -> Result<Vec<u8>> {
        let packed = encode(codec, raw)?;
        // Lossless before the LZ4 copy goes away: the packed value must decode to the same bytes.
        decode(&packed, id)?;
        Ok(packed)
    };
    let threads = threads.clamp(1, group.len().max(1));
    if threads == 1 {
        return group.iter().map(one).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut results: Vec<Option<Result<Vec<u8>>>> = (0..group.len()).map(|_| None).collect();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(item) = group.get(at) else { break };
                        done.push((at, one(item)));
                    }
                    done
                })
            })
            .collect();
        for worker in workers {
            for (at, result) in worker.join().expect("packing thread panicked") {
                results[at] = Some(result);
            }
        }
    });
    results
        .into_iter()
        .map(|result| result.expect("every original was packed"))
        .collect()
}

impl Vault {
    /// Move up to `max_originals` LZ4 originals to the packed keyspace, committing every
    /// `batch_bytes` of input. Safe to run beside writers and readers; an interrupted call
    /// leaves every original readable in exactly one of the two keyspaces or in both.
    pub fn pack_originals(
        &self,
        codec: Codec,
        max_originals: u64,
        batch_bytes: u64,
    ) -> Result<PackReport> {
        self.pack_originals_on(codec, max_originals, batch_bytes, 1)
    }

    /// [`Self::pack_originals`] compressing each group of up to `batch_bytes` of input on up to
    /// `threads` threads. The packed bytes and the order of the commits are the same.
    pub fn pack_originals_on(
        &self,
        codec: Codec,
        max_originals: u64,
        batch_bytes: u64,
        threads: usize,
    ) -> Result<PackReport> {
        let start = Instant::now();
        let mut report = PackReport::default();
        // One packer at a time per vault: the state lock also serializes concurrent callers.
        let mut state = self
            .pack_state
            .lock()
            .map_err(|_| Error::Corrupt("packing state lock poisoned"))?;
        let from_start = state.cursor.is_none();
        let snapshot = self.db.snapshot();
        let mut iter = match state.cursor {
            Some(after) => snapshot.range(
                &self.keys[BLOBS],
                (Bound::Excluded(after.to_vec()), Bound::Unbounded),
            ),
            None => snapshot.iter(&self.keys[BLOBS]),
        };
        let mut last = None;
        let exhausted = loop {
            // Read a group of originals up to `batch_bytes` of input, pack it, commit it.
            let (mut group, mut group_bytes, mut end) = (Vec::new(), 0u64, false);
            while report.packed + (group.len() as u64) < max_originals && group_bytes < batch_bytes
            {
                let Some(entry) = iter.next() else {
                    end = true;
                    break;
                };
                let (key, value) = entry.into_inner()?;
                let id: [u8; 32] = key
                    .as_ref()
                    .try_into()
                    .map_err(|_| Error::Corrupt("blob key is not a BLAKE3 hash"))?;
                let raw = unpack_record(&value, &id)?;
                group_bytes += raw.len() as u64;
                group.push((id, raw));
            }
            if !group.is_empty() {
                let packed = encode_group(codec, &group, threads)?;
                let mut batch = self.db.batch().durability(Some(self.durability));
                for ((id, raw), packed) in group.iter().zip(packed) {
                    report.packed += 1;
                    report.stored += u64::from(packed[0] == codec::STORED);
                    report.raw_bytes += raw.len() as u64;
                    report.packed_bytes += packed.len() as u64;
                    batch.insert(&self.keys[PACKED], id.to_vec(), packed);
                    batch.remove(&self.keys[BLOBS], id.to_vec());
                    last = Some(*id);
                }
                batch.commit()?;
            }
            if end {
                break true;
            }
            if report.packed == max_originals {
                break iter.next().is_none();
            }
        };
        drop(iter);
        drop(snapshot);
        state.unreclaimed += report.packed;
        // A scan that resumed from a cursor may have missed keys written before it, so only a
        // scan from the first key that found nothing left can say the keyspace is done.
        state.cursor = if exhausted { None } else { last };
        report.done = exhausted && from_start;
        if report.done && state.unreclaimed > 0 {
            // Deletions keep the moved LZ4 originals on disk until their tables are rewritten.
            self.keys[BLOBS].major_compact()?;
            state.unreclaimed = 0;
            report.compacted = true;
        }
        report.millis = start.elapsed().as_millis() as u64;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use arco_proto::{GraphBatch, NewNode};
    use fjall::PersistMode;

    use super::*;

    fn fixtures() -> Vec<Vec<u8>> {
        let mail =
            "From: a@example.test\r\nSubject: preventivo\r\n\r\nIn allegato il preventivo.\r\n"
                .repeat(300)
                .into_bytes();
        let mut seed = 0x0bad_cafeu32;
        let noise: Vec<u8> = (0..50_000)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        vec![mail, noise, b"x".to_vec(), Vec::new()]
    }

    #[test]
    fn packing_keeps_every_original_byte_for_byte() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let originals = fixtures();
        let uids = {
            let vault = Vault::open(folder.path(), PersistMode::SyncAll)?;
            let uids = vault
                .graph_put_batch(GraphBatch {
                    nodes: originals
                        .iter()
                        .map(|b| NewNode::public("artifact", b.as_slice()))
                        .collect(),
                    edges: vec![],
                })?
                .nodes;
            let before = vault.snapshot()?;
            for codec in [Codec::Xz { preset: 6 }, Codec::Brotli { quality: 5 }] {
                // The first pass moves everything; the second finds nothing left.
                let report = vault.pack_originals(codec, u64::MAX, 1)?;
                assert!(report.done);
                assert_eq!(report.packed, if codec.name() == "xz" { 4 } else { 0 });
            }
            assert!(
                vault
                    .db
                    .snapshot()
                    .iter(&vault.keys[BLOBS])
                    .next()
                    .is_none()
            );
            // A snapshot taken before packing still reads the LZ4 copies.
            for (uid, original) in uids.iter().zip(&originals) {
                assert_eq!(before.original(*uid)?.as_ref(), Some(original));
            }
            // Writing an original that is already packed does not store a second copy.
            vault.graph_put_batch(GraphBatch {
                nodes: vec![NewNode::public("artifact", originals[0].as_slice())],
                edges: vec![],
            })?;
            assert!(
                vault
                    .db
                    .snapshot()
                    .iter(&vault.keys[BLOBS])
                    .next()
                    .is_none()
            );
            vault.flush()?;
            uids
        };
        let vault = Vault::open(folder.path(), PersistMode::SyncAll)?;
        let snapshot = vault.snapshot()?;
        for (uid, original) in uids.iter().zip(&originals) {
            assert_eq!(snapshot.original(*uid)?.as_ref(), Some(original));
        }
        Ok(())
    }

    #[test]
    fn packing_on_several_threads_stores_the_same_bytes_in_the_same_rounds() -> Result<()> {
        let mut originals = fixtures();
        for n in 0..40u32 {
            originals.push(
                format!("preventivo {n} ")
                    .repeat(200 + n as usize)
                    .into_bytes(),
            );
        }
        type Packed = (Vec<PackReport>, Vec<(Vec<u8>, Vec<u8>)>);
        let packed = |threads: usize| -> Result<Packed> {
            let folder = tempfile::tempdir()?;
            let vault = Vault::open(folder.path(), PersistMode::SyncAll)?;
            vault.graph_put_batch(GraphBatch {
                nodes: originals
                    .iter()
                    .map(|b| NewNode::public("artifact", b.as_slice()))
                    .collect(),
                edges: vec![],
            })?;
            let mut reports = Vec::new();
            loop {
                let mut report =
                    vault.pack_originals_on(Codec::Brotli { quality: 5 }, 9, 20_000, threads)?;
                report.millis = 0;
                let done = report.done;
                reports.push(report);
                if done {
                    break;
                }
            }
            let snapshot = vault.db.snapshot();
            let values = snapshot
                .iter(&vault.keys[PACKED])
                .map(|entry| {
                    let (key, value) = entry.into_inner()?;
                    Ok((key.to_vec(), value.to_vec()))
                })
                .collect::<Result<Vec<_>>>()?;
            Ok((reports, values))
        };
        let one = packed(1)?;
        assert_eq!(one.1.len(), originals.len());
        assert_eq!(packed(4)?, one);
        assert_eq!(packed(64)?, one);
        Ok(())
    }

    #[test]
    fn incompressible_originals_are_stored_and_small_batches_resume() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let vault = Vault::open(folder.path(), PersistMode::Buffer)?;
        let originals = fixtures();
        let uids = vault
            .graph_put_batch(GraphBatch {
                nodes: originals
                    .iter()
                    .map(|b| NewNode::public("artifact", b.as_slice()))
                    .collect(),
                edges: vec![],
            })?
            .nodes;
        let codec = Codec::Xz { preset: 9 };
        let mut total = PackReport::default();
        loop {
            let report = vault.pack_originals(codec, 1, u64::MAX)?;
            total.packed += report.packed;
            total.stored += report.stored;
            if report.done {
                break;
            }
        }
        assert_eq!(total.packed, 4);
        // Noise, one byte and the empty original do not shrink.
        assert_eq!(total.stored, 3);
        let snapshot = vault.snapshot()?;
        for (uid, original) in uids.iter().zip(&originals) {
            assert_eq!(snapshot.original(*uid)?.as_ref(), Some(original));
        }
        Ok(())
    }

    #[test]
    fn rounds_resume_after_the_cursor_and_compact_once_done() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let vault = Vault::open(folder.path(), PersistMode::Buffer)?;
        let mut originals: Vec<Vec<u8>> = (0..40)
            .map(|i| format!("nota {i} ").repeat(200).into_bytes())
            .collect();
        let put = |batch: &[Vec<u8>]| -> Result<Vec<arco_proto::Uid>> {
            Ok(vault
                .graph_put_batch(GraphBatch {
                    nodes: batch
                        .iter()
                        .map(|b| NewNode::public("artifact", b.as_slice()))
                        .collect(),
                    edges: vec![],
                })?
                .nodes)
        };
        let mut uids = put(&originals)?;
        vault.flush()?;
        let codec = Codec::Brotli { quality: 5 };
        let first = vault.pack_originals(codec, 7, u64::MAX)?;
        assert_eq!(
            (first.packed, first.done, first.compacted),
            (7, false, false)
        );
        // Originals written mid-run may sort before the cursor: the final full pass finds them.
        let late: Vec<Vec<u8>> = (0..10)
            .map(|i| format!("tardi {i} ").repeat(200).into_bytes())
            .collect();
        uids.extend(put(&late)?);
        originals.extend(late);
        let mut total = first.packed;
        let last = loop {
            let report = vault.pack_originals(codec, 7, u64::MAX)?;
            total += report.packed;
            if report.done {
                break report;
            }
            assert!(!report.compacted);
        };
        assert_eq!(total, 50);
        assert!(last.compacted);
        assert!(
            vault
                .db
                .snapshot()
                .iter(&vault.keys[BLOBS])
                .next()
                .is_none()
        );
        // Nothing moved since the compaction: the next done round does not compact again.
        let idle = vault.pack_originals(codec, 7, u64::MAX)?;
        assert_eq!((idle.packed, idle.done, idle.compacted), (0, true, false));
        let snapshot = vault.snapshot()?;
        for (uid, original) in uids.iter().zip(&originals) {
            assert_eq!(snapshot.original(*uid)?.as_ref(), Some(original));
        }
        Ok(())
    }

    #[test]
    fn damaged_packed_values_are_reported() {
        let id = *blake3::hash(b"ciao").as_bytes();
        let mut value = encode(Codec::Xz { preset: 1 }, &b"ciao".repeat(100)).unwrap();
        assert!(decode(&value, &id).is_err());
        value.truncate(5);
        assert!(decode(&value, &id).is_err());
        let good = encode(Codec::Xz { preset: 1 }, b"ciao").unwrap();
        assert_eq!(decode(&good, &id).unwrap(), b"ciao");
    }
}

#[cfg(test)]
mod native_text_tests {
    use arco_proto::{GraphBatch, NewNode};
    use fjall::PersistMode;

    use crate::{Result, Vault, VaultOptions};

    #[test]
    fn originals_above_the_threshold_have_no_native_text() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let options = VaultOptions {
            native_text_max_bytes: Some(16),
            ..VaultOptions::default()
        };
        let vault = Vault::open_with_options(folder.path(), PersistMode::Buffer, options)?;
        let long = "preventivo computer portatile, offerta valida trenta giorni";
        let uids = vault
            .graph_put_batch(GraphBatch {
                nodes: vec![
                    NewNode::public("persona", "preventivo"),
                    NewNode::public("documento", long),
                ],
                edges: vec![],
            })?
            .nodes;
        let view = vault.snapshot()?;
        assert!(view.normalized_text(uids[0])?.is_some());
        assert!(view.normalized_text(uids[1])?.is_none());
        let found = view.search_node_text("preventivo", 10)?;
        assert_eq!(found.iter().collect::<Vec<_>>(), vec![uids[0]]);
        assert_eq!(view.original(uids[1])?.as_deref(), Some(long.as_bytes()));
        Ok(())
    }
}
