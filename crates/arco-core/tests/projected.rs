use arco_core::{Claim, CorpusInput, Entity, PersistMode, Segment, SourceLocation, Vault};
use arco_proto::{
    AccessRing, BranchPolicy, Direction, Endpoint, GraphBatch, NewEdge, NewNode, Pattern,
    ReadContext,
};

fn document(key: &str, with_claim: bool) -> CorpusInput {
    let entity = |name: &str| Entity {
        kind: "part".into(),
        name: name.into(),
    };
    CorpusInput {
        key: key.into(),
        title: key.into(),
        ring: AccessRing::Public,
        scope: 0,
        original: b"Pump feeds Tank".to_vec(),
        segments: vec![Segment {
            location: SourceLocation::Page(2),
            text: "Pump feeds Tank".into(),
        }],
        claims: if with_claim {
            vec![Claim {
                subject: entity("Pump"),
                predicate: "feeds".into(),
                object: entity("Tank"),
                segment: 0,
            }]
        } else {
            vec![]
        },
    }
}

#[test]
fn two_sources_retire_independently_across_fork_merge_and_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
    let (a, _) = vault.import_document(0, document("one", true)).unwrap();
    let edge = &a.claims[0];
    let (pump, tank) = (edge.subject_uid, edge.object_uid);
    let (b, _) = vault.import_document(0, document("two", true)).unwrap();
    let historical = b.revision;
    let branch = vault
        .fork(0, "remove", "withdraw sources independently")
        .unwrap()
        .branch_id;
    vault
        .import_document(branch, document("one", false))
        .unwrap();
    let view = vault.snapshot_on(branch, None).unwrap();
    assert_eq!(
        view.corpus_edge_sources(pump, "feeds", tank)
            .unwrap()
            .iter()
            .map(|s| s.document)
            .collect::<Vec<_>>(),
        [b.uid]
    );
    assert!(view.incoming(tank, "feeds").unwrap().contains(pump));
    assert_eq!(
        view.corpus_traverse(tank, None, 1, Direction::Reverse)
            .unwrap()[0]
            .sources
            .len(),
        1
    );
    assert_eq!(
        vault
            .snapshot()
            .unwrap()
            .corpus_relations(Some(pump), 1)
            .unwrap()[0]
            .sources
            .len(),
        2
    );
    vault.merge(branch).unwrap();
    // A native edge beyond the projected edge must remain reachable by mixed traversal.
    let sink = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![NewNode::public("part", b"Sink".to_vec())],
            edges: vec![NewEdge {
                source: Endpoint::Existing(tank),
                predicate: "feeds".into(),
                target: Endpoint::New(0),
                properties: Default::default(),
            }],
        })
        .unwrap()
        .nodes[0];
    assert!(
        vault
            .snapshot()
            .unwrap()
            .traverse(pump, "feeds", 2, Direction::Forward)
            .unwrap()
            .contains(sink)
    );
    assert!(
        vault
            .snapshot()
            .unwrap()
            .traverse(sink, "feeds", 2, Direction::Reverse)
            .unwrap()
            .contains(pump)
    );
    vault.import_document(0, document("two", false)).unwrap();
    vault.flush().unwrap();
    drop(view);
    drop(vault);
    let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
    let view = vault.snapshot().unwrap();
    assert!(view.corpus_relations(Some(pump), 1).unwrap().is_empty());
    assert!(view.outgoing(pump, "feeds").unwrap().is_empty());
    let predicate = Pattern::Predicate("feeds".into());
    assert_eq!(
        view.pattern_intersect(&predicate)
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        [tank]
    );
    assert!(
        view.corpus_traverse(pump, None, 2, Direction::Both)
            .unwrap()
            .is_empty()
    );
    let old = vault.snapshot_on(0, Some(historical)).unwrap();
    let old_sources = old.corpus_edge_sources(pump, "feeds", tank).unwrap();
    assert_eq!(
        old_sources.iter().map(|s| s.document).collect::<Vec<_>>(),
        [a.uid, b.uid]
    );
    assert!(
        old.traverse(pump, "feeds", 1, Direction::Forward)
            .unwrap()
            .contains(tank)
    );
    assert!(old.pattern_intersect(&predicate).unwrap().contains(pump));
    let child = vault.snapshot_on(branch, None).unwrap();
    assert_eq!(
        child
            .corpus_edge_sources(pump, "feeds", tank)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn native_and_documentary_support_can_be_withdrawn_independently() {
    let directory = tempfile::tempdir().unwrap();
    let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
    let (doc, _) = vault.import_document(0, document("drawing", true)).unwrap();
    let claim = &doc.claims[0];
    let (pump, tank) = (claim.subject_uid, claim.object_uid);
    vault
        .graph_put_batch(GraphBatch {
            nodes: vec![],
            edges: vec![NewEdge {
                source: Endpoint::Existing(pump),
                target: Endpoint::Existing(tank),
                predicate: "feeds".into(),
                properties: Default::default(),
            }],
        })
        .unwrap();
    let fork = vault
        .fork(0, "native withdrawal", "keep the drawing")
        .unwrap();
    vault
        .remove_edge_on(fork.branch_id, pump, "feeds", tank)
        .unwrap();
    vault
        .import_document(0, document("drawing", false))
        .unwrap();

    let native_only = vault.snapshot().unwrap();
    let source_only = vault.snapshot_on(fork.branch_id, None).unwrap();
    for view in [&native_only, &source_only] {
        assert_eq!(
            view.outgoing(pump, "feeds")
                .unwrap()
                .iter()
                .collect::<Vec<_>>(),
            [tank]
        );
    }
    assert!(
        native_only
            .edge_properties(pump, "feeds", tank)
            .unwrap()
            .is_some()
    );
    assert!(
        native_only
            .corpus_edge_sources(pump, "feeds", tank)
            .unwrap()
            .is_empty()
    );
    assert!(
        source_only
            .edge_properties(pump, "feeds", tank)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        source_only
            .corpus_edge_sources(pump, "feeds", tank)
            .unwrap()[0]
            .document,
        doc.uid
    );
}

#[test]
fn private_or_deleted_evidence_does_not_change_public_traversal() {
    let directory = tempfile::tempdir().unwrap();
    let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
    let (a, _) = vault.import_document(0, document("visible", true)).unwrap();
    let (pump, tank) = (a.claims[0].subject_uid, a.claims[0].object_uid);
    let before = vault.snapshot().unwrap().corpus_relations(None, 5).unwrap();
    let scope = vault.register_scope("maintenance").unwrap();
    let branch = vault
        .fork_with_policy(
            0,
            "private",
            "separate sources",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![scope],
            }),
        )
        .unwrap()
        .branch_id;
    let mut private = document("private", true);
    private.ring = AccessRing::Secret;
    private.scope = scope;
    let (b, _) = vault.import_document(branch, private).unwrap();
    let full = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![scope],
    };
    assert_eq!(
        vault
            .snapshot_for(branch, None, &full)
            .unwrap()
            .corpus_relations(None, 10)
            .unwrap()
            .len(),
        2
    );
    assert!(vault.snapshot_on(branch, None).is_err());
    let public = vault.snapshot().unwrap();
    assert_eq!(public.corpus_relations(None, 5).unwrap(), before);
    assert_eq!(
        public
            .pattern_intersect(&Pattern::Predicate("feeds".into()))
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        [pump]
    );
    assert!(
        public
            .outgoing(b.claims[0].subject_uid, "feeds")
            .unwrap()
            .is_empty()
    );
    // Native ownership of the same edge survives the retirement of its only document.
    vault
        .graph_put_batch(GraphBatch {
            nodes: vec![],
            edges: vec![NewEdge {
                source: Endpoint::Existing(pump),
                predicate: "feeds".into(),
                target: Endpoint::Existing(tank),
                properties: Default::default(),
            }],
        })
        .unwrap();
    vault.delete_node_on(0, a.uid).unwrap();
    let head = vault.snapshot().unwrap();
    assert!(head.outgoing(pump, "feeds").unwrap().contains(tank));
    assert!(
        head.corpus_edge_sources(pump, "feeds", tank)
            .unwrap()
            .is_empty()
    );
    assert!(
        head.corpus_traverse(pump, None, 1, Direction::Forward)
            .unwrap()
            .is_empty()
    );
    assert_eq!(public.corpus_relations(None, 5).unwrap(), before);
}

