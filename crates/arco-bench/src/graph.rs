use std::path::Path;
use std::sync::Barrier;
use std::time::{Duration, Instant};

mod lifecycle;
mod revisions;
pub(crate) use lifecycle::Targets;

use arco_core::{BatchTimings, PersistMode, Vault};
use arco_proto::{
    AccessRing, BranchId, BranchPolicy, Direction, Endpoint, GraphBatch, NewEdge, NewNode, Pattern,
    ReadContext, Uid,
};

type BenchResult<T> = Result<T, Box<dyn std::error::Error>>;
type BatchPhase = (&'static str, fn(&BatchTimings) -> Duration);

const EDGE_BATCH: usize = 10_000;
const BRANCHES: usize = 20;
const MAX_DEGREE: usize = 10_000;
const PREDICATES: [&str; 3] = ["mentions", "supports", "relates"];
const SAFE_PAYLOAD: &[u8] = b"Benchmark fixture";
const SEED: u64 = 0xa4c0_0001;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Profile {
    AllModes,
    Buffer,
    BufferExtended,
    Revisions { trials: usize, cross_branch: bool },
    Lifecycle { targets: Targets, trials: usize },
}

impl Profile {
    pub(crate) fn lifecycle(targets: Targets) -> Self {
        Self::Lifecycle {
            targets,
            trials: 256,
        }
    }
}

pub(crate) fn run(nodes: usize, edges: usize, profile: Profile) -> BenchResult<()> {
    if nodes < 2 * EDGE_BATCH + BRANCHES || edges > (nodes - BRANCHES) * MAX_DEGREE {
        return Err("invalid scale for the fixed degree cap and batch size".into());
    }
    let base_nodes = nodes - BRANCHES;
    let directory = tempfile::tempdir()?;
    let read_context = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: (1..=10).collect(),
    };
    eprintln!("loading {nodes} nodes, {edges} edges, seed {SEED:#x}");
    let (branch, query_nodes) = load(directory.path(), base_nodes, edges, &read_context)?;
    if let Profile::Revisions {
        trials,
        cross_branch,
    } = profile
    {
        let vault = Vault::open(directory.path(), PersistMode::Buffer)?;
        if cross_branch {
            return revisions::measure_branches(&vault, &read_context, branch, trials);
        }
        return revisions::measure(&vault, &read_context, branch, query_nodes[0], trials);
    }
    let probe = std::process::Command::new(std::env::current_exe()?)
        .arg("--rss-worker")
        .arg(directory.path())
        .output()?;
    if !probe.status.success() {
        return Err("idle RSS probe failed".into());
    }
    eprintln!("{}", std::str::from_utf8(&probe.stdout)?.trim());
    println!("mode,condition,operation,samples,p50_ms,p95_ms,p99_ms");
    if let Profile::Lifecycle { targets, trials } = profile {
        let vault = Vault::open(directory.path(), PersistMode::Buffer)?;
        return lifecycle::measure(&vault, &read_context, branch, base_nodes, targets, trials);
    }
    let rounds = if profile == Profile::BufferExtended {
        eprintln!("extended warm profile: 8 rounds per reader, 64 cycles per writer");
        8
    } else {
        1
    };
    for (label, mode) in [
        ("buffer", PersistMode::Buffer),
        ("sync-data", PersistMode::SyncData),
        ("sync-all", PersistMode::SyncAll),
    ] {
        if matches!(profile, Profile::Buffer | Profile::BufferExtended) && label != "buffer" {
            break;
        }
        let vault = Vault::open(directory.path(), mode)?;
        let started = Instant::now();
        let cold = vault.snapshot_for(branch, None, &read_context)?;
        let reached = cold.traverse(query_nodes[0], PREDICATES[0], 4, Direction::Forward)?;
        std::hint::black_box(reached);
        print_result(
            label,
            "first-after-reopen",
            "traverse4",
            vec![started.elapsed()],
        );
        drop(cold);
        measure(
            &vault,
            &read_context,
            label,
            branch,
            base_nodes,
            &query_nodes,
            rounds,
        )?;
    }
    Ok(())
}

