use std::collections::BTreeSet;
use std::sync::Barrier;

use arco_core::{Error, GraphSnapshot, PersistMode, Vault};
use arco_proto::{
    AccessRing, BranchPolicy, BranchState, Endpoint, GraphBatch, NewEdge, NewNode, Pattern,
    ReadContext, RevSeq, Uid,
};

const WIDTH: usize = 1_024;
const GROUPS: usize = 5;

fn fanout(source: Uid, targets: &[Uid]) -> GraphBatch {
    GraphBatch {
        nodes: vec![],
        edges: targets
            .iter()
            .map(|&target| NewEdge {
                properties: Default::default(),
                source: Endpoint::Existing(source),
                predicate: "uses".into(),
                target: Endpoint::Existing(target),
            })
            .collect(),
    }
}

fn check_cut(
    view: GraphSnapshot<'_>,
    source: Uid,
    targets: &[Uid],
    writes: &[Option<RevSeq>],
    cutoff: RevSeq,
) {
    let mut expected = Vec::new();
    for (group, revision) in targets.chunks_exact(WIDTH).zip(writes) {
        let committed = revision.is_some_and(|r| r <= cutoff);
        if committed {
            expected.extend_from_slice(group);
        }
        for &target in [group.first().unwrap(), group.last().unwrap()] {
            assert_eq!(
                view.incoming(target, "uses").unwrap().contains(source),
                committed
            );
        }
    }
    assert_eq!(
        view.outgoing(source, "uses")
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(
        view.pattern_intersect(&Pattern::Predicate("uses".into()))
            .unwrap()
            .contains(source),
        !expected.is_empty()
    );
}

#[test]
fn forks_capture_entire_bulk_commits_and_discard_cannot_be_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
    let nodes = vault
        .graph_put_batch(GraphBatch {
            nodes: (0..=GROUPS * WIDTH)
                .map(|_| NewNode::public("part", b"x"))
                .collect(),
            edges: vec![],
        })
        .unwrap()
        .nodes;
    let (source, targets) = (nodes[0], &nodes[1..]);
    let policy = BranchPolicy {
        ring: AccessRing::Secret,
        scopes: vec![],
    };
    let staff = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![],
    };
    let parent = vault
        .fork_with_policy(0, "work", "restricted trial", Some(policy))
        .unwrap();
    let parent_id = parent.branch_id;
    let initial = vault.snapshot_for(parent_id, None, &staff).unwrap();
    let mut writes = [None; GROUPS];
    let mut cuts = Vec::new();
    let mut revisions = BTreeSet::from([parent.head_rev]);

    for round in 0..2 {
        let begin = Barrier::new(3);
        let write = |group: usize| {
            let input = fanout(source, &targets[group * WIDTH..(group + 1) * WIDTH]);
            begin.wait();
            vault.graph_put_batch_on(parent_id, input).unwrap().revision
        };
        let (left, right, fork, closed) = std::thread::scope(|scope| {
            let first = scope.spawn(|| write(round * 2));
            let second = scope.spawn(|| write(round * 2 + 1));
            begin.wait();
            let fork = vault
                .fork(parent_id, "cut", "capture the source posting")
                .unwrap();
            let closed = vault.discard(fork.branch_id, "checked").unwrap();
            (first.join().unwrap(), second.join().unwrap(), fork, closed)
        });
        writes[round * 2] = Some(left);
        writes[round * 2 + 1] = Some(right);
        for revision in [left, right, fork.head_rev, closed] {
            assert!(
                revisions.insert(revision),
                "two commits published the same revision"
            );
        }
        assert!(fork.fork_rev < fork.head_rev && fork.head_rev < closed);
        cuts.push((fork, closed));
    }

    // Race a write against closing its own branch. Whichever operation wins must
    // determine both the later caller's outcome and every subsequently reopened view.
    let begin = Barrier::new(2);
    let (attempt, closed) = std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            let input = fanout(source, &targets[4 * WIDTH..]);
            begin.wait();
            vault.graph_put_batch_on(parent_id, input)
        });
        begin.wait();
        let closed = vault.discard(parent_id, "finished").unwrap();
        (writer.join().unwrap(), closed)
    });
    assert!(revisions.insert(closed));
    match attempt {
        Ok(commit) => {
            assert!(revisions.insert(commit.revision) && commit.revision < closed);
            writes[4] = Some(commit.revision);
        }
        Err(Error::Invalid("branch is closed")) => {}
        other => panic!("unexpected write outcome: {other:?}"),
    }
    assert!(matches!(
        vault.graph_put_batch_on(parent_id, fanout(source, &targets[..WIDTH])),
        Err(Error::Invalid("branch is closed"))
    ));
    check_cut(initial, source, targets, &writes, parent.head_rev);
    drop(vault);

    let reopened = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
    let catalog = reopened.branches_for(&staff).unwrap();
    assert_eq!(
        reopened
            .branches_for(&ReadContext::default())
            .unwrap()
            .len(),
        1
    );
    let parent_state = catalog.iter().find(|r| r.branch_id == parent_id).unwrap();
    assert_eq!(parent_state.state, BranchState::Discarded);
    assert_eq!(parent_state.head_rev, closed);
    assert_eq!(parent_state.outcome_note, "finished");
    for revision in writes.iter().flatten().copied().chain([closed]) {
        check_cut(
            reopened
                .snapshot_for(parent_id, Some(revision), &staff)
                .unwrap(),
            source,
            targets,
            &writes,
            revision,
        );
    }
    for (fork, discard) in cuts {
        let last_parent_commit = writes
            .iter()
            .flatten()
            .copied()
            .filter(|&rev| rev < fork.head_rev)
            .max()
            .unwrap_or(parent.head_rev);
        assert_eq!(fork.fork_rev, last_parent_commit);
        let state = catalog
            .iter()
            .find(|r| r.branch_id == fork.branch_id)
            .unwrap();
        assert_eq!(state.state, BranchState::Discarded);
        assert_eq!(state.head_rev, discard);
        assert_eq!(state.outcome_note, "checked");
        assert!(
            reopened
                .snapshot_for(fork.branch_id, None, &ReadContext::default())
                .is_err()
        );
        for at in [Some(fork.head_rev), None] {
            check_cut(
                reopened.snapshot_for(fork.branch_id, at, &staff).unwrap(),
                source,
                targets,
                &writes,
                fork.fork_rev,
            );
        }
    }
}
