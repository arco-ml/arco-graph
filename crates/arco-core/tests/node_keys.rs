//! K1a of the shared-knowledge plan (docs/micropiano_conoscenza-condivisa.md): a stable key for
//! native graph nodes, `<progetto>:<tipo>/<nome>`, unique in the view of a branch, readable both
//! ways, kept across reopen, inherited by forks and carried by merges. Nodes without a key stay
//! as they are.
use arco_core::{Error, PersistMode, Vault, VaultOptions};
use arco_proto::{AccessRing, GraphBatch, NewNode, ReadContext};

const MAIN: u64 = 0;

#[test]
fn readonly_key_preflight_uses_writer_reservations_including_hidden_and_folded_keys() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open_with_options(
        dir.path(),
        PersistMode::Buffer,
        VaultOptions {
            shared_zone: true,
            main_branch_ring: Some(AccessRing::Operational),
            ..Default::default()
        },
    )
    .unwrap();
    let mut hidden = keyed("p:nota/hidden", "private");
    hidden.access_ring = AccessRing::Operational;
    put(&vault, MAIN, vec![hidden]).unwrap();
    let ctx = ReadContext {
        max_ring: AccessRing::Public,
        allowed_scopes: vec![],
    };
    assert!(
        vault
            .snapshot_for(MAIN, None, &ctx)
            .unwrap()
            .node_by_key("p:nota/hidden")
            .unwrap()
            .is_none()
    );
    let before = vault.verify_storage().unwrap();
    let rev = vault.snapshot().unwrap().revision();
    for keys in [
        vec!["p:nota/hidden".into()],
        vec!["p:nota/HIDDEN".into()],
        vec!["p:nota/a".into(), "p:nota/A".into()],
    ] {
        assert!(vault.check_new_node_keys_on(MAIN, &keys).is_err());
    }
    vault
        .check_new_node_keys_on(MAIN, &["p:nota/free".into()])
        .unwrap();
    assert_eq!(vault.snapshot().unwrap().revision(), rev);
    let after = vault.verify_storage().unwrap();
    assert_eq!(
        before.keyspaces.iter().map(|k| k.entries).sum::<u64>(),
        after.keyspaces.iter().map(|k| k.entries).sum::<u64>()
    );
    put(&vault, MAIN, vec![keyed("p:nota/free", "not reserved")]).unwrap();
    assert!(
        vault
            .check_new_node_keys_on(MAIN, &["p:nota/free".into()])
            .is_err()
    );
}

fn keyed(key: &str, text: &str) -> NewNode {
    let mut node = NewNode::public("decisione", text.as_bytes());
    node.key = Some(key.into());
    node
}

fn put(vault: &Vault, branch: u64, nodes: Vec<NewNode>) -> arco_core::Result<Vec<u64>> {
    vault
        .graph_put_batch_on(
            branch,
            GraphBatch {
                nodes,
                edges: vec![],
            },
        )
        .map(|commit| commit.nodes)
}

#[test]
fn a_keyed_node_is_found_by_key_and_tells_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let uids = put(
        &vault,
        MAIN,
        vec![
            keyed("arco-graph:decisione/solo-rust", "graph è solo Rust"),
            NewNode::public("nota", b"senza chiave"),
        ],
    )
    .unwrap();
    let view = vault.snapshot().unwrap();
    assert_eq!(
        view.node_by_key("arco-graph:decisione/solo-rust").unwrap(),
        Some(uids[0])
    );
    assert_eq!(
        view.node_key(uids[0]).unwrap().as_deref(),
        Some("arco-graph:decisione/solo-rust")
    );
    assert_eq!(
        view.node_key(uids[1]).unwrap(),
        None,
        "a node without key stays without"
    );
    assert_eq!(
        view.node_by_key("arco-graph:decisione/altra").unwrap(),
        None
    );
}

#[test]
fn a_key_already_used_is_refused_and_nothing_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let first = put(&vault, MAIN, vec![keyed("arco-graph:regola/a", "a")]).unwrap();
    let before = vault.snapshot().unwrap().revision();

    let again = put(&vault, MAIN, vec![keyed("arco-graph:regola/a", "b")]);
    assert!(matches!(again, Err(Error::Invalid(_))), "{again:?}");
    let twice = put(
        &vault,
        MAIN,
        vec![
            keyed("arco-graph:regola/c", "c"),
            keyed("arco-graph:regola/c", "d"),
        ],
    );
    assert!(matches!(twice, Err(Error::Invalid(_))), "{twice:?}");

    let view = vault.snapshot().unwrap();
    assert_eq!(view.revision(), before, "a refused batch writes nothing");
    assert_eq!(
        view.node_by_key("arco-graph:regola/a").unwrap(),
        Some(first[0])
    );
    assert_eq!(view.node_by_key("arco-graph:regola/c").unwrap(), None);
}

