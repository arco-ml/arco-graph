//! Public SDK: operational metadata is coherent, reopenable and CAS guarded.
use arco_core::{
    KnowledgeCitation, KnowledgeReference, KnowledgeState, PersistMode, Vault, VaultOptions,
};
use arco_proto::EdgeProperties;
use std::collections::BTreeMap;

fn state(n: u8) -> KnowledgeState {
    KnowledgeState {
        alignment: BTreeMap::from([("p:nota/a".into(), [n; 32])]),
        references: vec![KnowledgeReference {
            source: "p:nota/a".into(),
            predicate: "usa".into(),
            target: format!("other:nota/{n}"),
            properties: EdgeProperties {
                weight_cost: 0.3,
                confidence: 85,
                ..Default::default()
            },
            citation: Some(KnowledgeCitation {
                document: "p:documento/memo.md".into(),
                first: 1,
                last: 2,
                blake3: None,
            }),
        }],
    }
}

#[test]
fn state_is_atomic_local_reopenable_and_compatible_with_legacy_base_series() {
    let root = tempfile::tempdir().unwrap();
    let next = state(1);
    {
        let v = Vault::open(root.path(), PersistMode::Buffer).unwrap();
        let revision = v.snapshot().unwrap().revision();
        let before = v.verify_storage().unwrap();
        let empty = KnowledgeState::default();
        assert_eq!(v.knowledge_state("p").unwrap(), empty);
        let after = v.verify_storage().unwrap();
        assert_eq!(
            before.keyspaces.iter().map(|k| k.entries).sum::<u64>(),
            after.keyspaces.iter().map(|k| k.entries).sum::<u64>()
        );
        assert!(v.confirm_knowledge_state("p", &empty, &next).unwrap());
        assert!(!v.confirm_knowledge_state("p", &next, &next).unwrap());
        assert_eq!(v.knowledge_state("p").unwrap(), next);
        assert_eq!(v.knowledge_alignment("p").unwrap(), next.alignment);
        let legacy = BTreeMap::from([("p:nota/a".into(), [3; 32])]);
        v.confirm_knowledge_alignment("p", &next.alignment, &legacy)
            .unwrap();
        assert!(v.confirm_knowledge_state("p", &next, &state(2)).is_err());
        let actual = v.knowledge_state("p").unwrap();
        assert_eq!(actual.alignment, legacy);
        assert_eq!(actual.references, next.references);
        v.confirm_knowledge_state("p", &actual, &next).unwrap();
        assert_eq!(v.snapshot().unwrap().revision(), revision);
        v.flush().unwrap();
    }
    let v = Vault::open(root.path(), PersistMode::Buffer).unwrap();
    assert_eq!(v.knowledge_state("p").unwrap(), next);
    assert!(v.verify_storage().unwrap().ok);
}

#[test]
fn invalid_or_stale_reference_updates_leave_both_series_intact() {
    let root = tempfile::tempdir().unwrap();
    let v = Vault::open(root.path(), PersistMode::Buffer).unwrap();
    let before = state(1);
    v.confirm_knowledge_state("p", &KnowledgeState::default(), &before)
        .unwrap();
    for case in 0..4 {
        let mut bad = state(2);
        match case {
            0 => bad.references.push(bad.references[0].clone()),
            1 => bad.references[0].predicate.clear(),
            2 => bad.references[0].citation.as_mut().unwrap().first = 0,
            _ => bad.references[0].properties.weight_cost = f32::INFINITY,
        }
        assert!(v.confirm_knowledge_state("p", &before, &bad).is_err());
        assert_eq!(v.knowledge_state("p").unwrap(), before);
    }
    let mut left = state(2);
    left.alignment = before.alignment.clone();
    let mut right = state(3);
    right.alignment = before.alignment.clone();
    let wins = std::thread::scope(|scope| {
        let a = scope.spawn(|| v.confirm_knowledge_state("p", &before, &left).is_ok());
        let b = scope.spawn(|| v.confirm_knowledge_state("p", &before, &right).is_ok());
        usize::from(a.join().unwrap()) + usize::from(b.join().unwrap())
    });
    assert_eq!(wins, 1);
    let actual = v.knowledge_state("p").unwrap();
    assert!(actual == left || actual == right);
    let shared_root = tempfile::tempdir().unwrap();
    let shared = Vault::open_with_options(
        shared_root.path(),
        PersistMode::Buffer,
        VaultOptions {
            shared_zone: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(shared.knowledge_state("p").is_err());
    assert!(
        shared
            .confirm_knowledge_state("p", &KnowledgeState::default(), &before)
            .is_err()
    );
}
