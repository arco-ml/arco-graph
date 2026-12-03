use std::collections::BTreeSet;

use arco_core::{GraphSnapshot, PersistMode, Vault};
use arco_proto::{BranchId, Endpoint, GraphBatch, NewEdge, NewNode, RevSeq, Uid};
use proptest::prelude::*;

type Edge = (Uid, u8, Uid);

#[derive(Clone, Debug)]
struct Model {
    nodes: BTreeSet<Uid>,
    edges: BTreeSet<Edge>,
}

const PREDICATES: [&str; 2] = ["reads", "writes"];

fn batch(edges: &BTreeSet<Edge>) -> GraphBatch {
    GraphBatch {
        nodes: vec![],
        edges: edges
            .iter()
            .map(|&(from, pred, to)| NewEdge {
                source: Endpoint::Existing(from),
                target: Endpoint::Existing(to),
                predicate: PREDICATES[usize::from(pred)].into(),
                properties: Default::default(),
            })
            .collect(),
    }
}

fn assert_export(view: &GraphSnapshot<'_>, model: &Model) {
    let native = view.native_snapshot().unwrap();
    assert!(native.nodes.keys().eq(model.nodes.iter()));
    let mut keys = BTreeSet::new();
    for edge in native.edges {
        let pred = PREDICATES
            .iter()
            .position(|&p| p == edge.predicate)
            .unwrap() as u8;
        assert!(keys.insert((edge.source, pred, edge.target)));
    }
    assert_eq!(keys, model.edges);
}

fn check_versions(vault: &Vault, cuts: &[((BranchId, RevSeq), Model)]) {
    for ((a, ra), left) in cuts {
        let a = vault.snapshot_on(*a, Some(*ra)).unwrap();
        assert_export(&a, left);
        for ((b, rb), right) in cuts {
            let b = vault.snapshot_on(*b, Some(*rb)).unwrap();
            let diff = a.diff(&b).unwrap();
            assert_eq!(
                diff.nodes.added,
                right.nodes.difference(&left.nodes).count()
            );
            assert_eq!(
                diff.nodes.removed,
                left.nodes.difference(&right.nodes).count()
            );
            assert_eq!(
                diff.edges.added,
                right.edges.difference(&left.edges).count()
            );
            assert_eq!(
                diff.edges.removed,
                left.edges.difference(&right.edges).count()
            );
            assert_eq!((diff.nodes.changed, diff.edges.changed), (0, 0));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 12, ..ProptestConfig::default() })]
    #[test]
    fn revisions_on_diverging_layers_match_an_independent_graph(
        initial in proptest::collection::btree_set((1u64..=9, 0u8..=1, 1u64..=9), 1..36),
        removed in 1u64..=9,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
        let empty = vault.graph_put_batch(GraphBatch {
            nodes: (1..=12).map(|id| NewNode::public("fixture", [id])).collect(), edges: vec![]
        }).unwrap();
        let base = Model { nodes: empty.nodes.into_iter().collect(), edges: initial };
        let initial_rev = vault.graph_put_batch(batch(&base.edges)).unwrap().revision;
        let left = vault.fork(0, "left", "deletion").unwrap().branch_id;
        let sibling = vault.fork(0, "sibling", "unmerged").unwrap().branch_id;
        let mut cuts = vec![((0, initial_rev), base.clone())];

        let mut left_state = base.clone();
        let self_loops = BTreeSet::from([(removed, 0, removed), (removed, 1, removed)]);
        // Insert only absent triples: an explicit rewrite also updates its timestamp.
        let missing: BTreeSet<_> = self_loops.difference(&base.edges).copied().collect();
        if !missing.is_empty() {
            let revision = vault.graph_put_batch_on(left, batch(&missing)).unwrap().revision;
            left_state.edges.extend(missing);
            cuts.push(((left, revision), left_state.clone()));
        }
        let nested = vault.fork(left, "nested", "deleted in parent later").unwrap();
        cuts.push(((nested.branch_id, nested.head_rev), left_state.clone()));
        let deleted_rev = vault.delete_node_on(left, removed).unwrap();
        left_state.nodes.remove(&removed);
        left_state.edges.retain(|&(s, _, t)| s != removed && t != removed);
        cuts.push(((left, deleted_rev), left_state.clone()));

        let mut sibling_state = base.clone();
        let side = BTreeSet::from([(11, 0, removed)]);
        sibling_state.edges.extend(&side);
        let side_rev = vault.graph_put_batch_on(sibling, batch(&side)).unwrap().revision;
        cuts.push(((sibling, side_rev), sibling_state));
        let mut parent = base;
        let disjoint = BTreeSet::from([(10, 0, 11), (12, 1, 10)]);
        let advanced = vault.graph_put_batch(batch(&disjoint)).unwrap().revision;
        parent.edges.extend(&disjoint);
        cuts.push(((0, advanced), parent));
        let merged = vault.merge(left).unwrap();
        left_state.edges.extend(disjoint);
        cuts.push(((0, merged), left_state));
        prop_assert!(matches!(vault.merge(sibling), Err(arco_core::Error::MergeConflict(_))));
        prop_assert_eq!(vault.snapshot().unwrap().revision(), merged);
        vault.flush().unwrap();
        drop(vault);
        let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
        check_versions(&vault, &cuts);
    }
}
