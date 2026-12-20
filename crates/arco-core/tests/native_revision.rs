//! The actual public SDK entry point, persistent vaults, snapshots/forks and ordinary readers.
use arco_core::{Error, PersistMode, Vault, VaultOptions};
use arco_proto::{AccessRing, Endpoint, GraphBatch, NewEdge, NewNode, ReadContext};

fn node(text: &str) -> NewNode {
    let mut n = NewNode::public("nota", text.as_bytes());
    n.key = Some("p:nota/a".into());
    n
}

#[test]
fn a_content_revision_preserves_identity_old_bytes_edges_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let uid;
    let old_rev;
    {
        let v = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
        let first = v
            .graph_put_batch(GraphBatch {
                nodes: vec![node("prima"), NewNode::public("nota", b"vicino")],
                edges: vec![NewEdge {
                    source: Endpoint::New(0),
                    target: Endpoint::New(1),
                    predicate: "dipende_da".into(),
                    properties: Default::default(),
                }],
            })
            .unwrap();
        uid = first.nodes[0];
        old_rev = first.revision;
        v.pack_originals(arco_core::codec::Codec::Brotli { quality: 4 }, 10, 1)
            .unwrap();
        let old = v.snapshot().unwrap();
        let expected = old.node(uid).unwrap().unwrap();
        let changed = v
            .revise_keyed_node(0, node("dopo"), &expected, &ReadContext::default())
            .unwrap();
        assert_eq!(changed.nodes, vec![uid]);
        assert!(changed.revision > old_rev);
        assert_eq!(old.original(uid).unwrap().unwrap(), b"prima");
        let now = v.snapshot().unwrap();
        assert_eq!(now.node_by_key("p:nota/a").unwrap(), Some(uid));
        assert_eq!(now.original(uid).unwrap().unwrap(), b"dopo");
        assert_eq!(
            now.normalized_text(uid).unwrap().unwrap().normalized_body,
            "dopo"
        );
        assert!(
            now.outgoing(uid, "dipende_da")
                .unwrap()
                .contains(first.nodes[1])
        );
        let current = now.node(uid).unwrap().unwrap();
        assert_eq!(
            v.revise_keyed_node(0, node("dopo"), &current, &ReadContext::default())
                .unwrap()
                .revision,
            changed.revision
        );
        assert!(matches!(
            v.revise_keyed_node(0, node("terza"), &expected, &ReadContext::default()),
            Err(Error::MergeConflict(_))
        ));
        assert_eq!(v.snapshot().unwrap().revision(), changed.revision);
        let next = v
            .graph_put_batch(GraphBatch {
                nodes: vec![NewNode::public("nota", b"next")],
                edges: vec![],
            })
            .unwrap();
        assert_eq!(
            next.nodes,
            vec![3],
            "revision must not allocate another UID"
        );
        v.flush().unwrap();
    }
    let v = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    assert_eq!(
        v.snapshot().unwrap().node_by_key("p:nota/a").unwrap(),
        Some(uid)
    );
    assert_eq!(
        v.snapshot().unwrap().original(uid).unwrap().unwrap(),
        b"dopo"
    );
    assert_eq!(
        v.snapshot_on(0, Some(old_rev))
            .unwrap()
            .original(uid)
            .unwrap()
            .unwrap(),
        b"prima"
    );
    assert!(v.verify_storage().unwrap().ok);
}

#[test]
fn forked_content_merges_but_divergent_revisions_do_not_overwrite_main() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let uid = v
        .graph_put_batch(GraphBatch {
            nodes: vec![node("base")],
            edges: vec![],
        })
        .unwrap()
        .nodes[0];
    let a = v.fork(0, "a", "edit").unwrap().branch_id;
    let b = v.fork(0, "b", "other edit").unwrap().branch_id;
    let expected = v.snapshot().unwrap().node(uid).unwrap().unwrap();
    v.revise_keyed_node(a, node("a"), &expected, &ReadContext::default())
        .unwrap();
    v.revise_keyed_node(b, node("b"), &expected, &ReadContext::default())
        .unwrap();
    assert_eq!(
        v.snapshot().unwrap().original(uid).unwrap().unwrap(),
        b"base"
    );
    v.merge(a).unwrap();
    assert_eq!(v.snapshot().unwrap().original(uid).unwrap().unwrap(), b"a");
    let rev = v.snapshot().unwrap().revision();
    assert!(matches!(v.merge(b), Err(Error::MergeConflict(_))));
    assert_eq!(v.snapshot().unwrap().revision(), rev);
    assert_eq!(v.snapshot().unwrap().original(uid).unwrap().unwrap(), b"a");
    assert_eq!(
        v.snapshot_on(b, None)
            .unwrap()
            .original(uid)
            .unwrap()
            .unwrap(),
        b"b"
    );
}

