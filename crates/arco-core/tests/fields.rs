//! Fields of a document, the index by value and `corpus_select` (P01 piece 3).

use std::collections::BTreeMap;

use arco_core::{
    Claim, Condition, CorpusInput, DocumentFields, DocumentWrite, Entity, Error, FieldValue,
    PersistMode, Result, Segment, Select, SelectGuard, SourceLocation, Vault, VaultOptions,
};
use arco_proto::{AccessRing, ReadContext};

fn entity(kind: &str, name: &str) -> Entity {
    Entity {
        kind: kind.into(),
        name: name.into(),
    }
}

fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.into())
}

/// A task of a project assigned to a person, with its state and priority as fields.
fn task(name: &str, project: &str, person: &str, state: &str, priority: i64) -> DocumentWrite {
    task_in(name, project, person, state, priority, AccessRing::Public)
}

fn task_in(
    name: &str,
    project: &str,
    person: &str,
    state: &str,
    priority: i64,
    ring: AccessRing,
) -> DocumentWrite {
    let body = format!("{name} in {project}, assigned to {person}");
    let claim = |predicate: &str, object: Entity| Claim {
        subject: entity("task", name),
        predicate: predicate.into(),
        object,
        segment: 0,
    };
    DocumentWrite {
        fields: Some(DocumentFields {
            subject: entity("task", name),
            fields: BTreeMap::from([
                ("stato".into(), text(state)),
                ("priorita".into(), FieldValue::Integer(priority)),
            ]),
        }),
        ..DocumentWrite::new(CorpusInput {
            key: format!("plan/{project}/task/{name}"),
            title: name.into(),
            original: body.as_bytes().into(),
            ring,
            scope: 0,
            segments: vec![Segment {
                location: SourceLocation::Lines { first: 1, last: 1 },
                text: body,
            }],
            claims: vec![
                claim("appartiene_a", entity("progetto", project)),
                claim("affidato_a", entity("persona", person)),
            ],
        })
    }
}

fn field(name: &str, value: FieldValue) -> Condition {
    Condition::Field {
        field: name.into(),
        equals: value,
    }
}

fn related_to(predicate: &str, kind: &str, name: &str) -> Condition {
    Condition::Related {
        related: predicate.into(),
        to: Some(entity(kind, name)),
        from: None,
    }
}

fn select(condition: Option<Condition>, after: Option<u64>, limit: usize) -> Select {
    Select {
        kind: "task".into(),
        condition,
        fields: None,
        after,
        limit,
    }
}

fn open_etzel() -> Condition {
    Condition::All {
        all: vec![
            field("stato", text("aperto")),
            related_to("affidato_a", "persona", "Etzel"),
            related_to("appartiene_a", "progetto", "arco-ken"),
        ],
    }
}

fn names(vault: &Vault, query: &Select) -> Result<Vec<String>> {
    Ok(vault
        .snapshot()?
        .corpus_select(query)?
        .rows
        .into_iter()
        .map(|row| row.name)
        .collect())
}

fn plan(vault: &Vault) -> Result<()> {
    vault.transact(
        0,
        vec![
            task("E-1", "arco-ken", "Etzel", "aperto", 1),
            task("E-2", "arco-ken", "Etzel", "fatto", 2),
            task("E-3", "arco-ken", "Ken", "aperto", 1),
            task("E-4", "arco-graph", "Etzel", "aperto", 3),
            task("E-5", "arco-ken", "Etzel", "aperto", 2),
        ],
    )?;
    Ok(())
}

