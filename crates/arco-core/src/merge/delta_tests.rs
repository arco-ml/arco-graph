use std::collections::{BTreeMap, BTreeSet};

use arco_proto::{AccessRing, Endpoint, GraphBatch, NewEdge, NewNode, ReadContext};

use super::{Changes, DiffCounts, GraphDiff, visible_state};
use crate::{GraphSnapshot, PersistMode, Vault, acl, history, next_revision};

fn counts<K: Ord, V: PartialEq>(left: &BTreeMap<K, V>, right: &BTreeMap<K, V>) -> DiffCounts {
    let keys: BTreeSet<_> = left.keys().chain(right.keys()).collect();
    let mut result = DiffCounts::default();
    for key in keys {
        match (left.get(key), right.get(key)) {
            (Some(_), None) => result.removed += 1,
            (None, Some(_)) => result.added += 1,
            (Some(l), Some(r)) if l != r => result.changed += 1,
            _ => {}
        }
    }
    result
}

fn full_diff(left: &GraphSnapshot<'_>, right: &GraphSnapshot<'_>) -> GraphDiff {
    let left = visible_state(left).unwrap();
    let right = visible_state(right).unwrap();
    GraphDiff {
        nodes: counts(&left.nodes, &right.nodes),
        edges: counts(&left.edges, &right.edges),
    }
}

fn edge(source: u64, target: u64, confidence: u8) -> NewEdge {
    NewEdge {
        source: Endpoint::Existing(source),
        predicate: "uses".into(),
        target: Endpoint::Existing(target),
        properties: arco_proto::EdgeProperties {
            confidence,
            ..Default::default()
        },
    }
}

#[test]
fn diff_matches_full_snapshots_on_siblings_and_retained_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let db = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let initial = db
        .graph_put_batch(GraphBatch {
            nodes: (0..5).map(|id| NewNode::public("point", [id])).collect(),
            edges: vec![],
        })
        .unwrap()
        .revision;
    let base = db
        .graph_put_batch(GraphBatch {
            nodes: vec![],
            edges: vec![edge(1, 2, 100), edge(3, 1, 100), edge(2, 2, 100)],
        })
        .unwrap()
        .revision;
    let left = db.fork(0, "left", "remove a node").unwrap().branch_id;
    let right = db
        .fork(0, "right", "change a shared edge")
        .unwrap()
        .branch_id;
    db.delete_node_on(left, 2).unwrap();
    // A public query would hide a dangling posting to the deleted endpoint.
    // Check both physical directions and metadata with an internal snapshot.
    let raw = GraphSnapshot::open(db.db.snapshot(), &db.keys, left, None).unwrap();
    let pred = raw.predicate_id("uses").unwrap().unwrap();
    for (source, target) in [(1, 2), (2, 2)] {
        assert!(raw.edge_meta(source, pred, target).unwrap().is_none());
        assert!(!raw.outgoing(source, "uses").unwrap().contains(target));
        assert!(!raw.incoming(target, "uses").unwrap().contains(source));
    }
    drop(raw);
    db.graph_put_batch_on(
        right,
        GraphBatch {
            nodes: vec![],
            edges: vec![edge(1, 2, 55)],
        },
    )
    .unwrap();
    let middle = db
        .update_node_cognition(right, 4, None, Some(5), &ReadContext::default())
        .unwrap();
    db.remove_edge_on(right, 3, "uses", 1).unwrap();
    db.graph_put_batch(GraphBatch {
        nodes: vec![],
        edges: vec![edge(5, 1, 80)],
    })
    .unwrap();
    db.merge(right).unwrap();
    db.flush().unwrap();
    drop(db);
    let db = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let views = [
        db.snapshot_on(0, Some(initial)).unwrap(),
        db.snapshot_on(0, Some(base)).unwrap(),
        db.snapshot_on(left, None).unwrap(),
        db.snapshot_on(right, Some(middle)).unwrap(),
        db.snapshot_on(right, None).unwrap(),
        db.snapshot().unwrap(),
    ];
    for a in &views {
        for b in &views {
            assert_eq!(a.diff(b).unwrap(), full_diff(a, b));
        }
    }
}