#[test]
fn revised_classification_updates_visibility_and_refusals_write_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open_with_options(
        dir.path(),
        PersistMode::Buffer,
        VaultOptions {
            main_branch_ring: Some(AccessRing::Operational),
            shared_zone: true,
            ..Default::default()
        },
    )
    .unwrap();
    let uid = v
        .graph_put_batch(GraphBatch {
            nodes: vec![node("public")],
            edges: vec![],
        })
        .unwrap()
        .nodes[0];
    let before = v.snapshot_for(0, None, &ReadContext::default()).unwrap();
    assert!(before.node(uid).unwrap().is_some());
    let expected = before.node(uid).unwrap().unwrap();
    let mut restricted = node("operational");
    restricted.access_ring = AccessRing::Operational;
    let ctx = ReadContext {
        max_ring: AccessRing::Operational,
        ..Default::default()
    };
    let rev = v.snapshot().unwrap().revision();
    assert!(
        v.revise_keyed_node(0, restricted, &expected, &ReadContext::default())
            .is_err()
    );
    assert_eq!(v.snapshot().unwrap().revision(), rev);
    let mut restricted = node("operational");
    restricted.access_ring = AccessRing::Operational;
    v.revise_keyed_node(0, restricted, &expected, &ctx).unwrap();
    let public = v.snapshot_for(0, None, &ReadContext::default()).unwrap();
    assert!(public.node(uid).unwrap().is_none());
    assert!(!public.visible_mask().unwrap().contains(uid));
    assert!(before.node(uid).unwrap().is_some());
    let hidden = v
        .snapshot_for(0, None, &ctx)
        .unwrap()
        .node(uid)
        .unwrap()
        .unwrap();
    let rev = v.snapshot().unwrap().revision();
    let mut secret = node("no");
    secret.access_ring = AccessRing::Secret;
    assert!(
        v.revise_keyed_node(
            0,
            secret,
            &hidden,
            &ReadContext {
                max_ring: AccessRing::Secret,
                ..Default::default()
            }
        )
        .is_err()
    );
    assert_eq!(v.snapshot().unwrap().revision(), rev);
    assert!(
        v.revise_keyed_node(0, node("hidden"), &hidden, &ReadContext::default())
            .is_err()
    );
    assert_eq!(v.snapshot().unwrap().revision(), rev);
}

#[test]
fn scope_changes_and_same_acl_revisions_keep_exact_partial_visibility() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open_with_options(
        dir.path(),
        PersistMode::Buffer,
        VaultOptions {
            main_branch_ring: Some(AccessRing::Operational),
            ..Default::default()
        },
    )
    .unwrap();
    let one = v.register_scope("one").unwrap();
    let two = v.register_scope("two").unwrap();
    let mut other = NewNode::public("nota", b"other");
    other.scope_id = two;
    let put = v
        .graph_put_batch(GraphBatch {
            nodes: vec![node("zero"), other],
            edges: vec![NewEdge {
                source: Endpoint::New(0),
                target: Endpoint::New(1),
                predicate: "per".into(),
                properties: Default::default(),
            }],
        })
        .unwrap();
    let uid = put.nodes[0];
    let ctx = ReadContext {
        max_ring: AccessRing::Public,
        allowed_scopes: vec![one],
    };
    let old = v.snapshot_for(0, None, &ctx).unwrap();
    assert_eq!(one, 1);
    assert_eq!(two, 2);
    assert_eq!(
        old.visible_mask().unwrap().len(),
        1,
        "initial partial visibility"
    );
    let expected = old.node(uid).unwrap().unwrap();
    v.revise_keyed_node(0, node("same ACL"), &expected, &ctx)
        .unwrap();
    let same = v.snapshot_for(0, None, &ctx).unwrap();
    assert!(same.visible_mask().unwrap().contains(uid));
    assert_eq!(same.visible_mask().unwrap().len(), 1);
    assert_eq!(same.original(uid).unwrap().unwrap(), b"same ACL");
    let expected = same.node(uid).unwrap().unwrap();
    let mut scoped = node("scope one");
    scoped.scope_id = one;
    v.revise_keyed_node(0, scoped, &expected, &ctx).unwrap();
    let now = v.snapshot_for(0, None, &ctx).unwrap();
    assert_eq!(now.node_by_key("p:nota/a").unwrap(), Some(uid));
    assert_eq!(now.visible_mask().unwrap().len(), 1);
    let outside = v.snapshot_for(0, None, &ReadContext::default()).unwrap();
    assert!(outside.node_by_key("p:nota/a").unwrap().is_none());
    assert!(!outside.visible_mask().unwrap().contains(uid));
    assert!(old.node(uid).unwrap().is_some());
    let mut not_allowed = node("scope two");
    not_allowed.scope_id = two;
    let rev = now.revision();
    assert!(
        v.revise_keyed_node(0, not_allowed, &now.node(uid).unwrap().unwrap(), &ctx)
            .is_err()
    );
    assert_eq!(v.snapshot_for(0, None, &ctx).unwrap().revision(), rev);
    assert_eq!(
        v.snapshot_for(0, None, &ctx)
            .unwrap()
            .original(uid)
            .unwrap()
            .unwrap(),
        b"scope one"
    );
}
