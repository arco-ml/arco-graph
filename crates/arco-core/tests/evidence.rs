use arco_core::{Error, PersistMode, Vault};
use arco_proto::{
    AccessRing, BranchPolicy, Endpoint, GraphBatch, LineRange, NewEdge, NewNode, Pattern,
    ReadContext, SourcedBatch, SourcedEdge, Uid,
};

fn sourced(document: Uid, source: Endpoint, target: Endpoint, lines: LineRange) -> SourcedBatch {
    SourcedBatch {
        document,
        nodes: vec![],
        edges: vec![SourcedEdge {
            edge: NewEdge {
                properties: Default::default(),
                source,
                predicate: "uses".into(),
                target,
            },
            lines,
        }],
    }
}

#[test]
fn sourced_edges_commit_once_and_keep_their_historical_citation() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let source = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![NewNode::public(
                "note",
                b"Fixture\nController uses display.",
            )],
            edges: vec![],
        })
        .unwrap();
    let document = source.nodes[0];
    let branch = vault.fork(0, "evidence", "batch retry").unwrap().branch_id;
    let input = || {
        let mut request = sourced(
            document,
            Endpoint::New(0),
            Endpoint::New(1),
            LineRange { first: 2, last: 2 },
        );
        request.nodes = vec![
            NewNode::public("component", b"Controller"),
            NewNode::public("component", b"Display"),
        ];
        request
    };

    let mut receipts = std::thread::scope(|threads| {
        let vault = &vault;
        let input = &input;
        (0..6)
            .map(|_| {
                threads.spawn(move || vault.graph_put_sourced_batch_on(branch, input()).unwrap())
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(receipts.iter().filter(|(_, written)| *written).count(), 1);
    let (commit, _) = receipts.pop().unwrap();
    assert!(
        receipts.iter().all(
            |(receipt, _)| receipt.revision == commit.revision && receipt.nodes == commit.nodes
        )
    );
    let [from, to] = commit.nodes[..] else {
        panic!("unexpected endpoints")
    };
    let original = vault.snapshot_on(branch, None).unwrap();
    assert_eq!(original.visible_mask().unwrap().len(), 3);
    let citation = original.edge_citation(from, "uses", to).unwrap().unwrap();
    assert_eq!(citation.document, document);
    assert_eq!(citation.branch, branch);
    assert!(citation.revision < commit.revision);
    assert_eq!(citation.lines.first, 2);
    assert_eq!(
        vault
            .snapshot_on(branch, Some(citation.revision))
            .unwrap()
            .original(document)
            .unwrap()
            .unwrap(),
        b"Fixture\nController uses display."
    );
    let fork = vault
        .fork(branch, "fixed", "historical evidence")
        .unwrap()
        .branch_id;
    vault.remove_edge_on(branch, from, "uses", to).unwrap();
    assert!(
        vault
            .snapshot_on(branch, None)
            .unwrap()
            .edge_citation(from, "uses", to)
            .unwrap()
            .is_none()
    );
    drop(original);
    vault.flush().unwrap();
    drop(vault);

    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    for view in [
        vault.snapshot_on(branch, Some(commit.revision)).unwrap(),
        vault.snapshot_on(fork, None).unwrap(),
    ] {
        assert!(view.outgoing(from, "uses").unwrap().contains(to));
        assert_eq!(
            view.edge_citation(from, "uses", to).unwrap(),
            Some(citation)
        );
    }
    let (retry, written) = vault.graph_put_sourced_batch_on(branch, input()).unwrap();
    assert!(!written);
    assert_eq!(retry.nodes, commit.nodes);
    assert!(
        vault
            .snapshot_on(branch, None)
            .unwrap()
            .outgoing(from, "uses")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn evidence_acl_blocks_promotion_even_with_public_endpoints_and_document() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let ids = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![
                NewNode::public("note", b"Evidence"),
                NewNode::public("component", b"A"),
                NewNode::public("component", b"B"),
            ],
            edges: vec![],
        })
        .unwrap();
    let [document, source, target] = ids.nodes[..] else {
        panic!("unexpected fixture")
    };
    let policy = BranchPolicy {
        ring: AccessRing::Operational,
        scopes: vec![2],
    };
    let context = ReadContext {
        max_ring: policy.ring,
        allowed_scopes: policy.scopes.clone(),
    };
    let restricted = vault
        .fork_with_policy(0, "restricted", "document context", Some(policy))
        .unwrap()
        .branch_id;
    let nested = vault
        .fork(restricted, "nested", "retain source policy")
        .unwrap()
        .branch_id;
    let batch = || {
        sourced(
            document,
            Endpoint::Existing(source),
            Endpoint::Existing(target),
            LineRange { first: 1, last: 1 },
        )
    };
    let before = vault.snapshot().unwrap();
    let pattern = Pattern::Predicate("uses".into());
    vault.graph_put_sourced_batch_on(nested, batch()).unwrap();
    vault.merge(nested).unwrap();
    let authorized = vault.snapshot_for(restricted, None, &context).unwrap();
    let citation = authorized
        .edge_citation(source, "uses", target)
        .unwrap()
        .unwrap();
    assert_eq!(citation.branch, nested);
    assert!(
        authorized
            .pattern_intersect(&pattern)
            .unwrap()
            .contains(source)
    );
    assert!(vault.snapshot_on(restricted, None).is_err());
    assert!(matches!(
        vault.merge(restricted),
        Err(Error::AclBranchViolation)
    ));
    let after = vault.snapshot().unwrap();
    assert_eq!(before.revision(), after.revision());
    assert_eq!(
        before.pattern_intersect(&pattern).unwrap(),
        after.pattern_intersect(&pattern).unwrap()
    );
    assert_eq!(
        before.outgoing(source, "uses").unwrap(),
        after.outgoing(source, "uses").unwrap()
    );
    assert!(
        after
            .edge_citation(source, "uses", target)
            .unwrap()
            .is_none()
    );
}

#[test]
fn invalid_evidence_leaves_the_graph_and_allocators_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let root = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![NewNode::public("note", b"only one line")],
            edges: vec![],
        })
        .unwrap();
    let document = root.nodes[0];
    let mut request = sourced(
        document,
        Endpoint::Existing(document),
        Endpoint::New(0),
        LineRange { first: 1, last: 2 },
    );
    request
        .nodes
        .push(NewNode::public("component", b"rejected"));
    assert!(matches!(
        vault.graph_put_sourced_batch_on(0, request),
        Err(Error::Invalid(_))
    ));
    assert_eq!(vault.snapshot().unwrap().revision(), root.revision);
    let next = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![NewNode::public("component", b"valid")],
            edges: vec![],
        })
        .unwrap();
    assert_eq!(next.nodes[0], document + 1);
}

