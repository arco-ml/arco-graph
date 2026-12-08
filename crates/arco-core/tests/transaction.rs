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
    assert!(written.iter().all(|(_, wrote)| *wrote));
    let revision = written[0].0.revision;
    assert!(revision > before);
    assert!(written.iter().all(|(doc, _)| doc.revision == revision));
    assert_eq!(vault.snapshot()?.revision(), revision);
    // The person and the project named by both tasks are one node each.
    let person = |doc: &arco_core::CorpusDocument| doc.claims[1].object_uid;
    let project = |doc: &arco_core::CorpusDocument| doc.claims[0].object_uid;
    assert_eq!(person(&written[0].0), person(&written[1].0));
    assert_eq!(project(&written[0].0), project(&written[1].0));
    assert_eq!(tasks_of(&vault, "Etzel")?, ["E-1", "E-2"]);

    // Each document reads back by key with the UID of its active version.
    let view = vault.snapshot()?;
    let current = view
        .corpus_document("plan/task/E-1")?
        .expect("active version");
    assert_eq!(current.uid, written[0].0.uid);
    assert!(view.corpus_document("plan/task/none")?.is_none());

    // Resubmitting the same documents writes nothing and creates no revision.
    let again = vault.transact(
        0,
        vec![
            expecting(task("E-1", "arco", "Etzel"), Expected::Version(current.uid)),
            DocumentWrite::new(task("E-2", "arco", "Etzel")),
        ],
    )?;
    assert!(again.iter().all(|(_, wrote)| !*wrote));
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
    assert_eq!(moved[0].0.revision, moved[1].0.revision);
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
        matches!(lost, Error::DocumentChanged { active, .. } if *active == Some(won[0][0].0.uid))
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
