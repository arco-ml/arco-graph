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
fn typed_paths_join_only_the_same_documentary_identity() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let branch = vault
        .fork_with_policy(
            0,
            "combined",
            "two distinct subjects with the same label",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![5, 6],
            }),
        )
        .unwrap()
        .branch_id;
    let topic = Entity {
        kind: "topic".into(),
        name: "Schedule".into(),
    };
    let work = Entity {
        kind: "activity".into(),
        name: "Inspection".into(),
    };
    let claims = |scope, suffix: &str| {
        let mut d = document(suffix, false);
        d.ring = AccessRing::Secret;
        d.scope = scope;
        d.claims = vec![
            Claim {
                subject: topic.clone(),
                predicate: "requires".into(),
                object: work.clone(),
                segment: 0,
            },
            Claim {
                subject: work.clone(),
                predicate: "produces".into(),
                object: Entity {
                    kind: "report".into(),
                    name: suffix.into(),
                },
                segment: 0,
            },
        ];
        d
    };
    for (scope, key) in [(5, "A"), (6, "B")] {
        vault.import_document(branch, claims(scope, key)).unwrap();
    }
    let reader = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![5, 6],
    };
    let view = vault.snapshot_for(branch, None, &reader).unwrap();
    let steps = ["requires".to_string(), "produces".to_string()];
    let result = view.corpus_paths(&topic, &steps, 2).unwrap();
    assert_eq!(result.paths.len(), 2);
    assert!(!result.truncated);
    assert_ne!(
        result.paths[0][0].subject_uid,
        result.paths[1][0].subject_uid
    );
    assert_ne!(
        result.paths[0][1].subject_uid,
        result.paths[1][1].subject_uid
    );
    for path in &result.paths {
        assert_eq!(path[0].object_uid, path[1].subject_uid);
        assert_eq!(path[0].sources[0].key, path[1].sources[0].key);
    }
    let first = view.corpus_paths(&topic, &steps, 1).unwrap();
    assert_eq!(first.paths, result.paths[..1]);
    assert!(first.truncated);
    let missing = view
        .corpus_paths(&topic, &[steps[0].clone(), "missing".into()], 1)
        .unwrap();
    assert!(missing.paths.is_empty() && !missing.truncated);
    assert!(view.corpus_paths(&topic, &[], 1).is_err());
    assert!(view.corpus_paths(&topic, &steps, 0).is_err());
}

#[test]
fn typed_paths_filter_every_object_kind_before_limiting_results() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let entity = |kind: &str, name: &str| Entity {
        kind: kind.into(),
        name: name.into(),
    };
    let topic = entity("topic", "Water");
    let meeting = entity("event", "Review");
    let report = entity("document", "Review");
    let solution = entity("solution", "Seal");
    let product = entity("product", "Seal");
    let mut doc = document("typed", false);
    for (subject, predicate, object) in [
        (&topic, "produces", &meeting),
        (&meeting, "lists", &solution),
        (&topic, "produces", &report),
        (&report, "lists", &product),
        (&report, "lists", &solution),
    ] {
        doc.claims.push(Claim {
            subject: subject.clone(),
            predicate: predicate.into(),
            object: object.clone(),
            segment: 0,
        });
    }
    vault.import_document(0, doc).unwrap();
    let view = vault.snapshot().unwrap();
    let generic = view
        .corpus_paths(&topic, &["produces".into(), "lists".into()], 100)
        .unwrap();
    assert_eq!(generic.paths.len(), 3);
    let typed = view
        .corpus_typed_paths(
            &topic,
            &[("produces", "DOCUMENT"), ("lists", "solution")],
            1,
        )
        .unwrap();
    assert!(!typed.truncated);
    assert_eq!(typed.paths.len(), 1);
    assert_eq!(typed.paths[0][0].object, report);
    assert_eq!(typed.paths[0][1].object, solution);
}

