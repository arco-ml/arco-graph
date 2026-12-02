use std::collections::BTreeSet;

use arco_core::{GraphSnapshot, PersistMode, Vault, Windowed};
use arco_proto::{
    AccessRing, BranchPolicy, EdgeProperties, Endpoint, EpistemicStatus, GraphBatch, NewEdge,
    NewNode, Pattern, ReadContext, Uid,
};

const PRED: &str = "samples";

fn nodes(vault: &Vault, n: usize) -> Vec<Uid> {
    vault
        .graph_put_batch(GraphBatch {
            nodes: (0..n)
                .map(|_| NewNode::public("probe", b"fixture"))
                .collect(),
            edges: vec![],
        })
        .unwrap()
        .nodes
}

fn fanout(source: Uid, targets: impl IntoIterator<Item = Uid>) -> GraphBatch {
    GraphBatch {
        nodes: vec![],
        edges: targets
            .into_iter()
            .map(|target| NewEdge {
                source: Endpoint::Existing(source),
                target: Endpoint::Existing(target),
                predicate: PRED.into(),
                properties: Default::default(),
            })
            .collect(),
    }
}

fn expected_edges(groups: &[(Uid, &BTreeSet<Uid>)]) -> BTreeSet<(Uid, Uid)> {
    groups
        .iter()
        .flat_map(|(source, targets)| targets.iter().map(|&target| (*source, target)))
        .collect()
}

fn check_export(view: GraphSnapshot<'_>, expected: &BTreeSet<(Uid, Uid)>) {
    let exported = view.native_snapshot().unwrap();
    assert!(exported.edges.iter().all(|edge| edge.predicate == PRED));
    assert_eq!(exported.edges.len(), expected.len());
    assert_eq!(
        exported
            .edges
            .iter()
            .map(|edge| (edge.source, edge.target))
            .collect::<BTreeSet<_>>(),
        *expected
    );
}

fn check_graph(view: GraphSnapshot<'_>, expected: &BTreeSet<(Uid, Uid)>, probes: &[Uid]) {
    let sources: BTreeSet<_> = expected.iter().map(|&(s, _)| s).collect();
    assert!(
        view.pattern_intersect(&Pattern::Predicate(PRED.into()))
            .unwrap()
            .iter()
            .eq(sources.iter().copied())
    );
    for source in sources {
        let targets = expected
            .range((source, 0)..=(source, Uid::MAX))
            .map(|&(_, target)| target);
        assert!(
            view.outgoing(source, PRED).unwrap().iter().eq(targets),
            "outgoing({source})"
        );
    }
    for &target in probes {
        let sources = expected
            .iter()
            .filter(|&&(_, t)| t == target)
            .map(|&(source, _)| source);
        assert!(
            view.incoming(target, PRED).unwrap().iter().eq(sources),
            "incoming({target})"
        );
    }
}

#[test]
fn sparse_shapes_preserve_exact_membership_across_layers_and_reverse_checkpoints() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let ids = nodes(&vault, 2300);
    let (a, b, c, dense) = (ids[0], ids[255], ids[256], ids[511]);
    let first: BTreeSet<_> = (600..=2200).filter(|x| x % 8 == 0 || x % 23 == 1).collect();
    let second: BTreeSet<_> = (600..=2200).filter(|x| x % 7 == 0 || x % 17 == 2).collect();
    let interval: BTreeSet<_> = (850..=1000).collect();
    let common = *first.intersection(&second).next().unwrap();
    let marked = *first.difference(&second).next().unwrap();
    let mut probes = vec![
        common, marked, 599, 600, 639, 640, 849, 850, 1023, 1024, 1025, 2047, 2048, 2201,
    ];
    probes.extend((600..=2200).step_by(37));
    vault
        .graph_put_batch(fanout(dense, interval.iter().copied()))
        .unwrap();
    let born = vault
        .graph_put_batch(fanout(a, first.iter().copied()))
        .unwrap()
        .revision;
    vault.pin_rev(0, born).unwrap();
    let child = vault
        .fork(0, "branch", "keep original shape")
        .unwrap()
        .branch_id;

    // Same exact set as source a, delivered in a different order and with a duplicate.
    let mut reordered: Vec<_> = first.iter().rev().copied().collect();
    reordered.rotate_left(35);
    reordered.push(marked);
    vault.graph_put_batch(fanout(b, reordered)).unwrap();
    vault
        .graph_put_batch_on(child, fanout(c, second.iter().copied()))
        .unwrap();
    vault.remove_edge_on(child, a, PRED, common).unwrap();
    let mut child_edges = expected_edges(&[(dense, &interval), (a, &first), (c, &second)]);
    child_edges.remove(&(a, common));
    check_export(vault.snapshot_on(child, None).unwrap(), &child_edges);
    let props = EdgeProperties {
        status: EpistemicStatus::Approved,
        confidence: 83,
        ..Default::default()
    };
    let mut edit = fanout(a, [marked]);
    edit.edges[0].properties = props.clone();
    vault.graph_put_batch_on(child, edit).unwrap();
    check_graph(
        vault.snapshot_on(child, None).unwrap(),
        &child_edges,
        &probes,
    );
    let diff = vault
        .snapshot_on(0, Some(born))
        .unwrap()
        .diff(&vault.snapshot_on(child, None).unwrap())
        .unwrap();
    assert_eq!(
        (diff.edges.added, diff.edges.changed, diff.edges.removed),
        (second.len(), 1, 1)
    );
    vault.merge(child).unwrap();
    let historical = expected_edges(&[(dense, &interval), (a, &first)]);
    let mut merged_edges = child_edges;
    merged_edges.extend(first.iter().map(|&target| (b, target)));

    // Force reverse checkpoints to reconcile a point tombstone with sparse births.
    for &source in &ids[4..26] {
        vault.graph_put_batch(fanout(source, [common])).unwrap();
        merged_edges.insert((source, common));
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
    check_graph(
        vault.snapshot_on(0, Some(born)).unwrap(),
        &historical,
        &probes,
    );
    check_graph(vault.snapshot().unwrap(), &merged_edges, &probes);
    assert_eq!(
        vault
            .snapshot()
            .unwrap()
            .edge_properties(a, PRED, common)
            .unwrap(),
        None
    );
    assert_eq!(
        vault
            .snapshot()
            .unwrap()
            .edge_properties(a, PRED, marked)
            .unwrap(),
        Some(props)
    );
    assert_eq!(
        vault
            .snapshot()
            .unwrap()
            .edge_properties(b, PRED, marked)
            .unwrap(),
        Some(EdgeProperties::default())
    );
}