fn load(
    path: &Path,
    nodes: usize,
    edges: usize,
    context: &ReadContext,
) -> BenchResult<(BranchId, Vec<Uid>)> {
    let started = Instant::now();
    let vault = Vault::open(path, PersistMode::Buffer)?;
    for first in (1..=nodes).step_by(EDGE_BATCH) {
        let last = (first + EDGE_BATCH - 1).min(nodes);
        let group = (first..=last)
            .map(|id| {
                let bytes = if id <= 100 {
                    format!("{{\"row\":{id},\"title\":\"synthetic sample\"}}\n")
                        .repeat(id * 8)
                        .into_bytes()
                } else {
                    id.to_be_bytes().to_vec()
                };
                NewNode::public("note", bytes)
            })
            .collect();
        vault.graph_put_batch(GraphBatch {
            nodes: group,
            edges: vec![],
        })?;
    }
    eprintln!(
        "root nodes loaded in {:.1}s",
        started.elapsed().as_secs_f64()
    );
    let mut generator = Edges::new(nodes);
    load_edges(&vault, 0, &mut generator, edges / 2)?;
    let candidates: Vec<Uid> = generator
        .degrees
        .iter()
        .enumerate()
        .filter(|(_, degree)| (6..=80).contains(*degree))
        .map(|(index, _)| index as Uid + 1)
        .collect();
    let query_nodes: Vec<Uid> = if candidates.is_empty() {
        vec![1]
    } else {
        let count = candidates.len().min(96);
        (0..count)
            .map(|i| candidates[i * candidates.len() / count])
            .collect()
    };
    eprintln!(
        "{} traversal anchors sampled from shared-graph sources with degree 6–80",
        query_nodes.len()
    );

    eprintln!(
        "shared edges loaded in {:.1}s",
        started.elapsed().as_secs_f64()
    );
    let mut branch = 0;
    let rings = [
        AccessRing::Public,
        AccessRing::Operational,
        AccessRing::Coordination,
        AccessRing::Secret,
    ];
    for index in 0..BRANCHES {
        let parent = if index < 3 { branch } else { 0 };
        branch = vault
            .fork_with_policy(
                parent,
                &format!("bench-{index}"),
                "synthetic scenario",
                Some(BranchPolicy {
                    ring: AccessRing::Secret,
                    scopes: context.allowed_scopes.clone(),
                }),
            )?
            .branch_id;
        let mut draft = NewNode::public(
            "scenario",
            format!("synthetic scenario {index}").into_bytes(),
        );
        draft.access_ring = rings[index % rings.len()];
        draft.scope_id = (index % 10 + 1) as u32;
        vault.graph_put_batch_on(
            branch,
            GraphBatch {
                nodes: vec![draft],
                edges: vec![],
            },
        )?;
        let remaining = edges - edges / 2;
        let count = remaining / BRANCHES + usize::from(index < remaining % BRANCHES);
        load_edges(&vault, branch, &mut generator, count)?;
    }
    vault.flush()?;
    eprintln!(
        "dataset flushed in {:.1}s; maximum generated out-degree {}",
        started.elapsed().as_secs_f64(),
        generator.degrees.iter().max().copied().unwrap_or(0)
    );
    Ok((branch, query_nodes))
}

fn load_edges(
    vault: &Vault,
    branch: BranchId,
    generator: &mut Edges,
    count: usize,
) -> BenchResult<()> {
    for first in (0..count).step_by(EDGE_BATCH) {
        let batch = GraphBatch {
            nodes: vec![],
            edges: (first..(first + EDGE_BATCH).min(count))
                .map(|_| generator.next())
                .collect(),
        };
        vault.graph_put_batch_on(branch, batch)?;
    }
    Ok(())
}

struct Edges {
    rng: u64,
    degrees: Vec<usize>,
    cumulative: Vec<f64>,
}

