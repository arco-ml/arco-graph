use std::io::{self, Write};
use std::time::Instant;

use arco_core::{DiffCounts, GraphDiff, Vault};
use arco_proto::{BranchId, GraphBatch, ReadContext, Uid};

use super::{BenchResult, PREDICATES, edge};

mod branches;
pub(in crate::graph) use branches::measure_branches;

const DELTA: &str = "r01-delta";
const UNRELATED: &str = "r01-parent";
const TARGETS_PER_SOURCE: usize = 100;

// The Python driver samples the worker in a separate process. Both handshakes
// sit outside the timed interval, including for operations shorter than a poll.
fn acknowledge() -> BenchResult<()> {
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    if line.trim_end() != "go" {
        return Err("run this worker with revision_profile.py".into());
    }
    Ok(())
}

fn timed<T>(
    trial: usize,
    operation: &str,
    size: usize,
    work: impl FnOnce() -> arco_core::Result<T>,
) -> BenchResult<T> {
    println!("start {trial} {operation} {size}");
    io::stdout().flush()?;
    acknowledge()?;
    let start = Instant::now();
    let result = work()?;
    let ns = start.elapsed().as_nanos();
    println!("end {ns}");
    io::stdout().flush()?;
    acknowledge()?;
    Ok(result)
}

fn delta_run(
    vault: &Vault,
    context: &ReadContext,
    root: BranchId,
    trial: usize,
    count: usize,
) -> BenchResult<()> {
    let parent = vault.fork(root, "sample", "isolated R01 parent")?.branch_id;
    let child = vault.fork(parent, "delta", "isolated R01 delta")?.branch_id;
    let before = vault.snapshot_for(child, None, context)?;
    let parent_cut = vault.snapshot_for(parent, None, context)?;
    let width = count / TARGETS_PER_SOURCE;
    let sources = 1..=width as Uid;
    let targets = 101..=200;
    let changes = sources
        .clone()
        .flat_map(|source| {
            targets
                .clone()
                .map(move |target| edge(source, target, DELTA))
        })
        .collect();
    vault.graph_put_batch_on(
        child,
        GraphBatch {
            nodes: vec![],
            edges: changes,
        },
    )?;
    vault.graph_put_batch_on(
        parent,
        GraphBatch {
            nodes: vec![],
            edges: vec![edge(201, 202, UNRELATED)],
        },
    )?;
    let after = vault.snapshot_for(child, None, context)?;
    let actual = timed(trial, "diff", count, || before.diff(&after))?;
    let expected = GraphDiff {
        nodes: DiffCounts::default(),
        edges: DiffCounts {
            added: count,
            ..Default::default()
        },
    };
    if actual != expected {
        return Err(format!("wrong diff for {count} edges: {actual:?}").into());
    }
    timed(trial, "merge", count, || vault.merge(child))?;
    let merged = vault.snapshot_for(parent, None, context)?;
    for uid in sources.clone() {
        if merged.outgoing(uid, DELTA)?.iter().ne(targets.clone())
            || !parent_cut.outgoing(uid, DELTA)?.is_empty()
        {
            return Err("merged outgoing edges or historical view disagree with fixture".into());
        }
    }
    for uid in targets {
        if merged.incoming(uid, DELTA)?.iter().ne(sources.clone()) {
            return Err("merged incoming edges disagree with fixture".into());
        }
    }
    if !merged.outgoing(201, UNRELATED)?.contains(202)
        || !after.outgoing(201, UNRELATED)?.is_empty()
    {
        return Err("concurrent parent edit lost or became visible across the fork".into());
    }
    Ok(())
}

fn delete_run(
    vault: &Vault,
    context: &ReadContext,
    root: BranchId,
    trial: usize,
    uid: Uid,
) -> BenchResult<()> {
    let child = vault
        .fork(root, "delete", "isolated R01 deletion")?
        .branch_id;
    let before = vault.snapshot_for(child, None, context)?;
    let mut incidence = Vec::new();
    let mut degree = 0;
    for predicate in PREDICATES {
        let outgoing = before.outgoing(uid, predicate)?;
        let incoming = before.incoming(uid, predicate)?;
        degree += outgoing.len() + incoming.len() - u64::from(outgoing.contains(uid));
        incidence.push((predicate, outgoing, incoming));
    }
    timed(trial, "delete", degree as usize, || {
        vault.delete_node_on(child, uid)
    })?;
    let after = vault.snapshot_for(child, None, context)?;
    if after.node(uid)?.is_some() || before.node(uid)?.is_none() {
        return Err("deleted node visibility or its historical revision is incorrect".into());
    }
    for (predicate, outgoing, incoming) in incidence {
        if !after.outgoing(uid, predicate)?.is_empty()
            || !after.incoming(uid, predicate)?.is_empty()
        {
            return Err("deleted node has surviving incident edges".into());
        }
        for other in outgoing {
            if after.incoming(other, predicate)?.contains(uid) {
                return Err("incoming posting still contains deleted source".into());
            }
        }
        for other in incoming {
            if after.outgoing(other, predicate)?.contains(uid) {
                return Err("outgoing posting still contains deleted target".into());
            }
        }
    }
    Ok(())
}

pub(super) fn measure(
    vault: &Vault,
    context: &ReadContext,
    root: BranchId,
    anchor: Uid,
    trials: usize,
) -> BenchResult<()> {
    for trial in 1..=trials {
        for count in [100, 10_000] {
            delta_run(vault, context, root, trial, count)?;
        }
        delete_run(vault, context, root, trial, anchor)?;
        println!("verified {trial}");
    }
    Ok(())
}
