use arco_core::{
    Claim, CorpusInput, Entity, EntityRef, EvidenceView, PersistMode, Segment, SourceLocation,
    Vault,
};
use arco_proto::{
    AccessRing, BranchPolicy, EdgeProperties, Endpoint, EpistemicStatus, GraphBatch, LineRange,
    NewEdge, ReadContext, SourcedBatch, SourcedEdge,
};

fn entity(name: &str) -> Entity {
    Entity {
        kind: "part".into(),
        name: name.into(),
    }
}

fn claim(subject: &str, predicate: &str, object: &str, segment: u32) -> Claim {
    Claim {
        subject: entity(subject),
        predicate: predicate.into(),
        object: entity(object),
        segment,
    }
}

fn doc(key: &str, texts: &[&str], claims: Vec<Claim>) -> CorpusInput {
    CorpusInput {
        key: key.into(),
        title: key.into(),
        original: texts.join("\n").into_bytes(),
        ring: AccessRing::Public,
        scope: 0,
        segments: texts
            .iter()
            .map(|text| Segment {
                location: SourceLocation::Page(3),
                text: text.to_string(),
            })
            .collect(),
        claims,
    }
}

#[test]
fn joins_by_uid_and_exact_seed_segment_and_reserves_room_for_each_anchor() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let (a, _) = vault
        .import_document(
            0,
            doc(
                "survey",
                &["A has B and F.", "Generic background."],
                vec![claim("A", "has", "B", 0), claim("A", "includes", "F", 0)],
            ),
        )
        .unwrap();
    let mut failure = claim("B", "records failure of", "Trial E", 1);
    failure.object.kind = "attempt".into();
    let (b, _) = vault
        .import_document(
            0,
            doc(
                "choice",
                &["B favours D.", "B records the failure of Trial E."],
                vec![claim("B", "favours", "D", 0), failure],
            ),
        )
        .unwrap();
    let mut namesake = claim("B", "suggests", "Fake", 0);
    namesake.subject.kind = "organization".into();
    vault
        .import_document(0, doc("namesake", &["B suggests Fake."], vec![namesake]))
        .unwrap();
    let snapshot = vault.snapshot().unwrap();
    let evidence = EvidenceView::load(&snapshot).unwrap();
    assert!(evidence.paths(a.uid, 1, 10).unwrap().is_empty());
    assert!(evidence.paths(a.uid, 2, 10).unwrap().is_empty());
    assert!(evidence.paths(a.uid, 0, 0).unwrap().is_empty());
    let paths = evidence.paths(a.uid, 0, 2).unwrap();
    assert_eq!(paths.len(), 2);
    assert_eq!(
        (
            paths[0].anchor.predicate.as_str(),
            paths[1].anchor.predicate.as_str()
        ),
        ("has", "includes")
    );
    let route = &paths[0];
    assert_eq!(route.via_uid, Some(a.claims[0].object_uid));
    let next = route.next.as_ref().unwrap();
    assert_eq!(next.subject_uid, route.anchor.object_uid);
    assert_eq!(next.sources[0].citation.document, b.uid);
    assert_eq!(next.sources[0].excerpt, "B favours D.");
    assert_eq!(next.sources[0].segment, 0);
    assert_eq!(route.anchor.sources[0].excerpt, "A has B and F.");
    let all = evidence.paths(a.uid, 0, 20).unwrap();
    let failed = all
        .iter()
        .filter_map(|path| path.next.as_ref())
        .find(|edge| edge.predicate == "records failure of")
        .unwrap();
    assert_eq!(failed.subject_uid, route.anchor.object_uid);
    assert_eq!(
        (failed.object.kind.as_str(), failed.object.name.as_str()),
        ("attempt", "Trial E")
    );
    assert_eq!(failed.sources[0].segment, 1);
    assert_eq!(
        failed.sources[0].excerpt,
        "B records the failure of Trial E."
    );
    assert!(
        all.iter()
            .all(|r| r.next.as_ref().is_none_or(|n| n.object.name != "Fake"))
    );
}