#[test]
fn open_tasks_of_a_person_in_a_project_come_from_crossing_fields_and_relations() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    assert_eq!(vault.index_fields(&["stato".into()])?, 0);
    plan(&vault)?;
    let view = vault.snapshot()?;
    let page = view.corpus_select(&Select {
        fields: Some(vec!["stato".into()]),
        ..select(Some(open_etzel()), None, 10)
    })?;
    assert!(page.unindexed.is_empty());
    assert_eq!(page.next_after, None);
    let rows: Vec<_> = page.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(rows, ["E-1", "E-5"]);
    let source = &page.rows[0].sources[0];
    assert_eq!(source.key, "plan/arco-ken/task/E-1");
    assert_eq!(
        source.fields,
        BTreeMap::from([("stato".into(), text("aperto"))])
    );
    assert_eq!(page.rows[0].kind, "task");

    // Pages of one, with the cursor.
    let first = view.corpus_select(&select(Some(open_etzel()), None, 1))?;
    assert_eq!(first.rows.len(), 1);
    let next = first.next_after.expect("a second page");
    let second = view.corpus_select(&select(Some(open_etzel()), Some(next), 1))?;
    assert_eq!(second.rows[0].name, "E-5");
    assert_eq!(second.next_after, None);

    // any, not, and the whole kind.
    let any = Condition::Any {
        any: vec![
            field("priorita", FieldValue::Integer(3)),
            field("stato", text("fatto")),
        ],
    };
    assert_eq!(names(&vault, &select(Some(any), None, 10))?, ["E-2", "E-4"]);
    let not = Condition::Not {
        not: Box::new(field("stato", text("aperto"))),
    };
    assert_eq!(names(&vault, &select(Some(not), None, 10))?, ["E-2"]);
    assert_eq!(names(&vault, &select(None, None, 10))?.len(), 5);
    Ok(())
}

#[test]
fn a_changed_field_is_a_new_version_and_the_old_revision_still_answers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    vault.index_fields(&["stato".into()])?;
    plan(&vault)?;
    let before = vault.snapshot()?.revision();
    let same = vault.transact(0, vec![task("E-1", "arco-ken", "Etzel", "aperto", 1)])?;
    assert!(!same[0].written);
    let changed = vault.transact(0, vec![task("E-1", "arco-ken", "Etzel", "fatto", 1)])?;
    assert!(changed[0].written);
    assert_eq!(
        names(&vault, &select(Some(open_etzel()), None, 10))?,
        ["E-5"]
    );
    let old = vault.snapshot_for(0, Some(before), &ReadContext::default())?;
    let rows: Vec<_> = old
        .corpus_select(&select(Some(open_etzel()), None, 10))?
        .rows
        .into_iter()
        .map(|row| row.name)
        .collect();
    assert_eq!(rows, ["E-1", "E-5"]);
    let fields = vault
        .snapshot()?
        .document_fields(changed[0].document.uid)?
        .expect("fields");
    assert_eq!(fields.fields["stato"], text("fatto"));
    Ok(())
}

/// G8: the active versions read by one question are kept for the next ones of the same
/// revision. A write makes a new revision, so the next question at the head reads them again,
/// and a view of the old revision still gets its own.
#[test]
fn questions_after_a_write_see_it_and_the_old_revision_keeps_its_answer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    vault.index_fields(&["stato".into()])?;
    plan(&vault)?;
    let before = vault.snapshot()?.revision();
    let question = select(Some(open_etzel()), None, 10);
    assert_eq!(names(&vault, &question)?, ["E-1", "E-5"]);
    // The same question again, from the cache.
    assert_eq!(names(&vault, &question)?, ["E-1", "E-5"]);
    // E-1 is closed and E-6 opened: a new version of one document and a new document.
    vault.transact(
        0,
        vec![
            task("E-1", "arco-ken", "Etzel", "fatto", 1),
            task("E-6", "arco-ken", "Etzel", "aperto", 1),
        ],
    )?;
    assert_eq!(names(&vault, &question)?, ["E-5", "E-6"]);
    let old = vault.snapshot_for(0, Some(before), &ReadContext::default())?;
    let rows: Vec<_> = old
        .corpus_select(&question)?
        .rows
        .into_iter()
        .map(|row| row.name)
        .collect();
    assert_eq!(rows, ["E-1", "E-5"]);
    assert_eq!(names(&vault, &question)?, ["E-5", "E-6"]);
    // Pages of one question read at the same revision give the same rows as one page.
    let first = vault
        .snapshot()?
        .corpus_select(&select(Some(open_etzel()), None, 1))?;
    let next = first.next_after.expect("a second page");
    let second = vault
        .snapshot()?
        .corpus_select(&select(Some(open_etzel()), Some(next), 1))?;
    assert_eq!(
        [first.rows[0].name.as_str(), second.rows[0].name.as_str()],
        ["E-5", "E-6"]
    );
    Ok(())
}

