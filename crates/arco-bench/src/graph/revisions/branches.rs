use arco_core::{DiffCounts, GraphDiff, Vault};
use arco_proto::{BranchId, GraphBatch, NewNode, ReadContext, Uid};

use super::{
    BenchResult, DELTA, PREDICATES, TARGETS_PER_SOURCE, UNRELATED, delete_run, edge, timed,
};

fn controlled_nodes(vault: &Vault, root: BranchId, context: &ReadContext) -> BenchResult<[Uid; 2]> {
    let commit = vault.graph_put_batch_on(
        root,
        GraphBatch {
            nodes: vec![
                NewNode::public("anchor", b"degree five"),
                NewNode::public("anchor", b"degree one thousand"),
            ],
            edges: vec![],
        },
    )?;
    let ids: [Uid; 2] = commit
        .nodes
        .try_into()
        .map_err(|_| "missing degree anchors")?;
    for (uid, degree) in ids.into_iter().zip([5usize, 1_000]) {
        let edges = (0..degree)
            .map(|i| {
                let neighbor = if i == 0 { uid } else { i as Uid };
                let (src, dst) = if i % 2 == 0 {
                    (uid, neighbor)
                } else {
                    (neighbor, uid)
                };
                edge(src, dst, PREDICATES[i % PREDICATES.len()])
            })
            .collect();
        vault.graph_put_batch_on(
            root,
            GraphBatch {
                nodes: vec![],
                edges,
            },
        )?;
        let view = vault.snapshot_for(root, None, context)?;
        let mut observed = 0;
        for predicate in PREDICATES {
            let outs = view.outgoing(uid, predicate)?;
            let ins = view.incoming(uid, predicate)?;
            observed += outs.len() + ins.len() - u64::from(outs.contains(uid));
        }
        if observed != degree as u64 {
            return Err("wrong incidence for controlled deletion fixture".into());
        }
    }
    Ok(ids)
}

fn cross_diff(
    vault: &Vault,
    context: &ReadContext,
    root: BranchId,
    trial: usize,
    count: usize,
) -> BenchResult<()> {
    let parent = vault.fork(root, "parent", "cross-branch diff")?.branch_id;
    let child = vault.fork(parent, "child", "cross-branch diff")?.branch_id;
    let sources = 1..=(count / TARGETS_PER_SOURCE) as Uid;
    let edges = sources
        .flat_map(|src| (101..=200).map(move |dst| edge(src, dst, DELTA)))
        .collect();
    vault.graph_put_batch_on(
        child,
        GraphBatch {
            nodes: vec![],
            edges,
        },
    )?;
    vault.graph_put_batch_on(
        parent,
        GraphBatch {
            nodes: vec![],
            edges: vec![edge(201, 202, UNRELATED)],
        },
    )?;
    let left = vault.snapshot_for(parent, None, context)?;
    let right = vault.snapshot_for(child, None, context)?;
    let delta = timed(trial, "diff-parent-child", count, || left.diff(&right))?;
    let expected = GraphDiff {
        nodes: DiffCounts::default(),
        edges: DiffCounts {
            added: count,
            removed: 1,
            changed: 0,
        },
    };
    if delta != expected {
        return Err(format!("wrong diff across parent and child: {delta:?}").into());
    }
    Ok(())
}

pub(in crate::graph) fn measure_branches(
    vault: &Vault,
    context: &ReadContext,
    root: BranchId,
    trials: usize,
) -> BenchResult<()> {
    let fixture = vault
        .fork(root, "fixed-degree", "exact incidence for R01")?
        .branch_id;
    let ids = controlled_nodes(vault, fixture, context)?;
    for trial in 1..=trials {
        for count in [100, 10_000] {
            cross_diff(vault, context, root, trial, count)?;
        }
        for uid in ids {
            delete_run(vault, context, fixture, trial, uid)?;
        }
        println!("verified {trial}");
    }
    Ok(())
}