#[test]
fn cross_document_route_obeys_reader_fork_history_and_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let (a, _) = vault
        .import_document(
            0,
            doc(
                "question",
                &["A points to B."],
                vec![claim("A", "points to", "B", 0)],
            ),
        )
        .unwrap();
    let scope = vault.register_scope("review").unwrap();
    let restricted = vault
        .fork_with_policy(
            0,
            "review",
            "private review",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![scope],
            }),
        )
        .unwrap()
        .branch_id;
    assert!(vault.snapshot_on(restricted, None).is_err());
    let mut private = doc(
        "choice",
        &["B selects D."],
        vec![claim("B", "selects", "D", 0)],
    );
    private.ring = AccessRing::Secret;
    private.scope = scope;
    let (b, _) = vault
        .import_document_with_refs(
            restricted,
            private,
            &[EntityRef {
                entity: entity("B"),
                uid: a.claims[0].object_uid,
            }],
        )
        .unwrap();
    let reader = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![scope],
    };
    let branch = vault
        .fork(restricted, "before", "preserve choice")
        .unwrap()
        .branch_id;
    let open = vault.snapshot().unwrap();
    let e = EvidenceView::load(&open).unwrap();
    assert!(e.paths(a.uid, 0, 10).unwrap()[0].next.is_none());
    assert!(e.paths(b.uid, 0, 10).unwrap().is_empty());

    let mut replacement = doc("choice", &["Evidence withdrawn."], vec![]);
    replacement.ring = AccessRing::Secret;
    replacement.scope = scope;
    vault.import_document(restricted, replacement).unwrap();
    let now = vault.snapshot_for(restricted, None, &reader).unwrap();
    let current = EvidenceView::load(&now).unwrap();
    assert!(current.paths(a.uid, 0, 10).unwrap()[0].next.is_none());
    assert!(current.paths(b.uid, 0, 10).unwrap().is_empty());
    for snapshot in [
        vault.snapshot_for(branch, None, &reader).unwrap(),
        vault
            .snapshot_for(restricted, Some(b.revision), &reader)
            .unwrap(),
    ] {
        let paths = EvidenceView::load(&snapshot)
            .unwrap()
            .paths(a.uid, 0, 10)
            .unwrap();
        let next = paths[0].next.as_ref().unwrap();
        assert_eq!(next.object.name, "D");
        assert_eq!(next.sources[0].citation.document, b.uid);
        assert_eq!(next.sources[0].excerpt, "B selects D.");
    }
}

#[test]
fn approval_requires_an_active_native_citation_and_is_bound_to_the_exact_triple() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let (anchor, _) = vault
        .import_document(
            0,
            doc(
                "signal",
                &["A supports B and C."],
                vec![
                    claim("A", "supports", "B", 0),
                    claim("A", "supports", "C", 0),
                ],
            ),
        )
        .unwrap();
    let (proof, _) = vault
        .import_document(
            0,
            doc(
                "review",
                &["Reviewer approved A supports B."],
                vec![claim("A", "supports", "B", 0)],
            ),
        )
        .unwrap();
    let native_edge = |i: usize, status| NewEdge {
        properties: EdgeProperties {
            status,
            confidence: 92,
            ..Default::default()
        },
        source: Endpoint::Existing(anchor.claims[i].subject_uid),
        target: Endpoint::Existing(anchor.claims[i].object_uid),
        predicate: "supports".into(),
    };
    vault
        .graph_put_sourced_batch_on(
            0,
            SourcedBatch {
                document: proof.uid,
                nodes: vec![],
                edges: vec![SourcedEdge {
                    edge: native_edge(0, EpistemicStatus::Approved),
                    lines: LineRange { first: 1, last: 1 },
                }],
            },
        )
        .unwrap();
    vault
        .graph_put_batch(GraphBatch {
            nodes: vec![],
            edges: vec![native_edge(1, EpistemicStatus::Approved)],
        })
        .unwrap();
    let old = vault.snapshot().unwrap();
    let paths = EvidenceView::load(&old)
        .unwrap()
        .paths(anchor.uid, 0, 2)
        .unwrap();
    let approved = paths[0].anchor.native.as_ref().unwrap();
    assert_eq!(approved.status, EpistemicStatus::Approved);
    assert_eq!(approved.confidence, 92);
    assert_eq!(approved.citation.document, proof.uid);
    assert!(paths[1].anchor.native.is_none());
    assert_eq!(paths[0].anchor.sources.len(), 2);
    // Retire only the assertion; even identical original bytes acquire a new document UID.
    let (revised, _) = vault
        .import_document(
            0,
            doc("review", &["Reviewer approved A supports B."], vec![]),
        )
        .unwrap();
    assert_ne!(proof.uid, revised.uid);
    let now = vault.snapshot().unwrap();
    let remaining = EvidenceView::load(&now)
        .unwrap()
        .paths(anchor.uid, 0, 2)
        .unwrap();
    assert_eq!(remaining[0].anchor.sources.len(), 1);
    assert_eq!(remaining[0].anchor.sources[0].citation.document, anchor.uid);
    assert!(remaining[0].anchor.native.is_none());
}