#[test]
fn an_unindexed_field_gives_the_same_answer_and_the_index_is_built_later() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    plan(&vault)?;
    let slow = vault
        .snapshot()?
        .corpus_select(&select(Some(open_etzel()), None, 10))?;
    assert_eq!(slow.unindexed, ["stato"]);
    // Five tasks have a state: one row each.
    assert_eq!(vault.index_fields(&["stato".into()])?, 5);
    assert_eq!(vault.index_fields(&["stato".into()])?, 0);
    let fast = vault
        .snapshot()?
        .corpus_select(&select(Some(open_etzel()), None, 10))?;
    assert!(fast.unindexed.is_empty());
    let uids = |page: &arco_core::SelectPage| page.rows.iter().map(|r| r.uid).collect::<Vec<_>>();
    assert_eq!(uids(&slow), uids(&fast));

    let (values, indexed) = vault.snapshot()?.corpus_field_values("stato", None, 10)?;
    assert!(indexed);
    let counts: Vec<_> = values
        .iter()
        .map(|v| (v.value.clone(), v.entities))
        .collect();
    assert_eq!(counts, [(text("aperto"), 4), (text("fatto"), 1)]);
    let (values, indexed) = vault
        .snapshot()?
        .corpus_field_values("priorita", Some("task"), 10)?;
    assert!(!indexed);
    assert_eq!(values[0].value, FieldValue::Integer(1));
    assert!(
        vault
            .snapshot()?
            .corpus_field_values("priorita", None, 10)
            .is_err()
    );
    Ok(())
}

#[test]
fn hidden_documents_give_no_rows_and_other_kinds_are_left_out() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open_with_options(
        dir.path(),
        PersistMode::Buffer,
        VaultOptions {
            main_branch_ring: Some(AccessRing::Operational),
            ..VaultOptions::default()
        },
    )?;
    vault.index_fields(&["stato".into()])?;
    vault.transact(
        0,
        vec![
            task("E-1", "arco-ken", "Etzel", "aperto", 1),
            task_in(
                "E-9",
                "arco-ken",
                "Etzel",
                "aperto",
                1,
                AccessRing::Operational,
            ),
            DocumentWrite {
                fields: Some(DocumentFields {
                    subject: entity("progetto", "arco-ken"),
                    fields: BTreeMap::from([("stato".into(), text("aperto"))]),
                }),
                ..DocumentWrite::new(CorpusInput {
                    key: "plan/arco-ken".into(),
                    title: "arco-ken".into(),
                    original: b"project".to_vec(),
                    ring: AccessRing::Public,
                    scope: 0,
                    segments: vec![],
                    claims: vec![],
                })
            },
        ],
    )?;
    let open = Some(field("stato", text("aperto")));
    let staff = vault.snapshot_for(
        0,
        None,
        &ReadContext {
            max_ring: AccessRing::Operational,
            ..ReadContext::default()
        },
    )?;
    let rows: Vec<_> = staff
        .corpus_select(&select(open.clone(), None, 10))?
        .rows
        .into_iter()
        .map(|row| row.name)
        .collect();
    assert_eq!(rows, ["E-1", "E-9"]);
    let public = vault.snapshot_for(
        0,
        None,
        &ReadContext {
            max_ring: AccessRing::Public,
            ..ReadContext::default()
        },
    )?;
    let rows: Vec<_> = public
        .corpus_select(&select(open, None, 10))?
        .rows
        .into_iter()
        .map(|row| row.name)
        .collect();
    assert_eq!(rows, ["E-1"]);
    let (values, _) = public.corpus_field_values("stato", None, 10)?;
    // E-1 and the project: E-9 is hidden.
    assert_eq!(values[0].entities, 2);
    Ok(())
}

#[test]
fn a_purge_removes_the_fields_and_a_numbered_document_gets_its_number_as_a_field() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    vault.index_fields(&["stato".into(), "numero".into()])?;
    plan(&vault)?;
    vault.purge_document("plan/arco-ken/task/E-1")?;
    assert_eq!(
        names(&vault, &select(Some(open_etzel()), None, 10))?,
        ["E-5"]
    );
    assert_eq!(
        names(&vault, &select(None, None, 10))?,
        ["E-2", "E-3", "E-4", "E-5"]
    );

    let row = DocumentWrite {
        sequence: Some("registro".into()),
        fields: Some(DocumentFields {
            subject: entity("riga", "registro {n}"),
            fields: BTreeMap::from([
                ("numero".into(), text("{n}")),
                ("testo".into(), text("riga {n} del registro")),
            ]),
        }),
        ..DocumentWrite::new(CorpusInput {
            key: "plan/registro/{n}".into(),
            title: "riga {n}".into(),
            original: b"row".to_vec(),
            ring: AccessRing::Public,
            scope: 0,
            segments: vec![],
            claims: vec![],
        })
    };
    let written = vault.transact(0, vec![row])?;
    let fields = vault
        .snapshot()?
        .document_fields(written[0].document.uid)?
        .expect("fields");
    assert_eq!(fields.fields["numero"], FieldValue::Integer(1));
    assert_eq!(fields.fields["testo"], text("riga 1 del registro"));
    let page = vault.snapshot()?.corpus_select(&Select {
        kind: "riga".into(),
        ..select(Some(field("numero", FieldValue::Integer(1))), None, 10)
    })?;
    assert_eq!(page.rows.len(), 1);
    Ok(())
}

