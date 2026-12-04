use arco_core::{
    CorpusInput, DOCUMENT_LINK_PREDICATE, DocumentLinkInput, DocumentReference, DocumentTarget,
    Error, PersistMode, Result, SourceLocation, Vault,
};
use arco_proto::{AccessRing, BranchPolicy, Direction, Pattern, ReadContext};

fn input(key: &str, body: &str) -> CorpusInput {
    CorpusInput {
        key: key.into(),
        title: key.into(),
        original: body.as_bytes().into(),
        ring: AccessRing::Public,
        scope: 0,
        segments: vec![],
        claims: vec![],
    }
}

fn links(names: &[&str], refs: Vec<(DocumentTarget, u32)>) -> DocumentLinkInput {
    DocumentLinkInput {
        aliases: names.iter().map(|name| (*name).into()).collect(),
        references: refs
            .into_iter()
            .map(|(target, line)| DocumentReference { target, line })
            .collect(),
    }
}

fn key(name: &str) -> DocumentTarget {
    DocumentTarget::Key(name.into())
}
fn alias(name: &str) -> DocumentTarget {
    DocumentTarget::Alias(name.into())
}

#[test]
fn target_arrival_and_withdrawal_survive_forks_restarts_and_history() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let source = || input("guide/index.md", "[part](part.md)\r\n\r\n[[Part]]\n");
    let references = || {
        links(
            &[],
            vec![
                (key("guide/part.md"), 1),
                (alias("guide:Part"), 3),
                (key("guide/part.md"), 1),
            ],
        )
    };
    let (a, _) = vault.import_document_with_links(0, source(), &[], references())?;
    let before = vault.snapshot()?;
    assert!(before.document_links(None, None, 100)?.is_empty());
    let fork = vault
        .fork(0, "before target", "check branch isolation")?
        .branch_id;
    let (b, _) = vault.import_document_with_links(
        0,
        input("guide/part.md", "details"),
        &[],
        links(&["guide:Part"], vec![]),
    )?;
    let now = vault.snapshot()?;
    let expected = now.document_links(None, None, 100)?;
    assert_eq!(expected.len(), 1);
    let rel = &expected[0];
    assert_eq!((rel.subject_uid, rel.object_uid), (a.uid, b.uid));
    assert_eq!(
        rel.sources
            .iter()
            .map(|c| (&c.location, c.revision))
            .collect::<Vec<_>>(),
        [
            (&SourceLocation::Lines { first: 1, last: 1 }, a.revision),
            (&SourceLocation::Lines { first: 3, last: 3 }, a.revision)
        ]
    );
    assert_eq!(
        now.document_links(None, Some("guide/part.md"), 1)?,
        expected
    );
    assert_eq!(now.corpus_relations(Some(a.uid), 1)?, expected);
    assert!(
        now.outgoing(a.uid, DOCUMENT_LINK_PREDICATE)?
            .contains(b.uid)
    );
    assert!(
        now.incoming(b.uid, DOCUMENT_LINK_PREDICATE)?
            .contains(a.uid)
    );
    assert!(
        now.traverse(b.uid, DOCUMENT_LINK_PREDICATE, 2, Direction::Reverse)?
            .contains(a.uid)
    );
    assert!(
        now.pattern_intersect(&Pattern::Predicate(DOCUMENT_LINK_PREDICATE.into()))?
            .contains(a.uid)
    );
    assert_eq!(
        now.corpus_edge_sources(a.uid, DOCUMENT_LINK_PREDICATE, b.uid)?,
        rel.sources
    );
    assert!(
        vault
            .snapshot_on(fork, None)?
            .document_links(None, None, 100)?
            .is_empty()
    );
    assert!(before.document_links(None, None, 100)?.is_empty());
    let (same, wrote) = vault.import_document_with_links(0, source(), &[], references())?;
    assert_eq!(same.uid, a.uid);
    assert!(!wrote);
    assert_eq!(vault.snapshot()?.revision(), b.revision);
    let pinned = vault
        .fork(0, "links live", "check branch isolation")?
        .branch_id;

    // A lower-level importer updating the bytes without declarations retires
    // old selectors, including any pending names; it must never leave stale edges.
    vault.import_document(0, input("guide/index.md", "reference withdrawn"))?;
    vault.flush()?;
    drop(before);
    drop(now);
    drop(vault);

    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    assert!(
        vault
            .snapshot()?
            .document_links(None, None, 100)?
            .is_empty()
    );
    assert_eq!(
        vault
            .snapshot_on(0, Some(b.revision))?
            .document_links(None, None, 100)?,
        expected
    );
    assert_eq!(
        vault
            .snapshot_on(pinned, None)?
            .document_links(None, None, 100)?,
        expected
    );
    Ok(())
}

