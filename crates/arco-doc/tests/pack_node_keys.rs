//! K1b: stable node keys travel in .arcopack. A keyed node is exported with its key and restored
//! with the same key at its new UID; a pack without keys keeps its bytes; a key already taken in
//! the destination, or a key of the wrong form, is refused before anything is staged.
use arco_core::{PersistMode, Vault, VaultOptions};
use arco_doc::{ScopeMapping, export_pack, import_pack};
use arco_proto::{AccessRing, Endpoint, GraphBatch, NewEdge, NewNode, ReadContext};
use serde_json::{Value, json};

const MAIN: u64 = 0;

fn keyed(key: &str, text: &str) -> NewNode {
    let mut node = NewNode::public("decisione", text.as_bytes());
    node.key = Some(key.into());
    node
}

fn put(vault: &Vault, nodes: Vec<NewNode>, edges: Vec<NewEdge>) -> Vec<u64> {
    vault
        .graph_put_batch_on(MAIN, GraphBatch { nodes, edges })
        .unwrap()
        .nodes
}

fn edge(source: usize, predicate: &str, target: usize) -> NewEdge {
    NewEdge {
        properties: Default::default(),
        source: Endpoint::New(source),
        predicate: predicate.into(),
        target: Endpoint::New(target),
    }
}

fn import(vault: &Vault, pack: &[u8]) -> arco_doc::Result<arco_doc::PackImport> {
    import_pack(
        vault,
        MAIN,
        &ReadContext::default(),
        pack,
        &ScopeMapping::default(),
    )
}