#[test]
fn invalid_edge_metadata_cannot_publish_graph_data_or_forge_citations() {
    use arco_proto::EdgeProperties;
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let before = vault.snapshot().unwrap().revision();
    for properties in [
        EdgeProperties {
            confidence: 101,
            ..Default::default()
        },
        EdgeProperties {
            weight_cost: f32::NAN,
            ..Default::default()
        },
        EdgeProperties {
            attrs_json: b"bad JSON".to_vec(),
            ..Default::default()
        },
        EdgeProperties {
            attrs_json: br#"{ "arco_citation_v1": [1,0,1,1,1] }"#.to_vec(),
            ..Default::default()
        },
    ] {
        let written = vault.graph_put_batch(GraphBatch {
            nodes: vec![NewNode::public("example", b"fixture")],
            edges: vec![NewEdge {
                source: Endpoint::New(0),
                target: Endpoint::New(0),
                predicate: "points_to".into(),
                properties,
            }],
        });
        assert!(matches!(written, Err(Error::Invalid(_))));
        assert_eq!(vault.snapshot().unwrap().revision(), before);
    }
}

#[test]
fn promotion_and_replay_keep_the_original_approval_and_pinned_proof() {
    use arco_proto::{EdgeProperties, EpistemicStatus};
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let nodes = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![
                NewNode::public("note", b"Intro\nEvidence"),
                NewNode::public("component", b"A"),
                NewNode::public("component", b"B"),
            ],
            edges: vec![],
        })
        .unwrap()
        .nodes;
    let [doc, from, to] = nodes[..] else {
        panic!("expected three nodes")
    };
    let lines = LineRange { first: 2, last: 2 };
    let sourced_request = || sourced(doc, Endpoint::Existing(from), Endpoint::Existing(to), lines);
    let ordinary = |properties| GraphBatch {
        nodes: vec![],
        edges: vec![NewEdge {
            source: Endpoint::Existing(from),
            predicate: "uses".into(),
            target: Endpoint::Existing(to),
            properties,
        }],
    };
    let (extracted, _) = vault
        .graph_put_sourced_batch_on(0, sourced_request())
        .unwrap();
    let citation = vault
        .snapshot()
        .unwrap()
        .edge_citation(from, "uses", to)
        .unwrap()
        .unwrap();
    let approved = EdgeProperties {
        status: EpistemicStatus::Approved,
        confidence: 92,
        weight_cost: 2.5,
        attrs_json: Vec::new(),
    };
    let mut conflicting = approved.clone();
    conflicting.attrs_json = b"{}".to_vec();
    assert!(matches!(
        vault.graph_put_batch(ordinary(conflicting)),
        Err(Error::Invalid(_))
    ));
    assert_eq!(vault.snapshot().unwrap().revision(), extracted.revision);

    let approval = vault.graph_put_batch(ordinary(approved.clone())).unwrap();
    vault.flush().unwrap();
    drop(vault);
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    for props in [Default::default(), approved.clone()] {
        let replay = vault.graph_put_batch(ordinary(props)).unwrap();
        assert_eq!(replay.revision, approval.revision);
    }
    let fork = vault
        .fork(0, "test-replay", "pinned source")
        .unwrap()
        .branch_id;
    let mut equivalent = sourced_request();
    equivalent.edges[0].edge.properties = approved.clone();
    let (receipt, wrote) = vault.graph_put_sourced_batch_on(fork, equivalent).unwrap();
    assert!(!wrote);
    let between = vault
        .graph_put_batch_on(
            fork,
            GraphBatch {
                nodes: vec![NewNode::public("note", b"second revision")],
                edges: vec![],
            },
        )
        .unwrap();
    let mut equivalent = sourced_request();
    equivalent.edges[0].edge.properties = approved.clone();
    let (retry, wrote) = vault.graph_put_sourced_batch_on(fork, equivalent).unwrap();
    assert!(!wrote);
    assert_eq!(retry.revision, receipt.revision);
    assert_eq!(
        vault.snapshot_on(fork, None).unwrap().revision(),
        between.revision
    );
    for branch in [0, fork] {
        let view = vault.snapshot_on(branch, None).unwrap();
        assert_eq!(
            view.edge_properties(from, "uses", to).unwrap(),
            Some(approved.clone())
        );
        assert_eq!(
            view.edge_citation(from, "uses", to).unwrap(),
            Some(citation)
        );
    }
    let before = vault.snapshot_on(0, Some(extracted.revision)).unwrap();
    assert_eq!(
        before.edge_properties(from, "uses", to).unwrap(),
        Some(EdgeProperties::default())
    );
    assert_eq!(
        before.edge_citation(from, "uses", to).unwrap(),
        Some(citation)
    );
    assert_eq!(
        vault
            .snapshot_on(citation.branch, Some(citation.revision))
            .unwrap()
            .original(doc)
            .unwrap()
            .unwrap(),
        b"Intro\nEvidence"
    );
}

