use arco_core::{Error, PersistMode, Vault, Windowed};
use arco_proto::{Endpoint, GraphBatch, LineRange, NewEdge, NewNode, SourcedBatch, SourcedEdge};

#[test]
fn physical_pruning_keeps_user_pins_fork_bases_and_document_citations() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let seed = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![
                NewNode::public("note", b"Document"),
                NewNode::public("node", b"A"),
                NewNode::public("node", b"B"),
            ],
            edges: vec![],
        })
        .unwrap();
    let [doc, source, target] = seed.nodes[..] else {
        panic!("nodes");
    };
    let (cited, _) = vault
        .graph_put_sourced_batch_on(
            0,
            SourcedBatch {
                document: doc,
                nodes: vec![],
                edges: vec![SourcedEdge {
                    edge: NewEdge {
                        properties: Default::default(),
                        source: Endpoint::Existing(source),
                        predicate: "relationship".into(),
                        target: Endpoint::Existing(target),
                    },
                    lines: LineRange { first: 1, last: 1 },
                }],
            },
        )
        .unwrap();
    let receipt = vault
        .snapshot()
        .unwrap()
        .edge_citation(source, "relationship", target)
        .unwrap()
        .unwrap();
    let pinned = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![],
            edges: vec![NewEdge {
                properties: Default::default(),
                source: Endpoint::Existing(source),
                predicate: "toggle".into(),
                target: Endpoint::Existing(target),
            }],
        })
        .unwrap()
        .revision;
    vault.pin_rev(0, pinned).unwrap();
    let child = vault
        .fork(0, "pinned fork", "preserve base")
        .unwrap()
        .branch_id;
    let first_removed = vault.remove_edge_on(0, source, "toggle", target).unwrap();
    for _ in 0..24 {
        vault
            .graph_put_batch(GraphBatch {
                nodes: vec![],
                edges: vec![NewEdge {
                    properties: Default::default(),
                    source: Endpoint::Existing(source),
                    predicate: "toggle".into(),
                    target: Endpoint::Existing(target),
                }],
            })
            .unwrap();
        vault.remove_edge_on(0, source, "toggle", target).unwrap();
    }
    let conservative = vault
        .prune_window(
            0,
            Windowed {
                keep_last_revs: 1,
                keep_duration_ms: 60_000,
            },
        )
        .unwrap();
    assert_eq!(conservative.removed_versions, 0);
    assert!(vault.snapshot_on(0, Some(first_removed)).is_ok());
    let result = vault
        .prune_window(
            0,
            Windowed {
                keep_last_revs: 2,
                keep_duration_ms: 0,
            },
        )
        .unwrap();
    assert!(result.min_available > first_removed);
    assert!(result.removed_versions > 0);
    assert!(matches!(
        vault.snapshot_on(0, Some(first_removed)),
        Err(Error::RevisionCompacted { .. })
    ));
    vault.flush().unwrap();
    drop(vault);

    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    for view in [
        vault.snapshot_on(0, Some(pinned)).unwrap(),
        vault.snapshot_on(child, None).unwrap(),
    ] {
        assert!(view.outgoing(source, "toggle").unwrap().contains(target));
        assert_eq!(
            view.edge_citation(source, "relationship", target).unwrap(),
            Some(receipt)
        );
    }
    assert_eq!(
        vault
            .snapshot_on(0, Some(receipt.revision))
            .unwrap()
            .original(doc)
            .unwrap()
            .unwrap(),
        b"Document"
    );
    assert_eq!(
        vault
            .snapshot_on(0, Some(cited.revision))
            .unwrap()
            .edge_citation(source, "relationship", target)
            .unwrap(),
        Some(receipt)
    );
    assert!(
        vault
            .snapshot()
            .unwrap()
            .outgoing(source, "toggle")
            .unwrap()
            .is_empty()
    );
}
