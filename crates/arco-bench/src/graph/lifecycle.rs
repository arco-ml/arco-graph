use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use arco_core::{DiscardTimings, Vault};
use arco_proto::{BranchId, BranchState, GraphBatch, NewNode, Pattern, ReadContext, RevSeq, Uid};

use super::{BenchResult, EDGE_BATCH, PREDICATES, SAFE_PAYLOAD, edge, print_result};

const READERS: usize = 8;
const BULK_PREDICATE: &str = "lifecycle-bulk";
const LIMIT: Duration = Duration::from_millis(1);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Targets {
    Consecutive,
    Odd,
    Spread,
}

impl Targets {
    fn condition(self) -> &'static str {
        match self {
            Self::Consecutive => "warm-8r-1bulk-1lifecycle",
            Self::Odd => "warm-8r-1bulk-1lifecycle-odd",
            Self::Spread => "warm-8r-1bulk-1lifecycle-spread",
        }
    }

    fn uid(self, source: Uid, index: usize, nodes: usize) -> Uid {
        match self {
            Self::Consecutive => index as Uid + 1,
            Self::Odd => (2 * index + 1) as Uid,
            Self::Spread => {
                // Pick one public UID from each of 10,000 disjoint bands. The
                // SplitMix64 finalizer makes the offset depend on both source
                // and band. No sorting, duplicate removal or random retry.
                let width = nodes / EDGE_BATCH;
                let remainder = nodes % EDGE_BATCH;
                let start = index * width + index.min(remainder);
                let len = width + usize::from(index < remainder);
                let mut x = source.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ index as u64;
                x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                start as Uid + 1 + (x ^ (x >> 31)) % len as u64
            }
        }
    }
}

struct DiscardSample {
    branch: BranchId,
    revision: RevSeq,
    start: Instant,
    end: Instant,
    phases: DiscardTimings,
}

pub(super) fn measure(
    vault: &Vault,
    context: &ReadContext,
    branch: BranchId,
    nodes: usize,
    targets: Targets,
    trials: usize,
) -> BenchResult<()> {
    let pattern = Pattern::All(PREDICATES.map(|p| Pattern::Predicate(p.into())).to_vec());
    let expected = vault
        .snapshot_for(branch, None, context)?
        .pattern_intersect(&pattern)?;
    let barrier = Barrier::new(READERS + 2);
    let finished = AtomicBool::new(false);
    let mut forks = Vec::with_capacity(trials);
    let mut originals = Vec::with_capacity(trials);
    let mut discards = Vec::with_capacity(trials);
    let mut intersections = Vec::new();
    let epoch = Instant::now();
    let (bulk, phases) = std::thread::scope(|scope| -> arco_core::Result<_> {
        let readers: Vec<_> = (0..READERS)
            .map(|_| {
                scope.spawn(|| -> arco_core::Result<_> {
                    let mut timings = Vec::new();
                    barrier.wait();
                    // Eight reads per reader supply at least 64 observations in every run.
                    while timings.len() < 8 || !finished.load(Ordering::Acquire) {
                        let begin = Instant::now();
                        let view = vault.snapshot_for(branch, None, context)?;
                        let actual = view.pattern_intersect(&pattern)?;
                        timings.push(begin.elapsed());
                        if actual != expected {
                            return Err(arco_core::Error::Invalid(
                                "unrelated writes changed the intersection",
                            ));
                        }
                    }
                    Ok(timings)
                })
            })
            .collect();
        let bulk_writer = scope.spawn(|| -> arco_core::Result<_> {
            let mut periods = Vec::new();
            let mut phases = Vec::new();
            barrier.wait();
            loop {
                let source = 1 + (periods.len() % nodes) as u64;
                let batch = GraphBatch {
                    nodes: vec![],
                    edges: (0..EDGE_BATCH)
                        .map(|i| edge(source, targets.uid(source, i, nodes), BULK_PREDICATE))
                        .collect(),
                };
                let start = Instant::now();
                let phase = if targets == Targets::Consecutive {
                    vault.graph_put_batch_on(branch, batch)?;
                    None
                } else {
                    Some(vault.graph_put_batch_profiled_on(branch, batch)?.1)
                };
                periods.push((start, Instant::now()));
                if let Some(phase) = phase {
                    phases.push(phase);
                }
                if finished.load(Ordering::Acquire) {
                    return Ok((periods, phases));
                }
            }
        });
        barrier.wait();
        let lifecycle = (|| -> arco_core::Result<()> {
            for i in 0..trials {
                let start = Instant::now();
                vault.graph_put_batch_on(
                    branch,
                    GraphBatch {
                        nodes: vec![NewNode::public("artifact", SAFE_PAYLOAD)],
                        edges: vec![],
                    },
                )?;
                originals.push(start.elapsed());
                pause_before_request(2 * i);
                let start = Instant::now();
                let trial = vault.fork(branch, "lifecycle", "synthetic concurrent trial")?;
                forks.push(start.elapsed());
                pause_before_request(2 * i + 1);
                let start = Instant::now();
                let (revision, phases) =
                    vault.discard_profiled(trial.branch_id, "measurement complete")?;
                let end = Instant::now();
                if revision <= trial.head_rev || phases.writer_wait + phases.commit > end - start {
                    return Err(arco_core::Error::Invalid(
                        "inconsistent discard revision or timings",
                    ));
                }
                discards.push(DiscardSample {
                    branch: trial.branch_id,
                    revision,
                    start,
                    end,
                    phases,
                });
            }
            Ok(())
        })();
        finished.store(true, Ordering::Release);
        lifecycle?;
        for reader in readers {
            intersections.extend(reader.join().expect("reader panicked")?);
        }
        bulk_writer.join().expect("bulk writer panicked")
    })?;
    let branches = vault.branches_for(context)?;
    for sample in &discards {
        if !branches.iter().any(|b| {
            b.branch_id == sample.branch
                && b.head_rev == sample.revision
                && b.state == BranchState::Discarded
                && b.outcome_note == "measurement complete"
        }) {
            return Err("discarded trial not found at its committed revision".into());
        }
    }

    let mut overlapped = 0;
    let mut over_limit = 0;
    for (index, sample) in discards.iter().enumerate() {
        let overlap = bulk
            .iter()
            .any(|(start, end)| *start < sample.end && sample.start < *end);
        let duration = sample.end - sample.start;
        overlapped += usize::from(overlap);
        over_limit += usize::from(duration >= LIMIT);
        eprintln!(
            "discard_sample ordinal={} revision={} start_ns={} total_ns={} lock_wait_ns={} commit_ns={} bulk_call_overlap={overlap}",
            index + 1,
            sample.revision,
            (sample.start - epoch).as_nanos(),
            duration.as_nanos(),
            sample.phases.writer_wait.as_nanos(),
            sample.phases.commit.as_nanos()
        );
    }
    eprintln!(
        "discard_summary samples={} at_or_above_1ms={over_limit} overlapping_bulk_call={overlapped}",
        discards.len()
    );
    if overlapped == 0 {
        return Err("no measured discard overlapped a bulk call".into());
    }
    let batch_count = bulk.len();
    let condition = targets.condition();
    for (label, samples) in [
        ("intersection3", intersections),
        (
            "batch10000",
            bulk.iter().map(|(start, end)| *end - *start).collect(),
        ),
        ("write-original", originals),
        ("fork", forks),
        (
            "discard",
            discards.iter().map(|s| s.end - s.start).collect(),
        ),
        (
            "discard-writer-wait",
            discards.iter().map(|s| s.phases.writer_wait).collect(),
        ),
        (
            "discard-commit",
            discards.iter().map(|s| s.phases.commit).collect(),
        ),
    ] {
        print_result("buffer", condition, label, samples);
    }
    if targets != Targets::Consecutive {
        let phase_labels: [super::BatchPhase; 4] = [
            ("writer-wait", |p| p.writer_wait),
            ("writer-prepare", |p| p.prepare),
            ("writer-postings", |p| p.postings),
            ("writer-commit", |p| p.commit),
        ];
        for (name, value) in phase_labels {
            print_result(
                "buffer",
                condition,
                name,
                phases.iter().map(value).collect(),
            );
        }
        let view = vault.snapshot_for(branch, None, context)?;
        verify_sparse(&view, nodes, batch_count.min(nodes), targets)?;
    }
    Ok(())
}

