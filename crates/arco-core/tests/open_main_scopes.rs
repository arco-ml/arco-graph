//! E-f06c05be0212: public SDK, unchanged baseline without the K5 native revision API.
use arco_core::{PersistMode, Vault, VaultOptions};
use arco_proto::{AccessRing, GraphBatch, NewNode, ReadContext};

#[test]
fn an_open_main_and_its_fork_keep_scope_masks_consistent_with_point_reads() {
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
    let mut scoped_one = NewNode::public("nota", b"one");
    scoped_one.scope_id = one;
    let mut scoped_two = NewNode::public("nota", b"two");
    scoped_two.scope_id = two;
    let put = v
        .graph_put_batch(GraphBatch {
            nodes: vec![NewNode::public("nota", b"global"), scoped_one, scoped_two],
            edges: vec![],
        })
        .unwrap();
    let fork = v.fork(0, "work", "inherit main").unwrap().branch_id;
    for branch in [0, fork] {
        for allowed in [vec![], vec![one], vec![one, two]] {
            let ctx = ReadContext {
                max_ring: AccessRing::Public,
                allowed_scopes: allowed.clone(),
            };
            let view = v.snapshot_for(branch, None, &ctx).unwrap();
            let expected: Vec<_> = put
                .nodes
                .iter()
                .copied()
                .filter(|uid| view.node(*uid).unwrap().is_some())
                .collect();
            let mask: Vec<_> = view.visible_mask().unwrap().iter().collect();
            assert_eq!(
                mask, expected,
                "branch {branch}, allowed {allowed:?}: masks must match authoritative point reads"
            );
            assert_eq!(mask.len(), allowed.len() + 1);
        }
    }
}