#[test]
fn path_budget_reports_incomplete_exploration_even_without_a_completed_path() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let mut doc = document("dense", false);
    let nodes: Vec<_> = (0..17)
        .map(|i| Entity {
            kind: "part".into(),
            name: format!("P{i}"),
        })
        .collect();
    for source in &nodes {
        for target in &nodes {
            doc.claims.push(Claim {
                subject: source.clone(),
                predicate: "feeds".into(),
                object: target.clone(),
                segment: 0,
            });
        }
    }
    vault.import_document(0, doc).unwrap();
    let steps = [
        "feeds".into(),
        "feeds".into(),
        "feeds".into(),
        "missing".into(),
    ];
    let view = vault.snapshot().unwrap();
    let result = view.corpus_paths(&nodes[0], &steps, 100).unwrap();
    assert!(result.paths.is_empty() && result.truncated);
    let filtered = view
        .corpus_typed_paths(
            &nodes[0],
            &[("feeds", "part"), ("feeds", "part"), ("feeds", "other")],
            100,
        )
        .unwrap();
    assert!(filtered.paths.is_empty() && filtered.truncated);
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
fn native_and_document_predicates_share_nfc_but_preserve_case_and_spaces() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let raw = "Cafe\u{301}  Ora";
    let nfc = "Café  Ora";
    let input = || {
        let mut input = document("labels", true);
        input.claims[0].predicate = raw.into();
        input
    };
    let (doc, _) = vault.import_document(0, input()).unwrap();
    let (source, target) = (doc.claims[0].subject_uid, doc.claims[0].object_uid);
    assert_eq!(doc.claims[0].predicate, nfc);
    assert!(!vault.import_document(0, input()).unwrap().1);
    let written = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![],
            edges: vec![NewEdge {
                source: Endpoint::Existing(source),
                target: Endpoint::Existing(target),
                predicate: nfc.into(),
                properties: Default::default(),
            }],
        })
        .unwrap();
    let child = vault.fork(0, "fixed", "keep support").unwrap();
    vault.import_document(0, document("labels", false)).unwrap();
    drop(vault);
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    for view in [
        vault.snapshot_on(0, Some(written.revision)).unwrap(),
        vault.snapshot_on(child.branch_id, None).unwrap(),
    ] {
        for spelling in [nfc, raw, "café  ora", "Café Ora"] {
            let exact = spelling == nfc || spelling == raw;
            assert_eq!(
                view.edge_properties(source, spelling, target)
                    .unwrap()
                    .is_some(),
                exact
            );
            assert_eq!(
                view.corpus_edge_sources(source, spelling, target)
                    .unwrap()
                    .len(),
                usize::from(exact)
            );
            assert_eq!(
                view.incoming(target, spelling).unwrap().contains(source),
                exact
            );
            assert_eq!(
                view.traverse(source, spelling, 1, Direction::Forward)
                    .unwrap()
                    .contains(target),
                exact
            );
            assert_eq!(
                view.pattern_intersect(&Pattern::Predicate(spelling.into()))
                    .unwrap()
                    .contains(source),
                exact
            );
            assert_eq!(
                view.corpus_traverse(target, Some(spelling), 1, Direction::Reverse)
                    .unwrap()
                    .len(),
                usize::from(exact)
            );
        }
    }
    let current = vault.snapshot().unwrap();
    assert!(
        current
            .corpus_edge_sources(source, raw, target)
            .unwrap()
            .is_empty()
    );
    assert!(
        current
            .edge_properties(source, raw, target)
            .unwrap()
            .is_some()
    );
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

#[test]
fn deleted_confirmed_endpoint_is_not_replaced_by_a_namesake_on_reimport() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let (public, _) = vault.import_document(0, document("public", true)).unwrap();
    let claim = &public.claims[0];
    let branch = vault
        .fork_with_policy(
            0,
            "inspection",
            "reserved source",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![],
            }),
        )
        .unwrap()
        .branch_id;
    let input = |text: &[u8]| {
        let mut doc = document("inspection", true);
        doc.original = text.to_vec();
        doc.ring = AccessRing::Secret;
        doc
    };
    let refs = [arco_core::EntityRef {
        entity: claim.subject.clone(),
        uid: claim.subject_uid,
    }];
    vault
        .import_document_with_refs(branch, input(b"A"), &refs)
        .unwrap();
    vault.delete_node_on(branch, claim.subject_uid).unwrap();
    let err = vault.import_document(branch, input(b"B")).unwrap_err();
    assert!(err.to_string().contains("requires a new reference"));
    // A replacement with no claim withdraws the obsolete assertion.
    let mut retired = input(b"C");
    retired.claims.clear();
    assert!(vault.import_document(branch, retired).unwrap().1);
}