#[test]
fn visible_alias_collisions_block_until_resolved_and_private_branches_are_isolated() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let (s, _) = vault.import_document_with_links(
        0,
        input("source", "see [[X]]"),
        &[],
        links(&[], vec![(alias("X"), 1)]),
    )?;
    let (t, _) = vault.import_document_with_links(
        0,
        input("a/X.md", "target"),
        &[],
        links(&["X"], vec![]),
    )?;
    let public = vault.snapshot()?.document_links(None, None, 5)?;
    assert_eq!(public.len(), 1);
    let scope = vault.register_scope("ops")?;
    let restricted = vault
        .fork_with_policy(
            0,
            "secret",
            "check branch isolation",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![scope],
            }),
        )?
        .branch_id;
    let full = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![scope],
    };
    let mut secret = input("b/X.md", "another target");
    secret.scope = scope;
    secret.ring = AccessRing::Secret;
    let (other, _) =
        vault.import_document_with_links(restricted, secret, &[], links(&["X"], vec![]))?;
    assert!(vault.snapshot_on(restricted, None).is_err());
    assert!(
        vault
            .snapshot_for(restricted, None, &full)?
            .document_links(None, None, 10)?
            .is_empty()
    );
    assert_eq!(vault.snapshot()?.document_links(None, None, 5)?, public);
    assert!(
        vault
            .snapshot()?
            .document_links(None, Some("b/X.md"), 1)?
            .is_empty()
    );
    assert!(
        vault
            .snapshot()?
            .incoming(other.uid, DOCUMENT_LINK_PREDICATE)?
            .is_empty()
    );
    vault.delete_node_on(restricted, other.uid)?;
    assert_eq!(
        vault
            .snapshot_for(restricted, None, &full)?
            .document_links(Some("source"), Some("a/X.md"), 1)?,
        public
    );

    // Replacing a target picks the active UID and never the obsolete UID.
    let (replacement, _) = vault.import_document_with_links(
        0,
        input("a/X.md", "new body"),
        &[],
        links(&["X"], vec![]),
    )?;
    assert!(
        vault
            .snapshot()?
            .incoming(t.uid, DOCUMENT_LINK_PREDICATE)?
            .is_empty()
    );
    assert!(
        vault
            .snapshot()?
            .incoming(replacement.uid, DOCUMENT_LINK_PREDICATE)?
            .contains(s.uid)
    );
    // Removing only the alias leaves the destination alive and no longer eligible.
    vault.import_document_with_links(0, input("a/X.md", "new body"), &[], Default::default())?;
    assert!(vault.snapshot()?.document_links(None, None, 10)?.is_empty());
    Ok(())
}

#[test]
fn merge_publishes_link_metadata_opt_in_revisions_and_rejects_stale_sync() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let (target, _) = vault.import_document(0, input("target", "initial"))?;
    let (original, _) = vault.import_document(0, input("source", "target"))?;
    let child = vault
        .fork(0, "derive links", "check branch isolation")?
        .branch_id;
    let (changed, wrote) = vault.import_document_if_with_links(
        child,
        input("source", "target"),
        Some(original.uid),
        links(&[], vec![(key("target"), 1)]),
    )?;
    assert!(wrote);
    assert!(matches!(
        vault.import_document_if_with_links(
            child,
            input("source", "target"),
            Some(original.uid),
            Default::default()
        ),
        Err(Error::MergeConflict(_))
    ));
    assert!(vault.snapshot()?.document_links(None, None, 10)?.is_empty());
    vault.merge(child)?;
    let view = vault.snapshot()?;
    let row = view
        .corpus_traverse(target.uid, None, 1, Direction::Reverse)?
        .pop()
        .unwrap();
    assert_eq!(row.subject_uid, changed.uid);
    assert_eq!(
        (row.sources[0].branch, row.sources[0].revision),
        (child, changed.revision)
    );
    let before = view.revision();
    assert!(
        vault
            .import_document_with_links(
                0,
                input("source", "bad\n"),
                &[],
                links(&[], vec![(key("target"), 2)])
            )
            .is_err()
    );
    assert_eq!(vault.snapshot()?.revision(), before);
    Ok(())
}

#[test]
fn pending_withdrawal_survives_late_arrival_and_concurrent_deletion_conflicts_on_merge()
-> Result<()> {
    for parent_deletes in [true, false] {
        let dir = tempfile::tempdir()?;
        let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
        let references = || links(&[], vec![(key("late"), 1)]);
        vault.import_document_with_links(0, input("source", "late"), &[], references())?;
        vault.import_document(0, input("source", "removed before arrival"))?;
        let (target, _) = vault.import_document(0, input("late", "destination"))?;
        assert!(
            vault
                .snapshot()?
                .document_links(None, Some("late"), 1)?
                .is_empty()
        );
        let child = vault
            .fork(0, "race", "endpoint retirement during publication")?
            .branch_id;
        let (edit, delete) = if parent_deletes {
            (child, 0)
        } else {
            (0, child)
        };
        vault.import_document_with_links(edit, input("source", "late again"), &[], references())?;
        vault.delete_node_on(delete, target.uid)?;
        let before = vault.snapshot()?.revision();
        assert!(matches!(vault.merge(child), Err(Error::MergeConflict(_))));
        assert_eq!(vault.snapshot()?.revision(), before);
    }
    Ok(())
}