impl Edges {
    fn new(nodes: usize) -> Self {
        let mut sum = 0.0;
        let cumulative = (1..=nodes)
            .map(|rank| {
                sum += (rank as f64).powf(-1.0 / (2.1 - 1.0));
                sum
            })
            .collect();
        Self {
            rng: SEED,
            degrees: vec![0; nodes],
            cumulative,
        }
    }

    fn next(&mut self) -> NewEdge {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        let nodes = self.degrees.len();
        let unit = (self.rng >> 11) as f64 / ((1_u64 << 53) as f64);
        let rank = unit * self.cumulative[nodes - 1];
        let mut from = self
            .cumulative
            .partition_point(|&value| value <= rank)
            .min(nodes - 1);
        while self.degrees[from] == MAX_DEGREE {
            from = (from + 1) % nodes;
        }
        let distance = self.degrees[from];
        self.degrees[from] += 1;
        let to = (from * 7919 + distance) % nodes;
        edge(
            from as Uid + 1,
            to as Uid + 1,
            PREDICATES[distance % PREDICATES.len()],
        )
    }
}

fn edge(from: Uid, to: Uid, predicate: &str) -> NewEdge {
    NewEdge {
        properties: Default::default(),
        source: Endpoint::Existing(from),
        predicate: predicate.into(),
        target: Endpoint::Existing(to),
    }
}

