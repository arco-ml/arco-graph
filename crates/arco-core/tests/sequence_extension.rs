//! Actual public SDK, persisted histories, merge and allocation after imported metadata.
use arco_core::{CorpusInput, DocumentWrite, Error, PersistMode, Vault};
use arco_proto::AccessRing;

fn input(key: &str) -> CorpusInput {
    CorpusInput {
        key: key.into(),
        title: key.into(),
        original: key.as_bytes().to_vec(),
        ring: AccessRing::Public,
        scope: 0,
        segments: vec![],
        claims: vec![],
    }
}
fn put(v: &Vault, branch: u64, key: &str) {
    v.import_document(branch, input(key)).unwrap();
}
fn next(v: &Vault) -> u64 {
    let mut write = DocumentWrite::new(input("log/{n}"));
    write.sequence = Some("log".into());
    v.transact(0, vec![write]).unwrap()[0]
        .number
        .as_ref()
        .unwrap()
        .1
}

#[test]
fn extending_keeps_old_rows_counter_history_and_reopens_without_reusing_numbers() {
    let dir = tempfile::tempdir().unwrap();
    {
        let v = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
        for key in ["a", "b", "c"] {
            put(&v, 0, key);
        }
        v.restore_sequence(0, "log", 2, &[(2, "a".into())]).unwrap();
        let old = v.snapshot().unwrap();
        let changed = v
            .extend_sequence(0, "log", 7, &[(2, "a".into()), (3, "b".into())])
            .unwrap();
        assert_eq!(
            old.sequence_numbers("log").unwrap(),
            (2, vec![(2, "a".into())])
        );
        assert_eq!(
            v.snapshot().unwrap().sequence_numbers("log").unwrap(),
            (7, vec![(2, "a".into()), (3, "b".into())])
        );
        assert_eq!(
            v.extend_sequence(0, "log", 3, &[(3, "b".into())]).unwrap(),
            changed
        );
        assert_eq!(next(&v), 8);
        let before = v.snapshot().unwrap().revision();
        for entries in [
            vec![(2, "c".into())],
            vec![(9, "b".into())],
            vec![(4, "c".into())],
        ] {
            assert!(matches!(
                v.extend_sequence(0, "log", 9, &entries),
                Err(Error::MergeConflict(_))
            ));
            assert_eq!(v.snapshot().unwrap().revision(), before);
        }
        assert!(
            v.extend_sequence(0, "log", 9, &[(9, "missing".into())])
                .is_err()
        );
        assert!(
            v.extend_sequence(0, "log", 9, &[(9, "c".into()), (9, "a".into())])
                .is_err()
        );
        assert_eq!(v.snapshot().unwrap().revision(), before);
        v.extend_sequence(0, "log", 40, &[]).unwrap();
        v.flush().unwrap();
    }
    let v = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    assert_eq!(v.snapshot().unwrap().sequence_numbers("log").unwrap().0, 40);
    assert_eq!(next(&v), 41);
    assert_eq!(
        v.snapshot()
            .unwrap()
            .sequence_numbers("log")
            .unwrap()
            .1
            .len(),
        4
    );
    // Keep restore's old, explicit refusal on an existing sequence.
    assert!(v.restore_sequence(0, "log", 50, &[]).is_err());
}

#[test]
fn waiting_branch_merges_additions_and_refuses_a_counter_advanced_on_main() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    put(&v, 0, "a");
    v.restore_sequence(0, "log", 1, &[(1, "a".into())]).unwrap();
    let branch = v.fork(0, "waiting", "sequence import").unwrap().branch_id;
    put(&v, branch, "b");
    v.extend_sequence(branch, "log", 10, &[(4, "b".into())])
        .unwrap();
    assert_eq!(v.snapshot().unwrap().sequence_numbers("log").unwrap().0, 1);
    v.merge(branch).unwrap();
    assert_eq!(
        v.snapshot().unwrap().sequence_numbers("log").unwrap(),
        (10, vec![(1, "a".into()), (4, "b".into())])
    );
    assert_eq!(next(&v), 11);
    let stale = v.fork(0, "stale", "concurrent counter").unwrap().branch_id;
    put(&v, stale, "c");
    v.extend_sequence(stale, "log", 20, &[(12, "c".into())])
        .unwrap();
    assert_eq!(next(&v), 12);
    assert!(matches!(v.merge(stale), Err(Error::MergeConflict(_))));
    assert!(
        v.snapshot()
            .unwrap()
            .corpus_document("c")
            .unwrap()
            .is_none()
    );
    assert_eq!(next(&v), 13);
}

#[test]
fn purged_slots_and_counter_only_sequences_cannot_be_allocated_again() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    assert_eq!(next(&v), 1);
    v.purge_document("log/1").unwrap();
    put(&v, 0, "replacement");
    let before = v.snapshot().unwrap().revision();
    assert!(matches!(
        v.extend_sequence(0, "log", 1, &[(1, "replacement".into())]),
        Err(Error::MergeConflict(_))
    ));
    assert_eq!(v.snapshot().unwrap().revision(), before);
    v.extend_sequence(0, "counter-only", 99, &[]).unwrap();
    assert_eq!(
        v.snapshot()
            .unwrap()
            .sequence_numbers("counter-only")
            .unwrap(),
        (99, vec![])
    );
    let at = v.snapshot().unwrap().revision();
    assert_eq!(v.extend_sequence(0, "counter-only", 1, &[]).unwrap(), at);
    v.extend_sequence(0, "empty", 0, &[]).unwrap();
    let at = v.snapshot().unwrap().revision();
    assert_eq!(v.extend_sequence(0, "empty", 0, &[]).unwrap(), at);
    assert!(
        v.snapshot()
            .unwrap()
            .sequence_names()
            .unwrap()
            .contains(&"empty".into())
    );
    assert_eq!(next(&v), 2);
}

#[test]
fn read_only_sequence_preflight_can_name_pending_documents_but_cannot_reserve_slots() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let before = v.snapshot().unwrap().revision();
    let entries_before: Vec<_> = v
        .verify_storage()
        .unwrap()
        .keyspaces
        .iter()
        .map(|k| (k.keyspace.clone(), k.entries, k.key_bytes, k.value_bytes))
        .collect();
    let pending = [(5, "future".into())];
    assert!(v.sequence_extension_needed(0, "log", 5, &pending).unwrap());
    assert_eq!(v.snapshot().unwrap().revision(), before);
    assert!(v.snapshot().unwrap().sequence_names().unwrap().is_empty());
    let entries_after: Vec<_> = v
        .verify_storage()
        .unwrap()
        .keyspaces
        .iter()
        .map(|k| (k.keyspace.clone(), k.entries, k.key_bytes, k.value_bytes))
        .collect();
    assert_eq!(entries_before, entries_after);
    // The writer does not accept a missing document just because preflight named it.
    assert!(v.extend_sequence(0, "log", 5, &pending).is_err());
    assert_eq!(v.snapshot().unwrap().revision(), before);
    put(&v, 0, "future");
    v.extend_sequence(0, "log", 5, &pending).unwrap();
    assert!(!v.sequence_extension_needed(0, "log", 5, &pending).unwrap());
    assert!(
        v.sequence_extension_needed(0, "log", 5, &[(4, "other".into())])
            .is_err()
    );
    let branch = v.fork(0, "closed", "preflight branch").unwrap().branch_id;
    v.discard(branch, "closed").unwrap();
    assert!(
        v.sequence_extension_needed(branch, "log", 5, &pending)
            .is_err()
    );
    assert!(v.extend_sequence(branch, "log", 5, &pending).is_err());
}