#[test]
fn conflicting_approval_properties_or_proof_reject_the_whole_batch() {
    use arco_proto::{EdgeProperties, EpistemicStatus};
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let nodes = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![
                NewNode::public("note", b"A\nB"),
                NewNode::public("note", b"C\nD"),
            ],
            edges: vec![],
        })
        .unwrap()
        .nodes;
    let [a, b] = nodes[..] else {
        panic!("expected two nodes")
    };
    let first = LineRange { first: 1, last: 1 };
    let request = |doc, lines| sourced(doc, Endpoint::Existing(a), Endpoint::Existing(b), lines);
    let approved = EdgeProperties {
        status: EpistemicStatus::Approved,
        confidence: 92,
        ..Default::default()
    };
    let mut input = request(a, first);
    input.edges[0].edge.properties = approved.clone();
    let (saved, _) = vault.graph_put_sourced_batch_on(0, input).unwrap();
    let original = vault
        .snapshot()
        .unwrap()
        .edge_citation(a, "uses", b)
        .unwrap()
        .unwrap();
    for (doc, span, props) in [
        (b, first, EdgeProperties::default()),
        (a, LineRange { first: 2, last: 2 }, approved.clone()),
        (
            a,
            first,
            EdgeProperties {
                confidence: 91,
                ..approved.clone()
            },
        ),
        (
            a,
            first,
            EdgeProperties {
                status: EpistemicStatus::RolledBack,
                ..Default::default()
            },
        ),
    ] {
        let mut input = request(doc, span);
        input
            .nodes
            .push(NewNode::public("note", b"must be rolled back"));
        input.edges[0].edge.properties = props;
        assert!(matches!(
            vault.graph_put_sourced_batch_on(0, input),
            Err(Error::MergeConflict(_))
        ));
        let view = vault.snapshot().unwrap();
        assert_eq!(view.revision(), saved.revision);
        assert!(view.node(b + 1).unwrap().is_none());
        assert_eq!(
            view.edge_properties(a, "uses", b).unwrap(),
            Some(approved.clone())
        );
        assert_eq!(view.edge_citation(a, "uses", b).unwrap(), Some(original));
    }
}