// These checks run after both writers and all eight readers have finished.
// All target UIDs are drawn from the initial public nodes created on main.
fn verify_sparse(
    view: &arco_core::GraphSnapshot<'_>,
    nodes: usize,
    sources: usize,
    targets: Targets,
) -> BenchResult<()> {
    // Pair known neighbors for source 1 with adjacent UIDs. The expected
    // reverse result includes every published source, including empty sets.
    let mut probes = vec![1, nodes as Uid];
    for i in 0..64 {
        let uid = targets.uid(1, i * EDGE_BATCH / 64, nodes);
        probes.push(uid);
        if uid < nodes as Uid {
            probes.push(uid + 1);
        }
    }
    probes.sort_unstable();
    probes.dedup();
    let mut expected_reverse = vec![Vec::new(); probes.len()];
    let mut min_pages = usize::MAX;
    let mut max_pages = 0;
    for source in 1..=sources as Uid {
        let expected: Vec<_> = (0..EDGE_BATCH)
            .map(|i| targets.uid(source, i, nodes))
            .collect();
        let actual = view.outgoing(source, BULK_PREDICATE)?;
        if !actual.iter().eq(expected.iter().copied()) {
            return Err(format!("invalid sparse forward posting for source {source}").into());
        }
        let pages = expected.chunk_by(|a, b| a / 1024 == b / 1024).count();
        min_pages = min_pages.min(pages);
        max_pages = max_pages.max(pages);
        for (&probe, incoming) in probes.iter().zip(&mut expected_reverse) {
            if expected.binary_search(&probe).is_ok() {
                incoming.push(source);
            }
        }
    }
    let mut reverse_times = Vec::with_capacity(probes.len());
    for (probe, expected) in probes.into_iter().zip(expected_reverse) {
        let start = Instant::now();
        let actual = view.incoming(probe, BULK_PREDICATE)?;
        reverse_times.push(start.elapsed());
        if !actual.iter().eq(expected) {
            return Err(format!("invalid sparse reverse posting for target {probe}").into());
        }
    }
    eprintln!(
        "sparse_check sources={sources} targets_per_source={EDGE_BATCH} min_target_pages={min_pages} max_target_pages={max_pages} reverse_queries={}",
        reverse_times.len()
    );
    print_result("buffer", "after-lifecycle", "incoming", reverse_times);
    Ok(())
}

// Fixed phase offsets (0.25–1.5 ms) keep arrival times independent of the bulk
// writer and avoid sending every discard immediately behind its own fork.
fn pause_before_request(sequence: usize) {
    let micros = 250 + (sequence * 517) % 1251;
    std::thread::sleep(Duration::from_micros(micros as u64));
}