#[test]
fn fields_written_in_a_branch_reach_main_with_the_merge() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    vault.index_fields(&["stato".into()])?;
    plan(&vault)?;
    let branch = vault.fork(0, "chiusura", "close E-1")?.branch_id;
    vault.transact(branch, vec![task("E-1", "arco-ken", "Etzel", "fatto", 1)])?;
    assert_eq!(
        names(&vault, &select(Some(open_etzel()), None, 10))?,
        ["E-1", "E-5"]
    );
    let child = vault.snapshot_for(branch, None, &ReadContext::default())?;
    let rows: Vec<_> = child
        .corpus_select(&select(Some(open_etzel()), None, 10))?
        .rows
        .into_iter()
        .map(|row| row.name)
        .collect();
    assert_eq!(rows, ["E-5"]);
    drop(child);
    vault.merge(branch)?;
    assert_eq!(
        names(&vault, &select(Some(open_etzel()), None, 10))?,
        ["E-5"]
    );
    Ok(())
}

#[test]
fn invalid_fields_and_conditions_are_refused() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let mut bad = task("E-1", "arco-ken", "Etzel", "aperto", 1);
    bad.fields
        .as_mut()
        .expect("fields")
        .fields
        .insert(" ".into(), FieldValue::Null);
    assert!(vault.transact(0, vec![bad]).is_err());
    let mut bad = task("E-1", "arco-ken", "Etzel", "aperto", 1);
    bad.fields.as_mut().expect("fields").subject = entity("task", " ");
    assert!(vault.transact(0, vec![bad]).is_err());
    assert_eq!(vault.snapshot()?.corpus_documents()?.len(), 0);
    let both = Condition::Related {
        related: "affidato_a".into(),
        to: Some(entity("persona", "Etzel")),
        from: Some(entity("persona", "Ken")),
    };
    assert!(
        vault
            .snapshot()?
            .corpus_select(&select(Some(both), None, 10))
            .is_err()
    );
    assert!(
        vault
            .snapshot()?
            .corpus_select(&Select {
                kind: " ".into(),
                ..select(None, None, 10)
            })
            .is_err()
    );
    Ok(())
}