#[test]
fn a_key_must_have_the_agreed_form() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    for bad in [
        "",
        "senza-progetto/nome",
        "arco-graph:senza-tipo",
        ":decisione/nome",
        "arco-graph:/nome",
        "arco-graph:decisione/",
        "arco-graph:decisione/con spazio",
        "Arco-Graph:decisione/nome",
        "arco-graph:decisione/nome\n",
        // "é" written as e + combining accent: not NFC
        "arco-graph:decisione/caffe\u{301}",
    ] {
        let result = put(&vault, MAIN, vec![keyed(bad, "x")]);
        assert!(
            matches!(result, Err(Error::Invalid(_))),
            "{bad:?}: {result:?}"
        );
    }
    // Ids of the plan keep their capitals in the name.
    put(
        &vault,
        MAIN,
        vec![keyed("arco-plan:task/E-56b3c3471aea", "x")],
    )
    .unwrap();
    put(&vault, MAIN, vec![keyed("arco-graph:decisione/caffè", "x")]).unwrap();
}

#[test]
fn keys_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let uid = {
        let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
        put(
            &vault,
            MAIN,
            vec![keyed("arco-graph:decisione/durevole", "x")],
        )
        .unwrap()[0]
    };
    let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
    let view = vault.snapshot().unwrap();
    assert_eq!(
        view.node_by_key("arco-graph:decisione/durevole").unwrap(),
        Some(uid)
    );
}

#[test]
fn forks_inherit_keys_and_merges_carry_them_or_refuse_a_clash() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let on_main = put(&vault, MAIN, vec![keyed("arco-graph:decisione/prima", "x")]).unwrap()[0];
    let branch = vault
        .fork(MAIN, "lavoro", "chiavi nel ramo")
        .unwrap()
        .branch_id;

    let view = vault.snapshot_on(branch, None).unwrap();
    assert_eq!(
        view.node_by_key("arco-graph:decisione/prima").unwrap(),
        Some(on_main)
    );
    // The branch sees the parent's key, so it cannot take it again.
    assert!(
        put(
            &vault,
            branch,
            vec![keyed("arco-graph:decisione/prima", "y")]
        )
        .is_err()
    );

    let on_branch = put(
        &vault,
        branch,
        vec![keyed("arco-graph:decisione/nel-ramo", "z")],
    )
    .unwrap()[0];
    assert_eq!(
        vault
            .snapshot()
            .unwrap()
            .node_by_key("arco-graph:decisione/nel-ramo")
            .unwrap(),
        None,
        "not on main before the merge"
    );
    vault.merge(branch).unwrap();
    let main = vault.snapshot().unwrap();
    assert_eq!(
        main.node_by_key("arco-graph:decisione/nel-ramo").unwrap(),
        Some(on_branch)
    );
    assert_eq!(
        main.node_key(on_branch).unwrap().as_deref(),
        Some("arco-graph:decisione/nel-ramo")
    );

    // The same key taken by two different nodes on main and on a branch: the merge refuses.
    let clash = vault
        .fork(MAIN, "doppio", "stessa chiave")
        .unwrap()
        .branch_id;
    put(
        &vault,
        clash,
        vec![keyed("arco-graph:decisione/doppia", "nel ramo")],
    )
    .unwrap();
    put(
        &vault,
        MAIN,
        vec![keyed("arco-graph:decisione/doppia", "sul principale")],
    )
    .unwrap();
    let merged = vault.merge(clash);
    assert!(matches!(merged, Err(Error::MergeConflict(_))), "{merged:?}");
}

#[test]
fn a_key_outside_the_session_rings_is_not_shown() {
    let dir = tempfile::tempdir().unwrap();
    let options = VaultOptions {
        main_branch_ring: Some(AccessRing::Operational),
        ..VaultOptions::default()
    };
    let vault = Vault::open_with_options(dir.path(), PersistMode::Buffer, options).unwrap();
    let mut node = keyed("arco-graph:decisione/riservata", "x");
    node.access_ring = AccessRing::Operational;
    let uid = put(&vault, MAIN, vec![node]).unwrap()[0];
    let public = ReadContext {
        max_ring: AccessRing::Public,
        allowed_scopes: vec![],
    };
    let view = vault.snapshot().unwrap();
    assert_eq!(
        view.node_by_key("arco-graph:decisione/riservata").unwrap(),
        None,
        "default context is public"
    );
    let view = vault.snapshot_for(MAIN, None, &public).unwrap();
    assert_eq!(
        view.node_by_key("arco-graph:decisione/riservata").unwrap(),
        None
    );
    assert_eq!(view.node_key(uid).unwrap(), None);
    let operational = ReadContext {
        max_ring: AccessRing::Operational,
        allowed_scopes: vec![],
    };
    let full = vault.snapshot_for(MAIN, None, &operational).unwrap();
    assert_eq!(
        full.node_by_key("arco-graph:decisione/riservata").unwrap(),
        Some(uid)
    );
    // The key stays taken even for those who cannot see it.
    assert!(
        put(
            &vault,
            MAIN,
            vec![keyed("arco-graph:decisione/riservata", "y")]
        )
        .is_err()
    );
}
