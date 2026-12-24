use arco_core::{
    Claim, CorpusInput, DocumentWrite, Entity, Error, Expected, PersistMode, Result, Segment,
    SourceLocation, Vault, VaultOptions,
};
use arco_proto::{AccessRing, Direction, ReadContext};

fn entity(kind: &str, name: &str) -> Entity {
    Entity {
        kind: kind.into(),
        name: name.into(),
    }
}

/// A task document: the task belongs to a project and is assigned to a person.
fn task(name: &str, project: &str, person: &str) -> CorpusInput {
    let text = format!("{name} in {project}, assigned to {person}");
    let claim = |predicate: &str, object: Entity| Claim {
        subject: entity("task", name),
        predicate: predicate.into(),
        object,
        segment: 0,
    };
    CorpusInput {
        key: format!("plan/task/{name}"),
        title: name.into(),
        original: text.as_bytes().into(),
        ring: AccessRing::Public,
        scope: 0,
        segments: vec![Segment {
            location: SourceLocation::Lines { first: 1, last: 1 },
            text,
        }],
        claims: vec![
            claim("belongs_to", entity("project", project)),
            claim("assigned_to", entity("person", person)),
        ],
    }
}

fn note(key: &str, body: &str) -> CorpusInput {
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

fn expecting(input: CorpusInput, expected: Expected) -> DocumentWrite {
    DocumentWrite {
        expected: Some(expected),
        ..DocumentWrite::new(input)
    }
}

fn tasks_of(vault: &Vault, person: &str) -> Result<Vec<String>> {
    let relations = vault.snapshot()?.corpus_entity_relations(
        &entity("person", person),
        Some("assigned_to"),
        Direction::Reverse,
        100,
    )?;
    Ok(relations
        .relations
        .into_iter()
        .map(|relation| relation.subject.name)
        .collect())
}

#[test]
fn a_transaction_writes_every_document_in_one_revision_and_shares_new_entities() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let before = vault.snapshot()?.revision();
    let written = vault.transact(
        0,
        vec![
            expecting(task("E-1", "arco", "Etzel"), Expected::Absent),
            expecting(task("E-2", "arco", "Etzel"), Expected::Absent),
            DocumentWrite::new(note("plan/log/1", "E-1 and E-2 created")),
        ],
    )?;
    assert_eq!(written.len(), 3);
    assert!(written.iter().all(|item| item.written));
    let revision = written[0].document.revision;
    assert!(revision > before);
    assert!(
        written
            .iter()
            .all(|item| item.document.revision == revision)
    );
    assert_eq!(vault.snapshot()?.revision(), revision);
    // The person and the project named by both tasks are one node each.
    let person = |doc: &arco_core::CorpusDocument| doc.claims[1].object_uid;
    let project = |doc: &arco_core::CorpusDocument| doc.claims[0].object_uid;
    assert_eq!(person(&written[0].document), person(&written[1].document));
    assert_eq!(project(&written[0].document), project(&written[1].document));
    assert_eq!(tasks_of(&vault, "Etzel")?, ["E-1", "E-2"]);

    // Each document reads back by key with the UID of its active version.
    let view = vault.snapshot()?;
    let current = view
        .corpus_document("plan/task/E-1")?
        .expect("active version");
    assert_eq!(current.uid, written[0].document.uid);
    assert!(view.corpus_document("plan/task/none")?.is_none());

    // Resubmitting the same documents writes nothing and creates no revision.
    let again = vault.transact(
        0,
        vec![
            expecting(task("E-1", "arco", "Etzel"), Expected::Version(current.uid)),
            DocumentWrite::new(task("E-2", "arco", "Etzel")),
        ],
    )?;
    assert!(again.iter().all(|item| !item.written));
    assert_eq!(vault.snapshot()?.revision(), revision);
    Ok(())
}

