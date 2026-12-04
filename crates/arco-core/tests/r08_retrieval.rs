use arco_core::{CorpusInput, Error, PersistMode, SearchIndex, Segment, SourceLocation, Vault};
use arco_proto::{AccessRing, BranchPolicy, ReadContext};

fn passage(key: &str, text: &str) -> CorpusInput {
    CorpusInput {
        key: key.into(),
        title: ".".into(),
        original: text.as_bytes().to_vec(),
        segments: vec![Segment {
            location: SourceLocation::Page(1),
            text: text.into(),
        }],
        ring: AccessRing::Public,
        scope: 0,
        claims: vec![],
    }
}

#[test]
fn private_near_duplicates_leave_public_scores_order_and_counts_byte_identical() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    for (key, text) in [
        ("a", "access request"),
        ("b", "access request rectification objection form"),
    ] {
        vault.import_document(0, passage(key, text)).unwrap();
    }
    let public_bytes = |vault: &Vault| {
        let index = SearchIndex::load(&vault.snapshot().unwrap()).unwrap();
        serde_json::to_vec(&[
            index.similar("access request", 2),
            index.similar("confidentialcanary", 50),
        ])
        .unwrap()
    };
    let before = public_bytes(&vault);
    let private = vault
        .fork_with_policy(
            0,
            "staff",
            "restricted sources",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![7],
            }),
        )
        .unwrap()
        .branch_id;
    for i in 0..32 {
        let mut doc = passage(&format!("near-{i}"), "access request confidentialcanary");
        doc.ring = AccessRing::Secret;
        doc.scope = 7;
        vault.import_document(private, doc).unwrap();
    }
    vault.flush().unwrap();
    drop(vault);
    let reopened = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    assert_eq!(public_bytes(&reopened), before);
    let staff = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![7],
    };
    let staff_view = reopened.snapshot_for(private, None, &staff).unwrap();
    let staff_index = SearchIndex::load(&staff_view).unwrap();
    assert!(
        staff_index
            .similar("access request", 2)
            .iter()
            .any(|hit| hit.source.key.starts_with("near-"))
    );
    let hits = staff_index.similar("confidentialcanary", 50);
    assert_eq!(
        hits.iter()
            .filter(|hit| hit.source.key.starts_with("near-"))
            .count(),
        32
    );
    for unauthorized in [
        ReadContext::default(),
        ReadContext {
            max_ring: AccessRing::Secret,
            allowed_scopes: vec![],
        },
        ReadContext {
            max_ring: AccessRing::Public,
            allowed_scopes: vec![7],
        },
    ] {
        assert!(reopened.snapshot_for(private, None, &unauthorized).is_err());
    }
}

#[test]
fn a_late_document_update_cannot_restore_seeds_from_a_retired_source() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let original = "technical annex";
    let (source, _) = vault.import_document(0, passage("a", original)).unwrap();
    let fork = vault
        .fork(0, "copy", "before retirement")
        .unwrap()
        .branch_id;
    let pending = SearchIndex::load(&vault.snapshot().unwrap()).unwrap();
    let before = pending.similar(original, 10);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].source.document, source.uid);

    let retired_at = vault.delete_node_on(0, source.uid).unwrap();
    let result = vault.import_document_if(
        0,
        passage("a", "technical annex with late edits"),
        Some(source.uid),
    );
    assert!(matches!(result, Err(Error::MergeConflict(_))));
    vault.flush().unwrap();
    drop(vault);
    let reopened = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let current = reopened.snapshot().unwrap();
    assert_eq!(current.revision(), retired_at);
    assert!(
        SearchIndex::load(&current)
            .unwrap()
            .similar(original, 10)
            .is_empty()
    );
    for view in [
        reopened.snapshot_on(0, Some(source.revision)).unwrap(),
        reopened.snapshot_on(fork, None).unwrap(),
    ] {
        assert_eq!(
            view.original(source.uid).unwrap().unwrap(),
            original.as_bytes()
        );
        assert_eq!(
            SearchIndex::build(&view).unwrap().similar(original, 10),
            before
        );
        assert_eq!(
            SearchIndex::load(&view).unwrap().similar(original, 10),
            before
        );
    }
}
