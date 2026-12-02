use arco_core::{GraphSnapshot, PersistMode, Vault, Windowed};
use arco_proto::{
    AccessRing, BranchPolicy, Direction, EdgeProperties, Endpoint, EpistemicStatus, GraphBatch,
    NewEdge, NewNode, Pattern, ReadContext, Uid,
};

const WIDTH: usize = 1024;
const RELATION: &str = "feeds";

fn edge(source: Uid, target: Uid) -> NewEdge {
    NewEdge {
        source: Endpoint::Existing(source),
        target: Endpoint::Existing(target),
        predicate: RELATION.into(),
        properties: Default::default(),
    }
}

fn batch(edges: Vec<NewEdge>) -> GraphBatch {
    GraphBatch {
        nodes: vec![],
        edges,
    }
}

fn nodes(vault: &Vault) -> Vec<Uid> {
    vault
        .graph_put_batch(GraphBatch {
            nodes: (0..WIDTH + 7)
                .map(|_| NewNode::public("part", b"component"))
                .collect(),
            edges: vec![],
        })
        .unwrap()
        .nodes
}

fn fanout(source: Uid, targets: &[Uid]) -> GraphBatch {
    batch(targets.iter().map(|&uid| edge(source, uid)).collect())
}

fn incoming(view: &GraphSnapshot<'_>, target: Uid) -> Vec<Uid> {
    view.incoming(target, RELATION)
        .unwrap()
        .into_iter()
        .collect()
}

#[test]
fn overlapping_fanouts_keep_exact_edges_and_branch_overrides_after_pruning() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let ids = nodes(&vault);
    let (a, b) = (ids[0], ids[1]);
    let first = &ids[3..WIDTH + 3];
    let second = &ids[4..WIDTH + 4];
    let base_rev = vault.graph_put_batch(fanout(a, first)).unwrap().revision;
    vault.pin_rev(0, base_rev).unwrap();
    let child = vault
        .fork(0, "paused", "preserve first fanout")
        .unwrap()
        .branch_id;
    vault.graph_put_batch(fanout(b, second)).unwrap();

    let shared = first[256];
    let before = vault.snapshot().unwrap();
    assert_eq!(before.native_snapshot().unwrap().edges.len(), 2 * WIDTH);
    assert_eq!(incoming(&before, first[0]), [a]);
    assert_eq!(incoming(&before, *second.last().unwrap()), [b]);
    for offset in [1, 252, 253, 254, 255, 256, WIDTH - 1] {
        assert_eq!(incoming(&before, first[offset]), [a, b]);
    }
    assert!(incoming(&before, ids[2]).is_empty());
    assert!(incoming(&before, ids[WIDTH + 4]).is_empty());
    assert_eq!(
        before.edge_properties(a, RELATION, shared).unwrap(),
        Some(EdgeProperties::default())
    );
    assert_eq!(
        before
            .edge_properties(a, RELATION, *second.last().unwrap())
            .unwrap(),
        None
    );

    let motif = vault.index_motif(0, &[a, shared], &[RELATION]).unwrap();
    vault.remove_edge_on(0, a, RELATION, shared).unwrap();
    let removed = vault.snapshot().unwrap();
    assert_eq!(incoming(&removed, shared), [b]);
    assert_eq!(removed.edge_properties(a, RELATION, shared).unwrap(), None);
    assert!(removed.motif_roots(motif).unwrap().is_empty());
    assert_eq!(before.diff(&removed).unwrap().edges.removed, 1);
    let approved = EdgeProperties {
        status: EpistemicStatus::Approved,
        confidence: 83,
        ..Default::default()
    };
    let mut override_edge = edge(a, shared);
    override_edge.properties = approved.clone();
    vault.graph_put_batch(batch(vec![override_edge])).unwrap();
    drop((before, removed));
    vault
        .prune_window(
            0,
            Windowed {
                keep_last_revs: 1,
                keep_duration_ms: 0,
            },
        )
        .unwrap();
    vault.flush().unwrap();
    drop(vault);

    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let current = vault.snapshot().unwrap();
    assert_eq!(incoming(&current, shared), [a, b]);
    assert_eq!(
        current.edge_properties(a, RELATION, shared).unwrap(),
        Some(approved)
    );
    assert!(current.motif_roots(motif).unwrap().is_empty());
    for historic in [
        vault.snapshot_on(0, Some(base_rev)).unwrap(),
        vault.snapshot_on(child, None).unwrap(),
    ] {
        assert_eq!(incoming(&historic, shared), [a]);
        assert_eq!(
            historic.edge_properties(a, RELATION, shared).unwrap(),
            Some(EdgeProperties::default())
        );
        assert_eq!(historic.outgoing(a, RELATION).unwrap().len(), WIDTH as u64);
    }
}

