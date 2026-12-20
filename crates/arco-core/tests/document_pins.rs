//! Public SDK: historical content pins, immutable approval, receipt ACLs and merge views.
use arco_core::{CorpusInput, PersistMode, Vault, VaultOptions};
use arco_proto::{
    AccessRing, EdgeProperties, Endpoint, EpistemicStatus, GraphBatch, LineRange, NewEdge, NewNode,
    ReadContext, SourcedBatch, SourcedEdge,
};

fn doc(body: &[u8], ring: AccessRing) -> CorpusInput {
    CorpusInput {
        key: "proof.md".into(),
        title: "Proof".into(),
        original: body.to_vec(),
        ring,
        scope: 0,
        segments: vec![],
        claims: vec![],
    }
}
fn batch(source: u64, a: u64, b: u64) -> SourcedBatch {
    SourcedBatch {
        document: source,
        nodes: vec![],
        edges: vec![SourcedEdge {
            edge: NewEdge {
                source: Endpoint::Existing(a),
                target: Endpoint::Existing(b),
                predicate: "proves".into(),
                properties: EdgeProperties {
                    status: EpistemicStatus::Approved,
                    ..Default::default()
                },
            },
            lines: LineRange { first: 1, last: 2 },
        }],
    }
}

#[test]
fn historical_pin_uses_old_bytes_does_not_rebind_and_checks_acl_even_on_receipt_retry() {
    let root = tempfile::tempdir().unwrap();
    let v = Vault::open_with_options(
        root.path(),
        PersistMode::Buffer,
        VaultOptions {
            main_branch_ring: Some(AccessRing::Operational),
            ..Default::default()
        },
    )
    .unwrap();
    let old = v
        .import_document(0, doc(b"first\nsecond", AccessRing::Operational))
        .unwrap()
        .0
        .uid;
    let nodes = v
        .graph_put_batch(GraphBatch {
            nodes: vec![NewNode::public("a", b"a"), NewNode::public("b", b"b")],
            edges: vec![],
        })
        .unwrap()
        .nodes;
    let active = v
        .import_document(0, doc(b"new", AccessRing::Operational))
        .unwrap()
        .0
        .uid;
    let context = ReadContext {
        max_ring: AccessRing::Operational,
        allowed_scopes: vec![],
    };
    let public = ReadContext {
        max_ring: AccessRing::Public,
        allowed_scopes: vec![],
    };
    let hash = *blake3::hash(b"first\nsecond").as_bytes();
    let view = v.snapshot_for(0, None, &context).unwrap();
    let pin = view
        .corpus_document_version("proof.md", &hash)
        .unwrap()
        .unwrap();
    assert_eq!(pin.uid, old);
    assert_ne!(pin.uid, active);
    assert_eq!(
        view.corpus_document("proof.md").unwrap().unwrap().uid,
        active
    );
    let mut legacy = batch(old, nodes[0], nodes[1]);
    legacy.edges[0].edge.predicate = "legacy".into();
    assert!(
        v.graph_put_sourced_batch_on(0, legacy).unwrap().1,
        "legacy can still cite a readable non-active UID"
    );
    let (commit, written) = v
        .graph_put_pinned_batch_on(0, batch(old, nodes[0], nodes[1]), pin.clone(), &context)
        .unwrap();
    assert!(written);
    let (retry, written) = v
        .graph_put_pinned_batch_on(0, batch(old, nodes[0], nodes[1]), pin.clone(), &context)
        .unwrap();
    assert!(!written);
    assert_eq!(retry.revision, commit.revision);
    let mut forged = pin.clone();
    forged.blake3 = [0; 32];
    assert!(
        v.graph_put_pinned_batch_on(0, batch(old, nodes[0], nodes[1]), forged, &context)
            .is_err()
    );
    assert!(
        v.graph_put_pinned_batch_on(0, batch(old, nodes[0], nodes[1]), pin.clone(), &public)
            .is_err()
    );
    let hidden = v.snapshot_for(0, None, &public).unwrap();
    assert!(
        hidden
            .corpus_document_version("proof.md", &hash)
            .unwrap()
            .is_none()
    );
    assert!(
        hidden
            .edge_properties(nodes[0], "proves", nodes[1])
            .unwrap()
            .is_none()
    );
    let now = v.snapshot_for(0, None, &context).unwrap();
    let native = now.native_snapshot().unwrap();
    let legacy = native
        .edges
        .iter()
        .find(|e| e.predicate == "legacy")
        .unwrap();
    let legacy_pin = now
        .cited_document_version(legacy.citation.as_ref().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(legacy_pin.uid, old);
    assert_eq!(legacy_pin.blake3, hash);
    assert_eq!(
        v.snapshot_for(legacy_pin.branch, Some(legacy_pin.revision), &context)
            .unwrap()
            .original(old)
            .unwrap()
            .unwrap(),
        b"first\nsecond"
    );
    assert!(
        now.corpus_document_version("proof.md", &[0; 32])
            .unwrap()
            .is_none()
    );
    let edge = native
        .edges
        .iter()
        .find(|e| e.predicate == "proves")
        .unwrap();
    let cited = now
        .cited_document_version(edge.citation.as_ref().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(cited, pin);
    let historical = v
        .snapshot_for(cited.branch, Some(cited.revision), &context)
        .unwrap();
    assert_eq!(historical.original(old).unwrap().unwrap(), b"first\nsecond");
    let next = now
        .corpus_document_version("proof.md", blake3::hash(b"new").as_bytes())
        .unwrap()
        .unwrap();
    let mut replacement = batch(active, nodes[0], nodes[1]);
    replacement.edges[0].lines.last = 1;
    assert!(
        v.graph_put_pinned_batch_on(0, replacement, next, &context)
            .is_err(),
        "Approved never reattaches to the active version"
    );
    assert_eq!(v.snapshot().unwrap().revision(), commit.revision);
    assert!(v.verify_storage().unwrap().ok);
}

#[test]
fn version_lookup_after_merge_uses_publication_revision_not_payload_birth_revision() {
    let root = tempfile::tempdir().unwrap();
    let v = Vault::open(root.path(), PersistMode::Buffer).unwrap();
    let branch = v.fork(0, "draft", "proof").unwrap().branch_id;
    let made = v
        .import_document(branch, doc(b"first\nsecond", AccessRing::Public))
        .unwrap()
        .0;
    v.merge(branch).unwrap();
    v.import_document(0, doc(b"new", AccessRing::Public))
        .unwrap();
    let context = ReadContext::default();
    let view = v.snapshot_for(0, None, &context).unwrap();
    let pin = view
        .corpus_document_version("proof.md", blake3::hash(b"first\nsecond").as_bytes())
        .unwrap()
        .unwrap();
    assert_eq!(pin.uid, made.uid);
    assert!(pin.revision > made.revision);
    assert!(
        v.snapshot_for(pin.branch, Some(pin.revision), &context)
            .unwrap()
            .node(pin.uid)
            .unwrap()
            .is_some()
    );
}
