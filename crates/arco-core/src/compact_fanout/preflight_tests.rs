use arco_proto::{Endpoint, GraphBatch, NewEdge, NewNode, Uid};

use super::PreparedFanout;
use crate::{Error, GraphSnapshot, PersistMode, Vault};

const PRED: &str = "feeds";

fn append_nodes(vault: &Vault, count: usize) -> Vec<Uid> {
    vault
        .graph_put_batch(GraphBatch {
            nodes: (0..count)
                .map(|_| NewNode::public("endpoint", b"fixture"))
                .collect(),
            edges: vec![],
        })
        .unwrap()
        .nodes
}

fn prepare(vault: &Vault, targets: impl IntoIterator<Item = Uid>) -> PreparedFanout {
    let batch = GraphBatch {
        nodes: vec![],
        edges: targets
            .into_iter()
            .map(|target| NewEdge {
                predicate: PRED.into(),
                source: Endpoint::Existing(1),
                target: Endpoint::Existing(target),
                properties: Default::default(),
            })
            .collect(),
    };
    let mut fanout = PreparedFanout::from_batch(&batch).unwrap();
    fanout.precheck_endpoints(vault, 0);
    fanout
}

#[test]
fn deletion_between_preflight_and_writer_turn_invalidates_checked_endpoints() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
    append_nodes(&vault, 257);
    let fanout = prepare(&vault, (2..=256).step_by(2));
    let checked = fanout.checked_lineage.as_ref().expect("preflight succeeds");
    let deleted_at = vault.delete_node_on(0, 100).unwrap();

    // Force the exact order of the race, using the same snapshot opened after
    // acquiring the turn as the normal write path.
    let turn = vault.writer.lock().unwrap();
    let current = GraphSnapshot::open(vault.db.snapshot(), &vault.keys, 0, None).unwrap();
    assert_ne!(checked, &current.lineage);
    assert!(matches!(
        vault.try_compact_fanout(&current, &fanout, None),
        Err(Error::Invalid("unknown persisted node"))
    ));
    drop(turn);
    let current = vault.snapshot().unwrap();
    assert_eq!(current.revision(), deleted_at);
    assert_eq!(current.canonical_predicate_id(PRED).unwrap(), None);
    assert!(current.outgoing(1, PRED).unwrap().is_empty());
    assert!(current.incoming(2, PRED).unwrap().is_empty());
}

#[test]
fn missing_target_before_writer_turn_may_be_committed_in_time() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
    append_nodes(&vault, 257);
    let targets = (2..=258).step_by(2);
    let fanout = prepare(&vault, targets.clone());
    assert!(fanout.checked_lineage.is_none());
    assert_eq!(append_nodes(&vault, 1), [258]);

    let turn = vault.writer.lock().unwrap();
    let current = GraphSnapshot::open(vault.db.snapshot(), &vault.keys, 0, None).unwrap();
    let saved = vault
        .try_compact_fanout(&current, &fanout, None)
        .unwrap()
        .unwrap();
    assert_eq!(saved.revision, current.revision() + 1);
    drop(turn);
    let current = vault.snapshot().unwrap();
    assert!(current.outgoing(1, PRED).unwrap().iter().eq(targets));
    assert!(current.incoming(258, PRED).unwrap().iter().eq([1]));
    assert!(current.incoming(257, PRED).unwrap().is_empty());
}