#[test]
fn keys_travel_with_their_nodes_and_land_at_the_new_uids() {
    let (a_dir, b_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Vault::open(a_dir.path(), PersistMode::Buffer).unwrap();
    let b = Vault::open(b_dir.path(), PersistMode::Buffer).unwrap();
    // B already has other nodes, so the restored UIDs differ from A's.
    put(&b, vec![NewNode::public("nota", b"prima di tutto")], vec![]);
    put(
        &a,
        vec![
            keyed("arco-graph:decisione/solo-rust", "graph è solo Rust"),
            keyed(
                "arco-graph:regola/percorsi-relativi",
                "solo percorsi relativi",
            ),
            NewNode::public("nota", b"senza chiave"),
        ],
        vec![edge(1, "deriva_da", 0)],
    );
    let ctx = ReadContext::default();
    let pack = export_pack(&a, MAIN, None, &ctx, "conoscenza").unwrap();
    let json: Value = serde_json::from_slice(&pack).unwrap();
    let keys: Vec<Value> = json["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node.get("key").cloned().unwrap_or(Value::Null))
        .collect();
    assert_eq!(
        keys,
        [
            json!("arco-graph:decisione/solo-rust"),
            json!("arco-graph:regola/percorsi-relativi"),
            Value::Null
        ],
        "a node without key has no key field"
    );

    let imported = import(&b, &pack).unwrap();
    let view = b.snapshot_on(imported.branch, None).unwrap();
    let decision = view
        .node_by_key("arco-graph:decisione/solo-rust")
        .unwrap()
        .expect("key restored");
    let rule = view
        .node_by_key("arco-graph:regola/percorsi-relativi")
        .unwrap()
        .expect("key restored");
    assert_eq!(
        view.original(decision).unwrap().unwrap(),
        "graph è solo Rust".as_bytes()
    );
    assert_eq!(
        view.node_key(rule).unwrap().as_deref(),
        Some("arco-graph:regola/percorsi-relativi")
    );
    let native = view.native_snapshot().unwrap();
    assert!(
        native
            .edges
            .iter()
            .any(|e| e.source == rule && e.predicate == "deriva_da" && e.target == decision),
        "the edge joins the restored keyed nodes"
    );
    assert_eq!(
        native.keys.get(&decision).map(String::as_str),
        Some("arco-graph:decisione/solo-rust")
    );

    // Exported again from B, the keys are the same.
    let again: Value = serde_json::from_slice(
        &export_pack(&b, imported.branch, None, &ctx, "conoscenza").unwrap(),
    )
    .unwrap();
    let mut restored: Vec<String> = again["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|node| node["key"].as_str().map(str::to_owned))
        .collect();
    restored.sort();
    assert_eq!(
        restored,
        [
            "arco-graph:decisione/solo-rust",
            "arco-graph:regola/percorsi-relativi"
        ]
    );
}

#[test]
fn a_pack_without_keys_has_no_key_field() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    put(&vault, vec![NewNode::public("nota", b"x")], vec![]);
    let pack = export_pack(&vault, MAIN, None, &ReadContext::default(), "n").unwrap();
    assert!(
        !String::from_utf8(pack).unwrap().contains("\"key\":\"arco"),
        "no node key in a pack without keys"
    );
    let json: Value = serde_json::from_slice(
        &export_pack(&vault, MAIN, None, &ReadContext::default(), "n").unwrap(),
    )
    .unwrap();
    assert!(json["nodes"][0].get("key").is_none());
}

#[test]
fn a_key_taken_in_the_destination_or_of_the_wrong_form_is_refused_before_staging() {
    let (a_dir, b_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Vault::open(a_dir.path(), PersistMode::Buffer).unwrap();
    let b = Vault::open(b_dir.path(), PersistMode::Buffer).unwrap();
    put(
        &a,
        vec![keyed("arco-graph:decisione/doppia", "da A")],
        vec![],
    );
    put(
        &b,
        vec![keyed("arco-graph:decisione/doppia", "già in B")],
        vec![],
    );
    let ctx = ReadContext::default();
    let pack = export_pack(&a, MAIN, None, &ctx, "conoscenza").unwrap();
    let before = b.branches_for(&ctx).unwrap().len();
    let clash = import(&b, &pack);
    assert!(clash.is_err(), "a key taken in the destination is refused");
    assert_eq!(
        b.branches_for(&ctx).unwrap().len(),
        before,
        "no staging branch left"
    );

    let mut bad: Value = serde_json::from_slice(&pack).unwrap();
    bad["nodes"][0]["key"] = json!("senza forma");
    let wrong = import(&b, &serde_json::to_vec(&bad).unwrap());
    assert!(wrong.is_err(), "a key of the wrong form is refused");
    assert_eq!(
        b.branches_for(&ctx).unwrap().len(),
        before,
        "no staging branch left"
    );
}

/// E41, note 1 of vault-dev-01: a key held in the destination by a node the caller cannot see is
/// refused by the check before the staging branch, as a visible one, not by the batch after it.
#[test]
fn a_key_held_by_a_hidden_node_is_refused_before_staging_too() {
    let (a_dir, b_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Vault::open(a_dir.path(), PersistMode::Buffer).unwrap();
    let options = VaultOptions {
        main_branch_ring: Some(AccessRing::Operational),
        ..VaultOptions::default()
    };
    let b = Vault::open_with_options(b_dir.path(), PersistMode::Buffer, options).unwrap();
    put(
        &a,
        vec![keyed("arco-graph:decisione/riservata", "da A")],
        vec![],
    );
    let mut hidden = keyed("arco-graph:decisione/riservata", "in B, operativa");
    hidden.access_ring = AccessRing::Operational;
    put(&b, vec![hidden], vec![]);
    let ctx = ReadContext::default();
    let pack = export_pack(&a, MAIN, None, &ctx, "conoscenza").unwrap();
    let public = ReadContext {
        max_ring: AccessRing::Public,
        allowed_scopes: vec![],
    };
    assert_eq!(
        b.snapshot_for(MAIN, None, &public)
            .unwrap()
            .node_by_key("arco-graph:decisione/riservata")
            .unwrap(),
        None,
        "the caller does not see the node that holds the key"
    );
    let refused = import_pack(&b, MAIN, &public, &pack, &ScopeMapping::default())
        .map(|_| ())
        .expect_err("a key held by a hidden node is refused")
        .to_string();
    assert!(
        refused.contains("is already used in the destination"),
        "refused by the check before staging, not by the batch: {refused}"
    );
}
