use arco_core::{PersistMode, Vault};
use arco_proto::{Direction, Endpoint, GraphBatch, NewEdge, NewNode, Pattern};

#[test]
fn packed_forward_pages_match_history_across_writes_forks_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let count = 200;
    let nodes = vault
        .graph_put_batch(GraphBatch {
            nodes: (0..=count)
                .map(|uid| NewNode::public("fixture", format!("{uid}").as_bytes()))
                .collect(),
            edges: (0..count)
                .map(|index| NewEdge {
                    properties: Default::default(),
                    source: Endpoint::New(index),
                    predicate: "path".into(),
                    target: Endpoint::New(index + 1),
                })
                .collect(),
        })
        .unwrap()
        .nodes;
    let from = nodes[62];
    let middle = nodes[63];
    let end = nodes[66];
    before_flush(&vault, from, end);
    let child = vault.fork(0, "fork", "fixed point").unwrap().branch_id;
    vault.flush().unwrap();
    before_flush(&vault, from, end);
    vault.remove_edge_on(0, from, "path", middle).unwrap();
    assert!(
        vault
            .snapshot()
            .unwrap()
            .traverse(from, "path", 4, Direction::Forward)
            .unwrap()
            .is_empty()
    );
    assert!(
        vault
            .snapshot_on(child, None)
            .unwrap()
            .traverse(from, "path", 4, Direction::Forward)
            .unwrap()
            .contains(end)
    );
    vault.flush().unwrap();
    drop(vault);

    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let main = vault.snapshot().unwrap();
    assert!(
        !main
            .pattern_intersect(&Pattern::Predicate("path".into()))
            .unwrap()
            .contains(from)
    );
    assert!(
        main.traverse(from, "path", 4, Direction::Forward)
            .unwrap()
            .is_empty()
    );
    let old = vault.snapshot_on(child, None).unwrap();
    assert!(
        old.traverse(from, "path", 4, Direction::Forward)
            .unwrap()
            .contains(end)
    );
    assert!(
        old.pattern_intersect(&Pattern::Predicate("path".into()))
            .unwrap()
            .contains(from)
    );
}

fn before_flush(vault: &Vault, from: u64, end: u64) {
    let view = vault.snapshot().unwrap();
    assert!(
        view.traverse(from, "path", 4, Direction::Forward)
            .unwrap()
            .contains(end)
    );
    assert!(
        view.pattern_intersect(&Pattern::Predicate("path".into()))
            .unwrap()
            .contains(from)
    );
}

#[test]
fn dense_count_hints_survive_checkpoint_cycle_and_sparse_invalidation() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let nodes = vault
        .graph_put_batch(GraphBatch {
            nodes: (0..160)
                .map(|uid| NewNode::public("fixture", format!("{uid}").as_bytes()))
                .collect(),
            edges: vec![],
        })
        .unwrap()
        .nodes;
    let source = nodes[0];
    let draft = || GraphBatch {
        nodes: vec![],
        edges: nodes[1..]
            .iter()
            .map(|&uid| NewEdge {
                properties: Default::default(),
                source: Endpoint::Existing(source),
                predicate: "out".into(),
                target: Endpoint::Existing(uid),
            })
            .collect(),
    };
    for _ in 0..20 {
        vault.graph_put_batch(draft()).unwrap();
    }
    let historical = vault.snapshot().unwrap().revision();
    assert_eq!(
        vault
            .snapshot()
            .unwrap()
            .outgoing(source, "out")
            .unwrap()
            .len(),
        159
    );
    let removed = vault.remove_edge_on(0, source, "out", nodes[25]).unwrap();
    assert!(
        vault
            .snapshot()
            .unwrap()
            .incoming(nodes[25], "out")
            .unwrap()
            .is_empty()
    );
    for _ in 0..19 {
        vault.graph_put_batch(draft()).unwrap();
    }
    vault.flush().unwrap();
    drop(vault);
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    assert!(
        vault
            .snapshot()
            .unwrap()
            .incoming(nodes[25], "out")
            .unwrap()
            .contains(source)
    );
    assert!(
        vault
            .snapshot_on(0, Some(removed))
            .unwrap()
            .incoming(nodes[25], "out")
            .unwrap()
            .is_empty()
    );
    assert!(
        vault
            .snapshot_on(0, Some(historical))
            .unwrap()
            .incoming(nodes[25], "out")
            .unwrap()
            .contains(source)
    );
}

#[test]
fn failed_bulk_mutations_release_the_fifo_reservation() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let batch = || GraphBatch {
        nodes: (0..1024)
            .map(|id| NewNode::public("fixture", format!("{id}").as_bytes()))
            .collect(),
        edges: vec![],
    };
    assert!(vault.graph_put_batch_on(999, batch()).is_err());
    let (send, receive) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let commit = vault.graph_put_batch(batch()).unwrap();
        send.send(commit.nodes.len()).unwrap();
    });
    assert_eq!(
        receive
            .recv_timeout(std::time::Duration::from_secs(8))
            .unwrap(),
        1024
    );
    worker.join().unwrap();
}
