use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use arco_core::{DiscardTimings, Vault};
use arco_proto::{BranchId, BranchState, GraphBatch, NewNode, Pattern, ReadContext, RevSeq};

use super::{BenchResult, EDGE_BATCH, PREDICATES, SAFE_PAYLOAD, edge, print_result};

const READERS: usize = 8;
const TRIALS: usize = 256;
const CONDITION: &str = "warm-8r-1bulk-1lifecycle";
const LIMIT: Duration = Duration::from_millis(1);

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
) -> BenchResult<()> {
    let pattern = Pattern::All(PREDICATES.map(|p| Pattern::Predicate(p.into())).to_vec());
    let expected = vault
        .snapshot_for(branch, None, context)?
        .pattern_intersect(&pattern)?;
    let barrier = Barrier::new(READERS + 2);
    let finished = AtomicBool::new(false);
    let mut forks = Vec::with_capacity(TRIALS);
    let mut originals = Vec::with_capacity(TRIALS);
    let mut discards = Vec::with_capacity(TRIALS);
    let mut intersections = Vec::new();
    let epoch = Instant::now();
    let bulk = std::thread::scope(|scope| -> arco_core::Result<_> {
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
            barrier.wait();
            loop {
                let source = 1 + (periods.len() % nodes) as u64;
                let batch = GraphBatch {
                    nodes: vec![],
                    edges: (1..=EDGE_BATCH)
                        .map(|to| edge(source, to as u64, "lifecycle-bulk"))
                        .collect(),
                };
                let start = Instant::now();
                vault.graph_put_batch_on(branch, batch)?;
                periods.push((start, Instant::now()));
                if finished.load(Ordering::Acquire) {
                    return Ok(periods);
                }
            }
        });
        barrier.wait();
        let lifecycle = (|| -> arco_core::Result<()> {
            for i in 0..TRIALS {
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
        print_result("buffer", CONDITION, label, samples);
    }
    Ok(())
}

// Fixed phase offsets (0.25–1.5 ms) keep arrival times independent of the bulk
// writer and avoid sending every discard immediately behind its own fork.
fn pause_before_request(sequence: usize) {
    let micros = 250 + (sequence * 517) % 1251;
    std::thread::sleep(Duration::from_micros(micros as u64));
}
