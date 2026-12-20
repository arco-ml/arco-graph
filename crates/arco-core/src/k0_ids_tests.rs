//! K0, the part that needs private data (notes 1 and 2 of vault-01's verification of
//! E-835155be3088): the same content written in another order gives different predicate
//! numbers, while document digests and titles stay the same. See tests/conoscenza_k0.rs for the
//! rest of K0.
use arco_proto::{AccessRing, Endpoint, GraphBatch, NewEdge, NewNode};

use crate::{Claim, CorpusInput, Entity, MAIN, PersistMode, Segment, SourceLocation, Vault};

fn document(key: &str, subject: &str, predicate: &str) -> CorpusInput {
    let text = format!("{subject} {predicate} Serbatoio");
    CorpusInput {
        key: key.into(),
        title: format!("Titolo di {key}"),
        ring: AccessRing::Public,
        scope: 0,
        original: text.as_bytes().to_vec(),
        segments: vec![Segment {
            location: SourceLocation::Page(1),
            text,
        }],
        claims: vec![Claim {
            subject: Entity {
                kind: "componente".into(),
                name: subject.into(),
            },
            predicate: predicate.into(),
            object: Entity {
                kind: "componente".into(),
                name: "Serbatoio".into(),
            },
            segment: 0,
        }],
    }
}

fn edges(vault: &Vault, predicates: [&str; 2]) {
    vault
        .graph_put_batch(GraphBatch {
            nodes: vec![
                NewNode::public("nota", b"prima"),
                NewNode::public("nota", b"seconda"),
            ],
            edges: predicates
                .iter()
                .map(|predicate| NewEdge {
                    properties: Default::default(),
                    source: Endpoint::New(0),
                    predicate: (*predicate).into(),
                    target: Endpoint::New(1),
                })
                .collect(),
        })
        .unwrap();
}

#[test]
fn predicate_numbers_are_local_while_digests_and_titles_are_shared() {
    let (first_dir, second_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let first = Vault::open(first_dir.path(), PersistMode::Buffer).unwrap();
    let second = Vault::open(second_dir.path(), PersistMode::Buffer).unwrap();
    let decision = || document("arco-graph:decisione/solo-rust", "Pompa", "alimenta");
    let rule = || document("arco-graph:regola/percorsi-relativi", "Valvola", "protegge");

    edges(&first, ["cita", "segue"]);
    first.import_document(MAIN, decision()).unwrap();
    first.import_document(MAIN, rule()).unwrap();
    second.import_document(MAIN, rule()).unwrap();
    second.import_document(MAIN, decision()).unwrap();
    edges(&second, ["segue", "cita"]);

    let (a, b) = (first.snapshot().unwrap(), second.snapshot().unwrap());
    let numbers = |view: &crate::GraphSnapshot<'_>| {
        ["cita", "segue"].map(|name| view.predicate_id(name).unwrap().expect("predicate known"))
    };
    println!(
        "numeri di predicato A {:?} · B {:?}",
        numbers(&a),
        numbers(&b)
    );
    assert_ne!(
        numbers(&a),
        numbers(&b),
        "predicate numbers are a local counter"
    );

    for key in [decision().key, rule().key] {
        let x = a.corpus_document(&key).unwrap().unwrap();
        let y = b.corpus_document(&key).unwrap().unwrap();
        println!(
            "documento {key}: digest {}",
            blake3::Hash::from(x.digest).to_hex()
        );
        assert_eq!(x.digest, y.digest, "the digest of {key} is the same");
        assert_eq!(x.title, y.title, "the title of {key} is the same");
        assert_ne!(x.uid, y.uid, "the UID of {key} is local");
    }
}
