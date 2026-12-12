//! G1 of the plan-in-graph micro-plan: read guards. A transaction names documents it read
//! without writing them, with the active version it read; the writer checks them in the same
//! turn, so a decision taken on a document that changed meanwhile is refused (write skew).
use arco_core::{
    CorpusInput, DocumentWrite, Error, Expected, Guard, PersistMode, Vault, VaultOptions,
};
use arco_proto::{AccessRing, ReadContext};

const MAIN: u64 = 0;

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

fn write(key: &str, body: &str, expected: Expected) -> DocumentWrite {
    DocumentWrite {
        expected: Some(expected),
        ..DocumentWrite::new(note(key, body))
    }
}

fn guard(key: &str, expected: Expected) -> Guard {
    Guard {
        key: key.into(),
        expected,
    }
}

fn active(vault: &Vault, key: &str) -> Option<u64> {
    vault
        .snapshot()
        .unwrap()
        .corpus_document(key)
        .unwrap()
        .map(|doc| doc.uid)
}

#[test]
fn a_child_accepted_on_a_parent_closed_meanwhile_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let parent = vault
        .transact(
            MAIN,
            vec![write("plan/storia/P", "aperta", Expected::Absent)],
        )
        .unwrap()[0]
        .document
        .uid;

    // Two agents read the open parent at the same version.
    // The first closes it.
    vault
        .transact(
            MAIN,
            vec![write("plan/storia/P", "chiusa", Expected::Version(parent))],
        )
        .unwrap();
    let closed = active(&vault, "plan/storia/P").unwrap();
    let revision = vault.snapshot().unwrap().revision();

    // The second accepts a child, guarded on the parent it read open.
    let refused = vault.transact_guarded(
        MAIN,
        vec![guard("plan/storia/P", Expected::Version(parent))],
        vec![write("plan/compito/C", "accettato", Expected::Absent)],
    );
    match refused {
        Err(Error::DocumentChanged { key, active }) => {
            assert_eq!(key, "plan/storia/P");
            assert_eq!(active, Some(closed));
        }
        other => panic!("expected DocumentChanged, got {other:?}"),
    }
    assert_eq!(
        vault.snapshot().unwrap().revision(),
        revision,
        "nothing written"
    );
    assert_eq!(active(&vault, "plan/compito/C"), None);
}

#[test]
fn a_guard_that_holds_lets_the_writes_through_and_is_not_written() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let parent = vault
        .transact(
            MAIN,
            vec![write("plan/storia/P", "aperta", Expected::Absent)],
        )
        .unwrap()[0]
        .document
        .uid;
    let written = vault
        .transact_guarded(
            MAIN,
            vec![
                guard("plan/storia/P", Expected::Version(parent)),
                guard("plan/regola/assente", Expected::Absent),
            ],
            vec![write("plan/compito/C", "accettato", Expected::Absent)],
        )
        .unwrap();
    assert_eq!(written.len(), 1, "a guard gives no written document");
    assert_eq!(written[0].document.key, "plan/compito/C");
    assert_eq!(
        active(&vault, "plan/storia/P"),
        Some(parent),
        "the guarded document is unchanged"
    );
    assert!(active(&vault, "plan/compito/C").is_some());
}

#[test]
fn absent_guards_refuse_a_document_that_appeared() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let rule = vault
        .transact(MAIN, vec![write("plan/regola/R", "c'è", Expected::Absent)])
        .unwrap()[0]
        .document
        .uid;
    let refused = vault.transact_guarded(
        MAIN,
        vec![guard("plan/regola/R", Expected::Absent)],
        vec![write("plan/compito/C", "x", Expected::Absent)],
    );
    match refused {
        Err(Error::DocumentChanged { active, .. }) => assert_eq!(active, Some(rule)),
        other => panic!("expected DocumentChanged, got {other:?}"),
    }
}

#[test]
fn a_guard_is_checked_even_when_the_writes_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let parent = vault
        .transact(
            MAIN,
            vec![write("plan/storia/P", "aperta", Expected::Absent)],
        )
        .unwrap()[0]
        .document
        .uid;
    let child = vault
        .transact(MAIN, vec![write("plan/compito/C", "x", Expected::Absent)])
        .unwrap()[0]
        .document
        .uid;
    vault
        .transact(
            MAIN,
            vec![write("plan/storia/P", "chiusa", Expected::Version(parent))],
        )
        .unwrap();
    // Rewriting the child identical would write nothing, but the guard still fails.
    let refused = vault.transact_guarded(
        MAIN,
        vec![guard("plan/storia/P", Expected::Version(parent))],
        vec![write("plan/compito/C", "x", Expected::Version(child))],
    );
    assert!(
        matches!(refused, Err(Error::DocumentChanged { .. })),
        "{refused:?}"
    );
}