#[test]
fn gaps_may_hide_nodes_but_every_selected_endpoint_must_be_visible_and_live() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
    let low = nodes(&vault, 256);
    let scope = vault.register_scope("quality").unwrap();
    let policy = BranchPolicy {
        ring: AccessRing::Secret,
        scopes: vec![scope],
    };
    let hidden_branch = vault
        .fork_with_policy(0, "early", "allocate hidden UID", Some(policy.clone()))
        .unwrap()
        .branch_id;
    let sensor = || {
        let mut node = NewNode::public("sensor", b"private");
        node.access_ring = AccessRing::Secret;
        node.scope_id = scope;
        node
    };
    let hidden = vault
        .graph_put_batch_on(
            hidden_branch,
            GraphBatch {
                nodes: vec![sensor()],
                edges: vec![],
            },
        )
        .unwrap()
        .nodes[0];
    let high = nodes(&vault, 256);
    let source = low[0];
    let targets: BTreeSet<_> = low
        .iter()
        .chain(&high)
        .copied()
        .filter(|uid| uid % 2 == 0)
        .collect();
    assert!(*targets.first().unwrap() < hidden && hidden < *targets.last().unwrap());
    assert!(!targets.contains(&hidden));
    let initial = vault.snapshot().unwrap().revision();
    let mut invalid = targets.clone();
    invalid.insert(hidden);
    assert!(vault.graph_put_batch(fanout(source, invalid)).is_err());
    assert_eq!(vault.snapshot().unwrap().revision(), initial);
    let live_rev = vault
        .graph_put_batch(fanout(source, targets.iter().copied()))
        .unwrap()
        .revision;
    assert_eq!(live_rev, initial + 1);
    let before = vault.snapshot().unwrap();
    let edge = high[0]; // First high UID is even. The preceding UID is hidden on main.
    assert!(targets.contains(&edge));
    assert!(before.incoming(edge, PRED).unwrap().contains(source));
    assert!(before.incoming(hidden, PRED).unwrap().is_empty());

    let branch = vault
        .fork_with_policy(0, "analysis", "private sensor", Some(policy))
        .unwrap()
        .branch_id;
    let staff = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![scope],
    };
    let private = vault
        .graph_put_batch_on(
            branch,
            GraphBatch {
                nodes: vec![sensor()],
                edges: vec![],
            },
        )
        .unwrap()
        .nodes[0];
    vault
        .graph_put_batch_on(branch, fanout(private, targets.iter().copied()))
        .unwrap();
    assert!(vault.snapshot_on(branch, None).is_err());
    assert!(
        vault
            .snapshot_for(branch, None, &staff)
            .unwrap()
            .incoming(edge, PRED)
            .unwrap()
            .iter()
            .eq([source, private])
    );
    assert!(
        vault
            .snapshot()
            .unwrap()
            .incoming(edge, PRED)
            .unwrap()
            .iter()
            .eq([source])
    );
    assert!(
        vault
            .snapshot()
            .unwrap()
            .edge_properties(private, PRED, edge)
            .unwrap()
            .is_none()
    );

    let deletion = vault.delete_node_on(0, edge).unwrap();
    assert!(
        vault
            .graph_put_batch(fanout(low[2], targets.iter().copied()))
            .is_err()
    );
    assert_eq!(vault.snapshot().unwrap().revision(), deletion);
    let mut remaining = targets.clone();
    remaining.remove(&edge);
    vault
        .graph_put_batch(fanout(low[2], remaining.iter().copied()))
        .unwrap();
    check_graph(
        vault.snapshot().unwrap(),
        &expected_edges(&[(source, &remaining), (low[2], &remaining)]),
        &[hidden, edge, edge + 1, edge + 2],
    );
    assert!(
        vault
            .snapshot_on(0, Some(live_rev))
            .unwrap()
            .incoming(edge, PRED)
            .unwrap()
            .contains(source)
    );
}