#[test]
fn visibility_change_alone_recounts_unchanged_incident_edges_once() {
    let dir = tempfile::tempdir().unwrap();
    let db = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    db.graph_put_batch(GraphBatch {
        nodes: (0..4).map(|id| NewNode::public("point", [id])).collect(),
        edges: vec![],
    })
    .unwrap();
    db.graph_put_batch(GraphBatch {
        nodes: vec![],
        edges: vec![
            edge(1, 2, 100),
            edge(3, 1, 100),
            edge(1, 1, 100),
            edge(3, 4, 100),
        ],
    })
    .unwrap();
    let before = db.snapshot().unwrap();
    // Model a retained ACL-only revision. The editor currently exposes cognition
    // updates individually; the drop in visibility must count even without a
    // single intervening native edge mutation.
    {
        let _turn = db.writer.lock().unwrap();
        let view = GraphSnapshot::open(db.db.snapshot(), &db.keys, 0, None).unwrap();
        let mut node = view.node(1).unwrap().unwrap();
        node.access_ring = AccessRing::Secret;
        let mut record = history::branch_record(&view.inner, &db.keys, 0).unwrap();
        record.head_rev = next_revision(&view.inner, &db.keys).unwrap();
        let mut batch = db.db.batch();
        Changes {
            nodes: BTreeMap::from([(1, Some(node))]),
            edges: BTreeMap::new(),
        }
        .stage(
            &mut batch,
            &view,
            0,
            record.head_rev,
            (db.predicate_index, db.posting_touches),
        )
        .unwrap();
        acl::stage_epoch(&mut batch, &db.keys, 0, record.head_rev);
        db.publish(&mut batch, &record).unwrap();
        batch.commit().unwrap();
    }
    let after = db.snapshot().unwrap();
    let diff = before.diff(&after).unwrap();
    assert_eq!(diff.nodes.removed, 1);
    assert_eq!(diff.edges.removed, 3);
    assert_eq!(diff, full_diff(&before, &after));
    assert_eq!(after.diff(&before).unwrap(), full_diff(&after, &before));
    let full = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![],
    };
    let a = db.snapshot_for(0, Some(before.revision()), &full).unwrap();
    let b = db.snapshot_for(0, None, &full).unwrap();
    let diff = a.diff(&b).unwrap();
    assert_eq!(diff.nodes.changed, 1);
    assert_eq!(diff.edges, DiffCounts::default());
    assert_eq!(diff, full_diff(&a, &b));
}

#[test]
fn repeated_point_reads_keep_compact_births_overrides_and_historical_cuts() {
    let dir = tempfile::tempdir().unwrap();
    let db = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    db.graph_put_batch(GraphBatch {
        nodes: (0..300u16)
            .map(|id| NewNode::public("point", id.to_be_bytes()))
            .collect(),
        edges: vec![],
    })
    .unwrap();
    let base = db
        .graph_put_batch(GraphBatch {
            nodes: vec![],
            edges: (1..=259).step_by(2).map(|to| edge(1, to, 100)).collect(),
        })
        .unwrap()
        .revision;
    let branch = db
        .fork(0, "edit", "override a sparse group")
        .unwrap()
        .branch_id;
    let before = db.snapshot_on(branch, None).unwrap();
    let edit = db
        .graph_put_batch_on(
            branch,
            GraphBatch {
                nodes: vec![],
                edges: (1..=36).map(|to| edge(1, to, 67)).collect(),
            },
        )
        .unwrap()
        .revision;
    let middle = db.snapshot_on(branch, Some(edit)).unwrap();
    let nested = db
        .fork(branch, "unchanged", "held at the older cut")
        .unwrap()
        .branch_id;
    for to in 9..=20 {
        db.remove_edge_on(branch, 1, "uses", to).unwrap();
    }
    let final_child = db.snapshot_on(branch, None).unwrap();
    let historical = db.snapshot_on(nested, None).unwrap();
    db.graph_put_batch(GraphBatch {
        nodes: vec![],
        edges: vec![edge(1, 299, 64)],
    })
    .unwrap();
    let parent = db.snapshot().unwrap();
    let ancestor = db.snapshot_on(0, Some(base)).unwrap();
    let views = [
        &before,
        &middle,
        &final_child,
        &historical,
        &parent,
        &ancestor,
    ];
    for a in views {
        for b in views {
            assert_eq!(a.diff(b).unwrap(), full_diff(a, b));
        }
    }
    db.merge(branch).unwrap();
    let merged = db.snapshot().unwrap();
    assert_eq!(final_child.diff(&merged).unwrap().edges.added, 1);
    assert_eq!(
        merged.diff(&ancestor).unwrap(),
        full_diff(&merged, &ancestor)
    );

    let conflict = db
        .fork(0, "conflict", "same edge changed twice")
        .unwrap()
        .branch_id;
    db.graph_put_batch_on(
        conflict,
        GraphBatch {
            nodes: vec![],
            edges: (1..=36).map(|to| edge(1, to, 40)).collect(),
        },
    )
    .unwrap();
    db.graph_put_batch(GraphBatch {
        nodes: vec![],
        edges: vec![edge(1, 35, 29)],
    })
    .unwrap();
    let revision = db.snapshot().unwrap().revision();
    assert!(matches!(
        db.merge(conflict),
        Err(crate::Error::MergeConflict(_))
    ));
    assert_eq!(db.snapshot().unwrap().revision(), revision);
}