#[test]
fn a_move_that_fails_halfway_leaves_nothing_and_names_the_changed_document() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let (first, _) = vault.import_document(0, task("E-1", "arco", "Etzel"))?;
    let (log, _) = vault.import_document(0, note("plan/log/1", "created"))?;
    let revision = vault.snapshot()?.revision();

    // Move E-1 to Ken and write the log row, but the log row expects a stale version.
    let stale = log.uid + 1000;
    let error = vault
        .transact(
            0,
            vec![
                expecting(task("E-1", "arco", "Ken"), Expected::Version(first.uid)),
                expecting(note("plan/log/1", "moved"), Expected::Version(stale)),
            ],
        )
        .unwrap_err();
    assert!(matches!(&error, Error::DocumentChanged { key, active }
        if key == "plan/log/1" && *active == Some(log.uid)));
    assert_eq!(
        error.to_string(),
        format!("document plan/log/1 changed: active version is {}", log.uid)
    );
    assert_eq!(vault.snapshot()?.revision(), revision);
    assert_eq!(tasks_of(&vault, "Etzel")?, ["E-1"]);
    assert!(tasks_of(&vault, "Ken")?.is_empty());

    // A key that must be absent but exists names the version that is there.
    let error = vault
        .transact(
            0,
            vec![expecting(note("plan/log/1", "x"), Expected::Absent)],
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("document plan/log/1 changed: active version is {}", log.uid)
    );
    // A version expected for a key that is not there.
    let error = vault
        .transact(
            0,
            vec![expecting(note("plan/log/2", "x"), Expected::Version(7))],
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "document plan/log/2 changed: active version is absent"
    );

    // With the right versions the move and the log row land together.
    let moved = vault.transact(
        0,
        vec![
            expecting(task("E-1", "arco", "Ken"), Expected::Version(first.uid)),
            expecting(note("plan/log/1", "moved"), Expected::Version(log.uid)),
        ],
    )?;
    assert_eq!(moved[0].document.revision, moved[1].document.revision);
    assert!(tasks_of(&vault, "Etzel")?.is_empty());
    assert_eq!(tasks_of(&vault, "Ken")?, ["E-1"]);

    // The version read before the move still reads at its revision.
    let old = vault.snapshot_for(0, Some(revision), &ReadContext::default())?;
    assert_eq!(
        old.corpus_document("plan/task/E-1")?.map(|doc| doc.uid),
        Some(first.uid)
    );
    Ok(())
}

#[test]
fn two_writers_with_the_same_expected_version_one_wins() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let (first, _) = vault.import_document(0, task("E-1", "arco", "Etzel"))?;
    let results = std::thread::scope(|scope| {
        let writers: Vec<_> = ["Ken", "Plan"]
            .into_iter()
            .map(|person| {
                let vault = &vault;
                scope.spawn(move || {
                    vault.transact(
                        0,
                        vec![expecting(
                            task("E-1", "arco", person),
                            Expected::Version(first.uid),
                        )],
                    )
                })
            })
            .collect();
        writers
            .into_iter()
            .map(|writer| writer.join().expect("writer thread"))
            .collect::<Vec<_>>()
    });
    let won: Vec<_> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
    assert_eq!(won.len(), 1);
    let lost = results
        .iter()
        .find_map(|r| r.as_ref().err())
        .expect("one conflict");
    assert!(
        matches!(lost, Error::DocumentChanged { active, .. } if *active == Some(won[0][0].document.uid))
    );
    Ok(())
}

#[test]
fn invalid_transactions_are_refused_before_writing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let revision = vault.snapshot()?.revision();
    assert!(matches!(vault.transact(0, vec![]), Err(Error::Invalid(_))));
    let twice = vault.transact(
        0,
        vec![
            DocumentWrite::new(note("plan/a", "1")),
            DocumentWrite::new(note("plan/a", "2")),
        ],
    );
    assert!(matches!(twice, Err(Error::Invalid(message)) if message.contains("twice")));
    let invalid = vault.transact(
        0,
        vec![
            DocumentWrite::new(note("plan/b", "1")),
            DocumentWrite::new(note(" ", "2")),
        ],
    );
    assert!(matches!(invalid, Err(Error::Invalid(_))));
    assert_eq!(vault.snapshot()?.revision(), revision);
    assert!(vault.snapshot()?.corpus_document("plan/b")?.is_none());
    Ok(())
}