#[test]
fn conditions_read_from_json() {
    let condition: Condition = serde_json::from_str(
        r#"{"all":[{"field":"stato","equals":"aperto"},{"related":"affidato_a","to":{"kind":"persona","name":"Etzel"}},{"not":{"field":"priorita","equals":3}}]}"#,
    )
    .expect("condition");
    assert!(matches!(condition, Condition::All { ref all } if all.len() == 3));
    assert!(serde_json::from_str::<Condition>(r#"{"field":"stato","equal":"aperto"}"#).is_err());
    assert!(serde_json::from_str::<FieldValue>("2.5").is_err());
}

/// G11: the select guard of "Etzel's open tasks in arco-ken", read at `revision`.
fn open_etzel_guard(revision: u64) -> SelectGuard {
    SelectGuard {
        kind: "task".into(),
        condition: Some(open_etzel()),
        revision,
    }
}

/// A write of the closing gesture: the guard decides, the document itself does not matter.
fn closing() -> DocumentWrite {
    task("E-100", "arco-graph", "Ken", "fatto", 1)
}

fn guarded(vault: &Vault, guard: SelectGuard, reader: Option<&ReadContext>) -> Result<()> {
    vault
        .transact_with_selections_for(0, reader, Vec::new(), vec![guard], vec![closing()])
        .map(|_| ())
}

fn changed(result: Result<()>) -> (String, u64, u64) {
    match result {
        Err(Error::SelectionChanged {
            key, entered, left, ..
        }) => (key, entered, left),
        other => panic!("expected a selection conflict, got {other:?}"),
    }
}

#[test]
fn a_select_guard_sees_entities_that_enter_or_leave_and_nothing_else() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    vault.index_fields(&["stato".into()])?;
    plan(&vault)?;
    let read = vault.snapshot()?.revision();

    // Nothing changed in the selection: the transaction passes, even with other writes between.
    vault.transact(0, vec![task("E-3", "arco-ken", "Ken", "fatto", 1)])?;
    // A field outside the condition changes: same set, no conflict.
    vault.transact(0, vec![task("E-1", "arco-ken", "Etzel", "aperto", 9)])?;
    guarded(
        &vault,
        open_etzel_guard(read),
        Some(&ReadContext::default()),
    )?;

    // A task enters after the read: the phantom.
    let read = vault.snapshot()?.revision();
    vault.transact(0, vec![task("E-6", "arco-ken", "Etzel", "aperto", 1)])?;
    let before = vault.snapshot()?.revision();
    let (key, entered, left) = changed(guarded(
        &vault,
        open_etzel_guard(read),
        Some(&ReadContext::default()),
    ));
    assert_eq!((key.as_str(), entered, left), ("select:task", 1, 0));
    assert_eq!(
        vault.snapshot()?.revision(),
        before,
        "a failed guard writes nothing"
    );
    let text = guarded(
        &vault,
        open_etzel_guard(read),
        Some(&ReadContext::default()),
    )
    .unwrap_err()
    .to_string();
    assert_eq!(
        text,
        "document select:task changed: active version is absent"
    );

    // A task leaves the selection because its state changes.
    let read = vault.snapshot()?.revision();
    vault.transact(0, vec![task("E-5", "arco-ken", "Etzel", "fatto", 2)])?;
    assert_eq!(
        changed(guarded(
            &vault,
            open_etzel_guard(read),
            Some(&ReadContext::default())
        )),
        ("select:task".into(), 0, 1)
    );

    // One enters and one leaves: same size, different set.
    let read = vault.snapshot()?.revision();
    vault.transact(
        0,
        vec![
            task("E-6", "arco-ken", "Etzel", "fatto", 1),
            task("E-7", "arco-ken", "Etzel", "aperto", 1),
        ],
    )?;
    assert_eq!(
        changed(guarded(
            &vault,
            open_etzel_guard(read),
            Some(&ReadContext::default())
        )),
        ("select:task".into(), 1, 1)
    );
    Ok(())
}

#[test]
fn a_select_guard_counts_only_what_the_writer_sees_and_refuses_a_future_revision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open_with_options(
        dir.path(),
        PersistMode::Buffer,
        VaultOptions {
            main_branch_ring: Some(AccessRing::Operational),
            ..VaultOptions::default()
        },
    )?;
    vault.index_fields(&["stato".into()])?;
    plan(&vault)?;
    let public = ReadContext {
        max_ring: AccessRing::Public,
        ..ReadContext::default()
    };
    let read = vault.snapshot()?.revision();
    // An Operational task enters: a Public writer does not see it, so its set is the same.
    vault.transact(
        0,
        vec![task_in(
            "E-8",
            "arco-ken",
            "Etzel",
            "aperto",
            1,
            AccessRing::Operational,
        )],
    )?;
    guarded(&vault, open_etzel_guard(read), Some(&public))?;
    // A writer who sees Operational sees it enter.
    let operational = ReadContext {
        max_ring: AccessRing::Operational,
        ..ReadContext::default()
    };
    let read = read + 1;
    vault.transact(
        0,
        vec![task_in(
            "E-9",
            "arco-ken",
            "Etzel",
            "aperto",
            1,
            AccessRing::Operational,
        )],
    )?;
    assert_eq!(
        changed(guarded(&vault, open_etzel_guard(read), Some(&operational))),
        ("select:task".into(), 1, 0)
    );

    let head = vault.snapshot()?.revision();
    match guarded(&vault, open_etzel_guard(head + 5), Some(&public)) {
        Err(Error::Invalid(message)) => assert!(message.contains("after the head"), "{message}"),
        other => panic!("expected a refusal, got {other:?}"),
    }
    match guarded(&vault, open_etzel_guard(head), None) {
        Err(Error::Invalid(message)) => assert!(message.contains("read context"), "{message}"),
        other => panic!("expected a refusal, got {other:?}"),
    }
    Ok(())
}
