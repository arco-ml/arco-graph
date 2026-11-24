use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use arco_core::{PersistMode, Vault};
use arco_proto::{GraphBatch, NewNode};

pub(crate) fn run(samples: usize) -> Result<(), Box<dyn std::error::Error>> {
    if samples == 0 || samples > 10_000 {
        return Err("compression sample count must be between 1 and 10000".into());
    }
    println!(
        "group,codec,count,logical_bytes,allocated_bytes,write_p50_ms,write_p95_ms,write_p99_ms,read_p50_ms,read_p95_ms,read_p99_ms"
    );
    for (group, compressible) in [("text", true), ("high_entropy", false)] {
        let originals: Vec<_> = (0..samples)
            .map(|index| original(index, compressible))
            .collect();
        let logical: usize = originals.iter().map(Vec::len).sum();
        for compressed in [true, false] {
            let folder = tempfile::tempdir()?;
            let codec = if compressed { "lz4" } else { "none" };
            let mut writes = Vec::with_capacity(samples);
            let mut ids = Vec::with_capacity(samples);
            {
                let vault = Vault::open_with_blob_compression(
                    folder.path(),
                    PersistMode::SyncAll,
                    compressed,
                )?;
                for original in &originals {
                    let batch = GraphBatch {
                        nodes: vec![NewNode::public("artifact", original.clone())],
                        edges: vec![],
                    };
                    let started = Instant::now();
                    let commit = vault.graph_put_batch(batch)?;
                    writes.push(started.elapsed());
                    ids.push(commit.nodes[0]);
                }
                vault.flush()?;
            }
            let physical = allocated(folder.path())?;
            let vault =
                Vault::open_with_blob_compression(folder.path(), PersistMode::SyncAll, compressed)?;
            let snapshot = vault.snapshot()?;
            let mut reads = Vec::with_capacity(samples);
            for (&uid, expected) in ids.iter().zip(&originals) {
                let started = Instant::now();
                let recovered = snapshot.original(uid)?;
                reads.push(started.elapsed());
                if recovered.as_deref() != Some(expected.as_slice()) {
                    return Err("compression run changed the original payload".into());
                }
            }
            let stats = [percentiles(writes), percentiles(reads)].concat();
            println!(
                "{group},{codec},{samples},{logical},{physical},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3}",
                stats[0], stats[1], stats[2], stats[3], stats[4], stats[5],
            );
        }
    }
    Ok(())
}

pub(crate) fn percentiles(mut samples: Vec<Duration>) -> [f64; 3] {
    samples.sort_unstable();
    [50, 95, 99].map(|p| {
        let index = (samples.len() * p).div_ceil(100).saturating_sub(1);
        samples
            .get(index)
            .map_or(0.0, |time| time.as_secs_f64() * 1000.0)
    })
}

fn original(index: usize, compressible: bool) -> Vec<u8> {
    let sizes = [1024, 4096, 16384, 65536, 262144];
    let size = sizes[index % sizes.len()];
    if compressible {
        let line = format!("{{\"id\":{index},\"type\":\"note\",\"text\":\"Arco Graph\"}}\n");
        return line.bytes().cycle().take(size).collect();
    }
    let mut state = index as u64 + 0xc001_d00d;
    (0..size)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

fn allocated(directory: &Path) -> std::io::Result<u64> {
    let mut bytes = 0;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        if metadata.is_dir() {
            bytes += allocated(&entry.path())?;
        } else {
            bytes += allocated_file(&metadata);
        }
    }
    Ok(bytes)
}

#[cfg(unix)]
fn allocated_file(metadata: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    metadata.blocks() * 512
}

#[cfg(not(unix))]
fn allocated_file(metadata: &fs::Metadata) -> u64 {
    metadata.len()
}