#[test]
fn a_document_another_context_cannot_see_reads_as_absent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let options = VaultOptions {
        main_branch_ring: Some(AccessRing::Operational),
        ..VaultOptions::default()
    };
    let vault = Vault::open_with_options(dir.path(), PersistMode::Buffer, options)?;
    let mut hidden = note("plan/secret", "operational");
    hidden.ring = AccessRing::Operational;
    vault.transact(0, vec![expecting(hidden, Expected::Absent)])?;
    let public = vault.snapshot_for(
        0,
        None,
        &ReadContext {
            max_ring: AccessRing::Public,
            allowed_scopes: vec![],
        },
    )?;
    assert!(public.corpus_document("plan/secret")?.is_none());
    let staff = vault.snapshot_for(
        0,
        None,
        &ReadContext {
            max_ring: AccessRing::Operational,
            allowed_scopes: vec![],
        },
    )?;
    assert!(staff.corpus_document("plan/secret")?.is_some());
    Ok(())
}

fn numbered(body: &str) -> DocumentWrite {
    DocumentWrite {
        sequence: Some("log/arco".into()),
        ..DocumentWrite::new(note("plan/log/{n}", body))
    }
}

/// Numbers with their keys, and the cursor of the next page.
type Page = (Vec<(u64, String)>, Option<u64>);

fn page(vault: &Vault, after: u64, limit: usize) -> Result<Page> {
    let page = vault
        .snapshot()?
        .corpus_sequence("log/arco", after, limit)?;
    Ok((
        page.documents
            .into_iter()
            .map(|(number, document)| (number, document.key))
            .collect(),
        page.next_after,
    ))
}

#[test]
fn a_sequence_numbers_new_documents_without_gaps_and_reads_after_a_number() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    // Two numbers in one transaction, in the order of the operations.
    let first = vault.transact(
        0,
        vec![
            numbered("created E-1"),
            DocumentWrite::new(task("E-1", "arco", "Etzel")),
            numbered("assigned E-1"),
        ],
    )?;
    assert_eq!(first[0].number, Some(("log/arco".into(), 1)));
    assert_eq!(first[0].document.key, "plan/log/1");
    assert_eq!(first[1].number, None);
    assert_eq!(first[2].document.key, "plan/log/2");

    // A refused transaction does not move the counter.
    let refused = vault.transact(
        0,
        vec![
            numbered("lost"),
            expecting(task("E-1", "arco", "Ken"), Expected::Absent),
        ],
    );
    assert!(matches!(refused, Err(Error::DocumentChanged { .. })));
    let next = vault.transact(0, vec![numbered("moved E-1")])?;
    assert_eq!(next[0].number, Some(("log/arco".into(), 3)));

    // Read after a number, in pages.
    assert_eq!(
        page(&vault, 0, 2)?,
        (
            vec![(1, "plan/log/1".into()), (2, "plan/log/2".into())],
            Some(2)
        )
    );
    assert_eq!(page(&vault, 2, 2)?, (vec![(3, "plan/log/3".into())], None));
    assert_eq!(page(&vault, 3, 2)?, (vec![], None));
    // At an older revision only the numbers given by then.
    let old = vault.snapshot_for(0, Some(first[0].document.revision), &ReadContext::default())?;
    assert_eq!(old.corpus_sequence("log/arco", 0, 10)?.documents.len(), 2);

    // A purged document leaves its number used and unreadable.
    vault.purge_document("plan/log/2")?;
    assert_eq!(
        page(&vault, 0, 10)?,
        (
            vec![(1, "plan/log/1".into()), (3, "plan/log/3".into())],
            None
        )
    );
    let after_purge = vault.transact(0, vec![numbered("again")])?;
    assert_eq!(after_purge[0].number, Some(("log/arco".into(), 4)));
    Ok(())
}

#[test]
fn failed_final_key_link_derivation_writes_nothing_and_consumes_no_numbers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let before = vault.snapshot()?.revision();
    let mut keys = Vec::new();
    let refused = vault.transact_with_selections_and_links_for(
        0,
        None,
        vec![],
        vec![],
        vec![numbered("first"), numbered("second")],
        |index, input| {
            keys.push(input.key.clone());
            if index == 1 {
                Err(Error::Invalid("link derivation failed"))
            } else {
                Ok(Some(arco_core::DocumentLinkInput::default()))
            }
        },
    );
    assert!(matches!(
        refused,
        Err(Error::Invalid("link derivation failed"))
    ));
    assert_eq!(keys, ["plan/log/1", "plan/log/2"]);
    assert_eq!(vault.snapshot()?.revision(), before);
    assert_eq!(page(&vault, 0, 10)?, (vec![], None));
    let next = vault.transact(0, vec![numbered("retry")])?;
    assert_eq!(next[0].number, Some(("log/arco".into(), 1)));
    Ok(())
}