#[test]
fn guards_and_writes_share_the_transaction_limit_and_a_guard_is_named_once() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let twice = vault.transact_guarded(
        MAIN,
        vec![
            guard("plan/storia/P", Expected::Absent),
            guard("plan/storia/P", Expected::Absent),
        ],
        vec![write("plan/compito/C", "x", Expected::Absent)],
    );
    assert!(matches!(twice, Err(Error::Invalid(_))), "{twice:?}");
    let only_guards =
        vault.transact_guarded(MAIN, vec![guard("plan/storia/P", Expected::Absent)], vec![]);
    assert!(
        matches!(only_guards, Err(Error::Invalid(_))),
        "{only_guards:?}"
    );
}

#[test]
fn concurrent_writers_cannot_both_decide_on_the_same_read() {
    // Two threads read the same parent version: one closes the parent, the other accepts a
    // child guarded on it. Whatever the order, the end state never has both.
    for _ in 0..20 {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
        let parent = vault
            .transact(
                MAIN,
                vec![write("plan/storia/P", "aperta", Expected::Absent)],
            )
            .unwrap()[0]
            .document
            .uid;
        let (close, accept) = std::thread::scope(|scope| {
            let close = scope.spawn(|| {
                vault.transact(
                    MAIN,
                    vec![write("plan/storia/P", "chiusa", Expected::Version(parent))],
                )
            });
            let accept = scope.spawn(|| {
                vault.transact_guarded(
                    MAIN,
                    vec![guard("plan/storia/P", Expected::Version(parent))],
                    vec![write("plan/compito/C", "accettato", Expected::Absent)],
                )
            });
            (close.join().unwrap(), accept.join().unwrap())
        });
        let closed_at = close.expect("closing never depends on the child")[0]
            .document
            .revision;
        let child = active(&vault, "plan/compito/C");
        match accept {
            Ok(written) => {
                // The child went first: it saw the parent open, which was true at its turn.
                assert!(child.is_some());
                assert!(
                    written[0].document.revision < closed_at,
                    "a child accepted after the parent closed"
                );
            }
            Err(Error::DocumentChanged { .. }) => assert!(child.is_none()),
            Err(other) => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_reader_guards_what_it_can_see_and_learns_nothing_of_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let options = VaultOptions {
        main_branch_ring: Some(AccessRing::Operational),
        ..VaultOptions::default()
    };
    let vault = Vault::open_with_options(dir.path(), PersistMode::Buffer, options).unwrap();
    let mut hidden = note("plan/riservato/R", "operativo");
    hidden.ring = AccessRing::Operational;
    let uid = vault
        .transact(
            MAIN,
            vec![DocumentWrite {
                expected: Some(Expected::Absent),
                ..DocumentWrite::new(hidden)
            }],
        )
        .unwrap()[0]
        .document
        .uid;
    let public = ReadContext {
        max_ring: AccessRing::Public,
        allowed_scopes: vec![],
    };
    // For the public reader the document is absent: the guard holds.
    vault
        .transact_guarded_for(
            MAIN,
            Some(&public),
            vec![guard("plan/riservato/R", Expected::Absent)],
            vec![write("plan/compito/A", "x", Expected::Absent)],
        )
        .unwrap();
    // Guessing its version fails without naming it.
    match vault.transact_guarded_for(
        MAIN,
        Some(&public),
        vec![guard("plan/riservato/R", Expected::Version(uid))],
        vec![write("plan/compito/B", "x", Expected::Absent)],
    ) {
        Err(Error::DocumentChanged { active, .. }) => assert_eq!(active, None),
        other => panic!("expected DocumentChanged, got {other:?}"),
    }
    // A reader of that ring sees it.
    let staff = ReadContext {
        max_ring: AccessRing::Operational,
        allowed_scopes: vec![],
    };
    vault
        .transact_guarded_for(
            MAIN,
            Some(&staff),
            vec![guard("plan/riservato/R", Expected::Version(uid))],
            vec![write("plan/compito/C", "x", Expected::Absent)],
        )
        .unwrap();
}
