//! QC6. Fresh authorized snapshots read one real incoming edge on two real nodes.
//! Synthetic persisted ACL checkpoints model additional visible UIDs without allocating node rows.
//! The query must return UID 1 on every iteration. Per case: warm the mask, run 32 warmup
//! queries and measure 256 more. Repeat after reopening in reverse fixture order.
//! Both members of each pair exceed the separate 256 KiB series-cache cutoff.
//!
//! From the repository root, use the project's Rust 1.90 toolchain. This creates a standalone
//! benchmark in a temporary directory, using the checked-out core and locked dependencies:
//!
//! ```sh
//! bench_dir=$(mktemp -d)
//! cp Cargo.lock "$bench_dir/"
//! cat > "$bench_dir/Cargo.toml" <<EOF
//! [package]
//! name = "arco-qc6"
//! version = "0.1.0"
//! edition = "2024"
//! [[bin]]
//! name = "arco-qc6"
//! path = "$PWD/docs/_preanalisi/codex/prove/r08_cache_acl.rs"
//! [dependencies]
//! arco-core = { path = "$PWD/crates/arco-core" }
//! arco-proto = { path = "$PWD/crates/arco-proto" }
//! fjall = "=3.1.13"
//! roaring = "=0.11.5"
//! rkyv = "=0.8.18"
//! EOF
//! cargo build --manifest-path "$bench_dir/Cargo.toml" --release
//! "$bench_dir/target/release/arco-qc6" prepare "$bench_dir/vaults"
//! "$bench_dir/target/release/arco-qc6" measure "$bench_dir/vaults" > "$bench_dir/qc6.csv"
//! ```
use arco_core::{PersistMode, Vault};
use arco_proto::{Endpoint, GraphBatch, NewEdge, NewNode, PostingPatch};
use fjall::{Database, KeyspaceCreateOptions};
use roaring::RoaringTreemap;
use std::fs;
use std::path::Path;
use std::time::Instant;

const CASES: [(&str, u64, u64, bool); 4] = [
    ("dense_below", 3_000_000, 63, true),
    ("dense_above", 3_000_000, 64, true),
    ("sparse_below", 250_001, 2_900, false),
    ("sparse_above", 250_001, 3_100, false),
];

fn mask(count: u64, buckets: u64, dense: bool) -> RoaringTreemap {
    // UID 1 and the first bucket's UID 2 are the real endpoints. Keep the same
    // cardinality on both sides of the threshold within each distribution.
    let remaining = count - 1;
    let mut bitmap = RoaringTreemap::new();
    bitmap.insert(1);
    for bucket in 0..buckets {
        let in_bucket = remaining / buckets + u64::from(bucket < remaining % buckets);
        for slot in 0..in_bucket {
            let low = if dense {
                2 + ((slot * 7919) % 65534)
            } else {
                2 + slot * 512
            };
            bitmap.insert(bucket * 65536 + low);
        }
    }
    bitmap
}

const READY: &str = "arco_qc6_fixture_v1.ready";

fn prepare(root: &Path) {
    fs::create_dir_all(root).expect("cannot create scratch directory");
    assert!(!root.join(READY).exists(), "QC6 fixture already prepared");
    for (name, ..) in CASES {
        assert!(
            !root.join(name).exists(),
            "refusing existing fixture path: {name}"
        );
    }
    for (name, count, buckets, dense) in CASES {
        let dir = root.join(name);
        let empty = RoaringTreemap::new();
        let m = mask(count, buckets, dense);
        assert!(m.contains(1) && m.contains(2));
        assert_eq!(m.len(), count);
        assert_eq!(m.serialized_size() <= 512 * 1024, name.ends_with("_below"));
        let mut added = Vec::new();
        m.serialize_into(&mut added).unwrap();
        let mut removed = Vec::new();
        empty.serialize_into(&mut removed).unwrap();
        let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&PostingPatch {
            is_branch_checkpoint: true,
            added_bytes: added,
            removed_bytes: removed,
        })
        .unwrap()
        .to_vec();
        fs::create_dir(&dir).expect("refusing to overwrite an existing fixture directory");
        let vault = Vault::open(&dir, PersistMode::Buffer).unwrap();
        let commit = vault
            .graph_put_batch(GraphBatch {
                nodes: vec![
                    NewNode::public("fixture", b"one"),
                    NewNode::public("fixture", b"two"),
                ],
                edges: vec![NewEdge {
                    source: Endpoint::New(0),
                    target: Endpoint::New(1),
                    predicate: "check".into(),
                    properties: Default::default(),
                }],
            })
            .unwrap();
        assert_eq!(commit.nodes, vec![1, 2]);
        assert_eq!(commit.revision, 1);
        vault.flush().unwrap();
        drop(vault);
        let db = Database::builder(&dir).open().unwrap();
        let acl = db
            .keyspace("ks_acl_motifs", KeyspaceCreateOptions::default)
            .unwrap();
        let mut batch = db.batch().durability(Some(PersistMode::SyncAll));
        // Key format is access_key(branch, dimension, value) + revision (all integers big endian).
        for dim in [0u8, 1] {
            let mut k = vec![1];
            k.extend(0u64.to_be_bytes());
            k.push(dim);
            k.extend(0u32.to_be_bytes());
            k.extend(1u64.to_be_bytes());
            batch.insert(&acl, k, bytes.clone());
        }
        batch.commit().unwrap();
        println!("prepared {name}\t{count}\t{}", m.serialized_size());
    }
    fs::File::create_new(root.join(READY)).expect("could not mark the fixture complete");
}

fn measure(root: &Path, round: usize) {
    for case in (0..4).map(|p| if round % 2 == 1 { 3 - p } else { p }) {
        let (name, count, _, _) = CASES[case];
        let vault = Vault::open(root.join(name), PersistMode::Buffer).unwrap();
        let visible = vault.snapshot().unwrap().visible_mask().unwrap();
        assert_eq!(visible.len(), count);
        let size = visible.serialized_size();
        drop(visible);
        let target: RoaringTreemap = [1u64].into_iter().collect();
        let mut timings = Vec::new();
        for j in 0..288 {
            let start = Instant::now();
            let found = vault.snapshot().unwrap().incoming(2, "check").unwrap();
            let ns = start.elapsed().as_nanos();
            assert_eq!(found, target);
            if j >= 32 {
                timings.push(ns);
            }
        }
        timings.sort_unstable();
        let p = |pct: usize| (timings[(timings.len() * pct).div_ceil(100) - 1] as f64) / 1000.;
        println!(
            "{round},{name},{count},{size},{:.3},{:.3},{:.3}",
            p(50),
            p(95),
            p(99)
        );
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 3 || !matches!(args[1].as_str(), "prepare" | "measure") {
        eprintln!("Usage: arco-qc6 prepare|measure SCRATCH_DIRECTORY");
        std::process::exit(2);
    }
    let dir = Path::new(&args[2]);
    if args[1] == "prepare" {
        prepare(dir);
    } else {
        assert!(
            dir.join(READY).is_file(),
            "fixture is absent or not fully prepared"
        );
        for (name, ..) in CASES {
            assert!(
                dir.join(name).join("version").is_file(),
                "missing fixture vault: {name}"
            );
        }
        println!("round,fixture,count,bytes,p50_us,p95_us,p99_us");
        for i in 0..2 {
            measure(dir, i);
        }
    }
}
