//! K3: the project of a vault. Set once by management; changing it needs `replace` and writes a
//! numbered register line in the same transaction; the keys under `arco-graph/` stay the vault's.

use arco_core::{CorpusInput, DocumentWrite, Error, PersistMode, ProjectChange, Result, Vault};
use arco_proto::AccessRing;

fn note(key: &str) -> DocumentWrite {
    DocumentWrite::new(CorpusInput {
        key: key.into(),
        title: key.into(),
        original: key.as_bytes().into(),
        ring: AccessRing::Public,
        scope: 0,
        segments: vec![],
        claims: vec![],
    })
}

fn invalid<T: std::fmt::Debug>(result: Result<T>, text: &str) {
    match result {
        Err(Error::Invalid(message)) => assert!(message.contains(text), "{message}"),
        other => panic!("expected «{text}», got {other:?}"),
    }
}

#[test]
fn a_project_is_set_once_and_changed_only_with_replace_and_a_register_line() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    assert_eq!(vault.project()?, None);
    invalid(
        vault.set_project("Arco Graph", false, "agente"),
        "lowercase",
    );

    let first = vault.set_project("arco-graph", false, "agente")?;
    assert_eq!(
        first,
        ProjectChange {
            project: "arco-graph".into(),
            previous: None,
            changed: true,
            register: Some(1),
        }
    );
    assert_eq!(vault.project()?.as_deref(), Some("arco-graph"));
    let head = vault.snapshot()?.revision();

    // The same project again writes nothing.
    assert!(!vault.set_project("arco-graph", false, "agente")?.changed);
    // Another one needs replace, and nothing is written without it.
    invalid(
        vault.set_project("arco-ken", false, "agente"),
        "needs replace",
    );
    assert_eq!(vault.snapshot()?.revision(), head);

    let second = vault.set_project("arco-ken", true, "gestione")?;
    assert_eq!(
        (second.previous.as_deref(), second.register),
        (Some("arco-graph"), Some(2))
    );
    assert_eq!(vault.project()?.as_deref(), Some("arco-ken"));
    let snapshot = vault.snapshot()?;
    let line = snapshot
        .corpus_document("arco-graph/registro/2")?
        .expect("the register line");
    assert_eq!(
        snapshot.revision(),
        head + 1,
        "project and register in one revision"
    );
    let text = String::from_utf8(snapshot.original(line.uid)?.unwrap()).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).unwrap(),
        serde_json::json!({"da":"arco-graph","a":"arco-ken","sessione":"gestione"})
    );
    Ok(())
}

#[test]
fn the_keys_under_arco_graph_are_kept_by_the_vault() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    for key in [
        "arco-graph/progetto",
        "arco-graph/registro/9",
        "arco-graph/altro",
    ] {
        invalid(vault.transact(0, vec![note(key)]), "kept by the vault");
        invalid(
            vault.transact_with_selections_for(0, None, vec![], vec![], vec![note(key)]),
            "kept by the vault",
        );
        invalid(
            vault.transact_with_selections_and_links_for(
                0,
                None,
                vec![],
                vec![],
                vec![note(key)],
                |_, _| Ok(None),
            ),
            "kept by the vault",
        );
    }
    assert_eq!(vault.project()?, None);
    // Other keys, also with arco-graph elsewhere in them, are written as before.
    vault.transact(0, vec![note("plan/arco-graph/x"), note("arco-graphd/nota")])?;
    Ok(())
}