#[test]
fn child_fanout_merges_surviving_edges_and_hides_scoped_sources() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let ids = nodes(&vault);
    let a = ids[0];
    let targets = &ids[3..WIDTH + 3];
    let child = vault
        .fork(0, "proposal", "attach visible fanout")
        .unwrap()
        .branch_id;
    vault.graph_put_batch_on(child, fanout(a, targets)).unwrap();
    let deletion = vault.delete_node_on(child, targets[256]).unwrap();
    let mut invalid = fanout(a, targets);
    for edge in &mut invalid.edges {
        edge.predicate = "contains".into();
    }
    // Both endpoints of the interval exist, but one UID inside it was deleted.
    // Validating the range must reject the entire batch before allocating a revision.
    assert!(vault.graph_put_batch_on(child, invalid).is_err());
    assert_eq!(vault.snapshot_on(child, None).unwrap().revision(), deletion);
    assert_eq!(
        vault
            .snapshot_on(child, None)
            .unwrap()
            .native_snapshot()
            .unwrap()
            .edges
            .len(),
        WIDTH - 1
    );
    vault.merge(child).unwrap();
    let public = vault.snapshot().unwrap();
    assert_eq!(public.native_snapshot().unwrap().edges.len(), WIDTH - 1);
    assert!(incoming(&public, targets[256]).is_empty());
    assert_eq!(incoming(&public, targets[257]), [a]);

    let scope = vault.register_scope("maintenance").unwrap();
    let secret = vault
        .fork_with_policy(
            0,
            "inspection",
            "isolated readings",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![scope],
            }),
        )
        .unwrap()
        .branch_id;
    let mut sensor = NewNode::public("sensor", b"classified");
    sensor.access_ring = AccessRing::Secret;
    sensor.scope_id = scope;
    let uid = vault
        .graph_put_batch_on(
            secret,
            GraphBatch {
                nodes: vec![sensor],
                edges: vec![],
            },
        )
        .unwrap()
        .nodes[0];
    // All targets here exist, including the public UID immediately after the removed node.
    let mut live_targets = targets.to_vec();
    live_targets.remove(256);
    let add = vault
        .graph_put_batch_on(secret, fanout(uid, &live_targets))
        .unwrap();
    // Contiguous targets after the gap exercise a separate compact group on a new predicate.
    let mut second = fanout(uid, &ids[WIDTH / 2..WIDTH + 4]);
    for edge in &mut second.edges {
        edge.predicate = "observes".into();
    }
    vault.graph_put_batch_on(secret, second).unwrap();
    let context = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![scope],
    };
    let staff = vault.snapshot_for(secret, None, &context).unwrap();
    assert_eq!(incoming(&staff, targets[257]), [a, uid]);
    assert!(
        staff
            .incoming(ids[WIDTH], "observes")
            .unwrap()
            .contains(uid)
    );
    assert!(vault.snapshot_on(secret, Some(add.revision)).is_err());
    let after = vault.snapshot().unwrap();
    assert_eq!(incoming(&after, targets[257]), [a]);
    assert!(
        after
            .traverse(uid, "observes", 1, Direction::Forward)
            .unwrap()
            .is_empty()
    );
    assert!(
        after
            .pattern_intersect(&Pattern::Predicate("observes".into()))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn reverse_checkpoints_preserve_compact_tombstones_and_other_source_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let ids = nodes(&vault);
    let targets = &ids[3..WIDTH + 3];
    let target = targets[500];
    let (a, b) = (ids[1], ids[WIDTH + 4]);
    vault
        .graph_put_batch(batch(vec![edge(ids[0], target)]))
        .unwrap();
    vault.graph_put_batch(fanout(a, targets)).unwrap();
    let born = vault.graph_put_batch(fanout(b, targets)).unwrap().revision;
    vault.pin_rev(0, born).unwrap();
    vault.remove_edge_on(0, a, RELATION, target).unwrap();

    // Keep changing this reverse posting past its checkpoint interval after a
    // compact source was removed. Its tombstone must survive every rewrite.
    let mut expected = vec![ids[0], b];
    for &source in &ids[3..23] {
        vault
            .graph_put_batch(batch(vec![edge(source, target)]))
            .unwrap();
        expected.insert(expected.len() - 1, source);
        assert_eq!(incoming(&vault.snapshot().unwrap(), target), expected);
    }
    vault
        .prune_window(
            0,
            Windowed {
                keep_last_revs: 1,
                keep_duration_ms: 0,
            },
        )
        .unwrap();
    vault.flush().unwrap();
    drop(vault);
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let current = vault.snapshot().unwrap();
    assert_eq!(incoming(&current, target), expected);
    assert_eq!(current.edge_properties(a, RELATION, target).unwrap(), None);
    assert_eq!(incoming(&current, target + 1), [a, b]);
    assert_eq!(
        incoming(&vault.snapshot_on(0, Some(born)).unwrap(), target),
        [ids[0], a, b]
    );
}