fn measure(
    vault: &Vault,
    context: &ReadContext,
    mode: &str,
    branch: BranchId,
    nodes: usize,
    query_nodes: &[Uid],
    rounds: usize,
) -> BenchResult<()> {
    let start = Barrier::new(10);
    let pattern = Pattern::All(
        PREDICATES
            .map(|name| Pattern::Predicate(name.into()))
            .to_vec(),
    );
    let mut traversal = vec![];
    let mut intersection = vec![];
    let mut reads = vec![];
    let mut writes = vec![];
    let mut batch_profiles = vec![];
    let mut originals = vec![];
    let mut forks = vec![];
    let mut discards = vec![];
    let write_predicate = format!("bench-write-{mode}");
    std::thread::scope(|scope| -> arco_core::Result<()> {
        let mut readers = vec![];
        let mut writers = vec![];
        for reader in 0..8 {
            let barrier = &start;
            let pattern = &pattern;
            readers.push(scope.spawn(move || -> arco_core::Result<_> {
                let mut paths = vec![];
                let mut clauses = vec![];
                let mut blobs = vec![];
                barrier.wait();
                for _ in 0..rounds {
                    for offset in 0..12 {
                        let began = Instant::now();
                        let view = vault.snapshot_for(branch, None, context)?;
                        let uid = query_nodes[(reader * 12 + offset) % query_nodes.len()];
                        std::hint::black_box(view.traverse(
                            uid,
                            PREDICATES[offset % 3],
                            4,
                            Direction::Forward,
                        )?);
                        paths.push(began.elapsed());

                        let began = Instant::now();
                        std::hint::black_box(view.original((1 + reader * 12 + offset) as Uid)?);
                        blobs.push(began.elapsed());
                    }
                    let began = Instant::now();
                    let view = vault.snapshot_for(branch, None, context)?;
                    std::hint::black_box(view.pattern_intersect(pattern)?);
                    clauses.push(began.elapsed());
                }
                Ok((paths, clauses, blobs))
            }));
        }
        for writer in 0..2 {
            let barrier = &start;
            let predicate = &write_predicate;
            writers.push(scope.spawn(move || -> arco_core::Result<_> {
                let mut batches = vec![];
                let mut blobs = vec![];
                let mut forks = vec![];
                let mut discards = vec![];
                barrier.wait();
                let writer_cycles = 8 * rounds;
                for repeat in 0..writer_cycles {
                    let from = (1 + repeat + writer * writer_cycles) as Uid;
                    let batch = GraphBatch {
                        nodes: vec![],
                        edges: (0..EDGE_BATCH)
                            .map(|i| {
                                edge(
                                    from,
                                    (1 + (i + writer * EDGE_BATCH) % nodes) as Uid,
                                    predicate,
                                )
                            })
                            .collect(),
                    };
                    let began = Instant::now();
                    let (_, profile) = vault.graph_put_batch_profiled_on(branch, batch)?;
                    batches.push((began.elapsed(), profile, writer, repeat + 1));
                    let began = Instant::now();
                    vault.graph_put_batch_on(
                        branch,
                        GraphBatch {
                            nodes: vec![NewNode::public("artifact", SAFE_PAYLOAD)],
                            edges: vec![],
                        },
                    )?;
                    blobs.push(began.elapsed());
                    let began = Instant::now();
                    let trial = vault.fork(branch, "bench-fork", "time the lifecycle")?;
                    forks.push(began.elapsed());
                    let began = Instant::now();
                    vault.discard(trial.branch_id, "measurement complete")?;
                    discards.push(began.elapsed());
                }
                Ok((batches, blobs, forks, discards))
            }));
        }
        for handle in readers {
            let (paths, clauses, blobs) = handle.join().expect("reader panicked")?;
            traversal.extend(paths);
            intersection.extend(clauses);
            reads.extend(blobs);
        }
        for handle in writers {
            let (batches, blobs, branch_forks, branch_discards) =
                handle.join().expect("writer panicked")?;
            writes.extend(batches.iter().map(|(duration, _, _, _)| *duration));
            batch_profiles.extend(batches);
            originals.extend(blobs);
            forks.extend(branch_forks);
            discards.extend(branch_discards);
        }
        Ok(())
    })?;

    if let Some((total, profile, writer, iteration)) =
        batch_profiles.iter().max_by_key(|(total, _, _, _)| total)
    {
        eprintln!(
            "slowest {mode} batch {total:?} (writer {writer}, iteration {iteration}): {profile:?}"
        );
    }
    for (operation, samples) in [
        ("traverse4", traversal),
        ("intersection3", intersection),
        ("read-original", reads),
        ("batch10000", writes),
        ("write-original", originals),
    ] {
        print_result(mode, "warm-8r-2w", operation, samples);
    }

    let phases: [BatchPhase; 4] = [
        ("writer-wait", |timing| timing.writer_wait),
        ("writer-prepare", |timing| timing.prepare),
        ("writer-postings", |timing| timing.postings),
        ("writer-commit", |timing| timing.commit),
    ];
    for (operation, phase) in phases {
        print_result(
            mode,
            "warm-8r-2w",
            operation,
            batch_profiles.iter().map(|(_, p, _, _)| phase(p)).collect(),
        );
    }
    print_result(mode, "warm-8r-2w", "fork", forks);
    print_result(mode, "warm-8r-2w", "discard", discards);

    let trial = vault.fork(branch, "bench-merge", "time merge with one delta")?;
    vault.graph_put_batch_on(
        trial.branch_id,
        GraphBatch {
            nodes: vec![NewNode::public("note", SAFE_PAYLOAD)],
            edges: vec![NewEdge {
                properties: Default::default(),
                source: Endpoint::Existing(1),
                predicate: "bench-merge".into(),
                target: Endpoint::New(0),
            }],
        },
    )?;
    let started = Instant::now();
    vault.merge(trial.branch_id)?;
    print_result(mode, "warm-serial", "merge", vec![started.elapsed()]);
    Ok(())
}

fn print_result(mode: &str, condition: &str, label: &str, samples: Vec<Duration>) {
    let count = samples.len();
    let [p50, p95, p99] = crate::compression::percentiles(samples);
    println!("{mode},{condition},{label},{count},{p50:.3},{p95:.3},{p99:.3}");
}

pub(crate) fn idle_probe(path: &Path) -> BenchResult<()> {
    let vault = Vault::open(path, PersistMode::Buffer)?;
    std::hint::black_box(vault.snapshot()?.revision());
    if let Some(kib) = idle_rss_kib() {
        println!("fresh_process_idle_rss_kib={kib}");
    } else {
        println!("fresh_process_idle_rss_kib=unavailable");
    }
    Ok(())
}

fn idle_rss_kib() -> Option<u64> {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    std::str::from_utf8(&output.stdout)
        .ok()?
        .trim()
        .parse()
        .ok()
}