#[test]
fn numbered_documents_are_refused_off_main_with_a_version_or_without_a_placeholder() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let branch = vault.fork(0, "work", "try a sequence")?.branch_id;
    let error = vault.transact(branch, vec![numbered("x")]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "invalid batch: sequences are only on the main branch"
    );
    let no_placeholder = DocumentWrite {
        sequence: Some("log/arco".into()),
        ..DocumentWrite::new(note("plan/log/fixed", "x"))
    };
    assert!(vault.transact(0, vec![no_placeholder]).is_err());
    let with_version = DocumentWrite {
        expected: Some(Expected::Version(1)),
        ..numbered("x")
    };
    assert!(vault.transact(0, vec![with_version]).is_err());
    let unnamed = DocumentWrite {
        sequence: Some(" ".into()),
        ..numbered("x")
    };
    assert!(vault.transact(0, vec![unnamed]).is_err());
    assert_eq!(page(&vault, 0, 10)?, (vec![], None));
    Ok(())
}

#[test]
fn a_sequence_restored_in_a_branch_merges_into_main_and_continues() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let branch = vault.fork(0, "restore", "restore a log")?.branch_id;
    for n in [1, 3] {
        vault.import_document(branch, note(&format!("plan/log/{n}"), "restored"))?;
    }
    let entries = [(1, "plan/log/1".to_owned()), (3, "plan/log/3".to_owned())];
    assert!(
        vault
            .restore_sequence(branch, "log/arco", 2, &entries)
            .is_err()
    );
    vault.restore_sequence(branch, "log/arco", 3, &entries)?;
    vault.merge(branch)?;
    assert_eq!(
        page(&vault, 0, 10)?,
        (
            vec![(1, "plan/log/1".into()), (3, "plan/log/3".into())],
            None
        )
    );
    let next = vault.transact(0, vec![numbered("after restore")])?;
    assert_eq!(next[0].number, Some(("log/arco".into(), 4)));
    assert_eq!(vault.snapshot()?.sequence_names()?, ["log/arco"]);
    Ok(())
}

#[test]
fn a_page_of_a_branch_stops_at_its_fork_and_skips_removed_numbers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let write = |branch: u64, from: &str| -> Result<()> {
        vault.transact(
            branch,
            vec![DocumentWrite {
                sequence: Some("log/arco".into()),
                ..DocumentWrite::new(note(&format!("plan/log/{{n}}-{from}"), from))
            }],
        )?;
        Ok(())
    };
    for _ in 0..3 {
        write(0, "root")?;
    }
    let branch = vault.fork(0, "side", "trial")?.branch_id;
    // Sequences are written on main only: the branch reads them up to its fork.
    for _ in 0..2 {
        write(0, "main")?;
    }
    vault.purge_document("plan/log/2-root")?;

    let keys = |branch: u64, after: u64, limit: usize| -> Result<(Vec<String>, Option<u64>)> {
        let page = vault
            .snapshot_for(branch, None, &ReadContext::default())?
            .corpus_sequence("log/arco", after, limit)?;
        Ok((
            page.documents.into_iter().map(|(_, d)| d.key).collect(),
            page.next_after,
        ))
    };
    let side = vec!["plan/log/1-root", "plan/log/3-root"];
    let main = [&side[..], &["plan/log/4-main", "plan/log/5-main"]].concat();
    for (branch, all) in [(branch, side), (0, main)] {
        for limit in 1..=all.len() + 1 {
            let (mut read, mut after) = (Vec::new(), Some(0));
            while let Some(from) = after {
                let (page, next) = keys(branch, from, limit)?;
                assert!(page.len() <= limit);
                read.extend(page);
                after = next;
            }
            assert_eq!(read, all, "branch {branch}, limit {limit}");
        }
    }
    assert_eq!(keys(branch, u64::MAX, 3)?, (vec![], None));
    Ok(())
}