#[test]
fn uniform_replay_with_new_targets_preserves_the_inherited_approved_edge() {
    use arco_proto::{EdgeProperties, EpistemicStatus};
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let nodes = vault
        .graph_put_batch(GraphBatch {
            nodes: (0..129)
                .map(|id: u16| NewNode::public("component", id.to_be_bytes().to_vec()))
                .collect(),
            edges: vec![],
        })
        .unwrap()
        .nodes;
    let source = nodes[0];
    let last = *nodes.last().unwrap();
    let ordinary = |target, properties| NewEdge {
        source: Endpoint::Existing(source),
        predicate: "depends".into(),
        target: Endpoint::Existing(target),
        properties,
    };
    let approved = EdgeProperties {
        status: EpistemicStatus::Approved,
        confidence: 92,
        attrs_json: br#"{"review":1}"#.to_vec(),
        ..Default::default()
    };
    vault
        .graph_put_batch(GraphBatch {
            nodes: vec![],
            edges: vec![ordinary(last, approved.clone())],
        })
        .unwrap();
    let fork = vault
        .fork(0, "mixed", "batch over compact threshold")
        .unwrap()
        .branch_id;
    let edges = nodes[1..]
        .iter()
        .map(|&uid| ordinary(uid, EdgeProperties::default()))
        .collect();
    vault
        .graph_put_batch_on(
            fork,
            GraphBatch {
                nodes: vec![],
                edges,
            },
        )
        .unwrap();
    let view = vault.snapshot_on(fork, None).unwrap();
    assert_eq!(
        view.edge_properties(source, "depends", last).unwrap(),
        Some(approved.clone())
    );
    assert_eq!(view.outgoing(source, "depends").unwrap().len(), 128);
    let main = vault.snapshot().unwrap();
    assert_eq!(main.outgoing(source, "depends").unwrap().len(), 1);
    assert_eq!(
        main.edge_properties(source, "depends", last).unwrap(),
        Some(approved)
    );
}