#[test]
fn merge_rejects_projected_evidence_racing_an_endpoint_deletion() {
    for parent_deletes in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
        let (doc, _) = vault
            .import_document(0, document("original", true))
            .unwrap();
        let uid = doc.claims[0].subject_uid;
        let branch = vault.fork(0, "change", "merge conflict").unwrap().branch_id;
        let (delete, add) = if parent_deletes {
            (0, branch)
        } else {
            (branch, 0)
        };
        vault.delete_node_on(delete, uid).unwrap();
        vault
            .import_document(add, document("new source", true))
            .unwrap();
        let before = vault.snapshot().unwrap();
        let revision = before.revision();
        assert!(matches!(
            vault.merge(branch),
            Err(arco_core::Error::MergeConflict(_))
        ));
        assert_eq!(vault.snapshot().unwrap().revision(), revision);
        assert_eq!(
            before.corpus_relations(None, 10).unwrap(),
            vault
                .snapshot()
                .unwrap()
                .corpus_relations(None, 10)
                .unwrap()
        );
    }
}

#[test]
fn limited_relation_page_preserves_predicate_order_and_long_labels() {
    let directory = tempfile::tempdir().unwrap();
    let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
    let mut input = document("labels", true);
    let template = input.claims.pop().unwrap();
    let long = "a".repeat(75_000);
    for predicate in ["z", long.as_str(), "m", "a\0b", "a"] {
        let mut claim = template.clone();
        claim.predicate = predicate.into();
        input.claims.push(claim);
    }
    let (doc, _) = vault.import_document(0, input).unwrap();
    let view = vault.snapshot().unwrap();
    let first = view.corpus_relations(None, 2).unwrap();
    assert_eq!(
        first
            .iter()
            .map(|r| r.predicate.as_str())
            .collect::<Vec<_>>(),
        ["a", "a\0b"]
    );
    assert_eq!(
        view.corpus_edge_sources(doc.claims[0].subject_uid, &long, doc.claims[0].object_uid)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(view.corpus_relations(None, 10).unwrap().len(), 5);
    let (a, b) = (doc.claims[0].subject_uid, doc.claims[0].object_uid);
    assert!(view.outgoing(a, &long).unwrap().contains(b));
    assert!(view.incoming(b, &long).unwrap().contains(a));
    assert!(
        view.traverse(a, &long, 1, Direction::Forward)
            .unwrap()
            .contains(b)
    );
    assert!(
        view.pattern_intersect(&Pattern::Predicate(long.clone()))
            .unwrap()
            .contains(a)
    );
}
