//! K0 of the shared-knowledge plan (docs/micropiano_conoscenza-condivisa.md): the facts today,
//! with no product change. Predicate numbers and document digests are private and are checked in
//! src/k0_ids_tests.rs. The same content written into two vaults in a different order gets
//! different local ids (native node UIDs, document UIDs, entity UIDs), while what a reader can
//! name stays the same (document key, title, claim and edge predicates by name). Exports must
//! therefore carry keys and names, never UIDs. This test is the "before" of K3.
use arco_core::{Claim, CorpusInput, Entity, PersistMode, Segment, SourceLocation, Vault};

use arco_proto::{AccessRing, Endpoint, GraphBatch, NewEdge, NewNode, Uid};

/// The main branch: `arco_core::MAIN` is crate-private, and the value 0 is part of the
/// documented protocol (branch 0 is main), so a copy here is a fixed fact, not a guess.
const MAIN: u64 = 0;

fn entity(name: &str) -> Entity {
    Entity {
        kind: "componente".into(),
        name: name.into(),
    }
}

fn document(key: &str, text: &str, claims: Vec<Claim>) -> CorpusInput {
    CorpusInput {
        key: key.into(),
        title: key.into(),
        ring: AccessRing::Public,
        scope: 0,
        original: text.as_bytes().to_vec(),
        segments: vec![Segment {
            location: SourceLocation::Page(1),
            text: text.into(),
        }],
        claims,
    }
}

fn decision() -> CorpusInput {
    document(
        "arco-graph:decisione/solo-rust",
        "Pompa alimenta Serbatoio",
        vec![Claim {
            subject: entity("Pompa"),
            predicate: "alimenta".into(),
            object: entity("Serbatoio"),
            segment: 0,
        }],
    )
}

fn rule() -> CorpusInput {
    document(
        "arco-graph:regola/percorsi-relativi",
        "Valvola protegge Serbatoio",
        vec![Claim {
            subject: entity("Valvola"),
            predicate: "protegge".into(),
            object: entity("Serbatoio"),
            segment: 0,
        }],
    )
}

fn native(vault: &Vault) -> Vec<Uid> {
    vault
        .graph_put_batch(GraphBatch {
            nodes: vec![
                NewNode::public("nota", b"prima nota"),
                NewNode::public("nota", b"seconda nota"),
            ],
            edges: vec![NewEdge {
                properties: Default::default(),
                source: Endpoint::New(0),
                predicate: "cita".into(),
                target: Endpoint::New(1),
            }],
        })
        .unwrap()
        .nodes
}

/// One relation as read: subject UID, predicate name, object UID.
type Relation = (Uid, String, Uid);

struct Seen {
    native: Vec<Uid>,
    edges: Vec<Relation>,
    /// Key, title, UID and relations of each document.
    documents: Vec<(String, String, Uid, Vec<Relation>)>,
}

fn read(vault: &Vault, native: Vec<Uid>) -> Seen {
    let view = vault.snapshot().unwrap();
    let mut documents = Vec::new();
    for key in [decision().key, rule().key] {
        let doc = view
            .corpus_document(&key)
            .unwrap()
            .expect("document present");
        let claims = doc
            .claims
            .iter()
            .map(|c| (c.subject_uid, c.predicate.clone(), c.object_uid))
            .collect();
        documents.push((doc.key, doc.title, doc.uid, claims));
    }
    let edges = view
        .native_snapshot()
        .unwrap()
        .edges
        .into_iter()
        .map(|e| (e.source, e.predicate, e.target))
        .collect();
    Seen {
        native,
        edges,
        documents,
    }
}

fn names(seen: &Seen) -> Vec<(String, String, Vec<String>)> {
    seen.documents
        .iter()
        .map(|(key, title, _, claims)| {
            (
                key.clone(),
                title.clone(),
                claims.iter().map(|c| c.1.clone()).collect(),
            )
        })
        .collect()
}

#[test]
fn same_content_in_two_vaults_has_the_same_names_and_different_local_ids() {
    let first_dir = tempfile::tempdir().unwrap();
    let second_dir = tempfile::tempdir().unwrap();
    let first = Vault::open(first_dir.path(), PersistMode::Buffer).unwrap();
    let second = Vault::open(second_dir.path(), PersistMode::Buffer).unwrap();

    // First machine: native notes, then the decision, then the rule.
    let first_native = native(&first);
    first.import_document(MAIN, decision()).unwrap();
    first.import_document(MAIN, rule()).unwrap();

    // Second machine: the same content in another order.
    second.import_document(MAIN, rule()).unwrap();
    second.import_document(MAIN, decision()).unwrap();
    let second_native = native(&second);

    let a = read(&first, first_native);
    let b = read(&second, second_native);
    println!("vault A: nodi nativi {:?}, archi {:?}", a.native, a.edges);
    println!("vault B: nodi nativi {:?}, archi {:?}", b.native, b.edges);
    for (x, y) in a.documents.iter().zip(&b.documents) {
        println!("documento {}: UID A {} · UID B {}", x.0, x.2, y.2);
        println!("  relazioni A {:?}", x.3);
        println!("  relazioni B {:?}", y.3);
    }

    // What a reader names is the same on both machines.
    assert_eq!(names(&a), names(&b), "keys, titles and predicate names");
    let predicate_names = |s: &Seen| s.edges.iter().map(|e| e.1.clone()).collect::<Vec<_>>();
    assert_eq!(predicate_names(&a), predicate_names(&b));

    // The local ids are not: an export that carried them would not match across machines.
    assert_ne!(a.native, b.native, "native node UIDs are a local counter");
    let document_uids = |s: &Seen| s.documents.iter().map(|d| d.2).collect::<Vec<_>>();
    assert_ne!(
        document_uids(&a),
        document_uids(&b),
        "document UIDs are local"
    );
    let entity_uids = |s: &Seen| {
        s.documents
            .iter()
            .flat_map(|d| d.3.iter().map(|c| (c.0, c.2)))
            .collect::<Vec<_>>()
    };
    assert_ne!(entity_uids(&a), entity_uids(&b), "entity UIDs are local");
}
