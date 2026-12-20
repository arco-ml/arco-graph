//! K1c: stable node keys from the real entry points. graph_put_batch takes a key per node, a key
//! already used is refused and nothing is written, graph_get_node reads by key or by UID and
//! names the key; a node without key answers as before.

use std::path::Path;

use serde_json::{Value, json};

use super::ken_release::Mcp;
use super::{call, call_error};

fn config(path: &Path) {
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true}},
        "sessions":{"agente":{"vaults":{"m":{"write":true,"manage":true}}}}
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn node(kind: &str, text: &str, key: Option<&str>) -> Value {
    let mut node =
        json!({"kind":kind,"original":text.as_bytes(),"access_ring":"Public","scope_id":0});
    if let Some(key) = key {
        node["key"] = json!(key);
    }
    node
}

fn batch(nodes: Vec<Value>) -> Value {
    json!({"vault":"m","batch":{"nodes":nodes,"edges":[]}})
}

#[test]
fn keys_are_written_refused_twice_and_read_from_the_cli() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let written = call(
        &path,
        "agente",
        "graph_put_batch",
        batch(vec![
            node(
                "decisione",
                "graph è solo Rust",
                Some("arco-graph:decisione/solo-rust"),
            ),
            node("nota", "senza chiave", None),
        ]),
    );
    let uids = written["nodes"].as_array().unwrap().clone();
    let revision = written["revision"].clone();

    let by_key = call(
        &path,
        "agente",
        "graph_get_node",
        json!({"vault":"m","key":"arco-graph:decisione/solo-rust"}),
    );
    assert_eq!(by_key["uid"], uids[0]);
    assert_eq!(by_key["node"]["kind"], "decisione");
    assert_eq!(by_key["node"]["key"], "arco-graph:decisione/solo-rust");
    let by_uid = call(
        &path,
        "agente",
        "graph_get_node",
        json!({"vault":"m","uid":uids[0]}),
    );
    assert_eq!(by_uid["node"]["key"], "arco-graph:decisione/solo-rust");
    // A node without key answers exactly as before.
    let plain = call(
        &path,
        "agente",
        "graph_get_node",
        json!({"vault":"m","uid":uids[1]}),
    );
    assert_eq!(
        plain,
        json!({"node":{"kind":"nota","status":"Extracted","horizon":0,"access_ring":"Public","scope_id":0}})
    );
    let missing = call(
        &path,
        "agente",
        "graph_get_node",
        json!({"vault":"m","key":"arco-graph:decisione/altra"}),
    );
    assert_eq!(missing, json!({"node":null,"uid":null}));

    let twice = call_error(
        &path,
        "agente",
        "graph_put_batch",
        batch(vec![node(
            "decisione",
            "di nuovo",
            Some("arco-graph:decisione/solo-rust"),
        )]),
    );
    assert!(twice.contains("node key already used"), "{twice}");
    let wrong = call_error(
        &path,
        "agente",
        "graph_put_batch",
        batch(vec![node("decisione", "x", Some("senza forma"))]),
    );
    assert!(wrong.contains("node key needs the form"), "{wrong}");
    let after = call(
        &path,
        "agente",
        "graph_put_batch",
        batch(vec![node("nota", "dopo", None)]),
    );
    assert_eq!(
        after["revision"].as_u64().unwrap(),
        revision.as_u64().unwrap() + 1,
        "the refused batches wrote nothing"
    );

    let both = call_error(
        &path,
        "agente",
        "graph_get_node",
        json!({"vault":"m","uid":uids[0],"key":"arco-graph:decisione/solo-rust"}),
    );
    assert!(both.contains("exactly one of uid and key"), "{both}");
    let none = call_error(&path, "agente", "graph_get_node", json!({"vault":"m"}));
    assert!(none.contains("exactly one of uid and key"), "{none}");
}

#[test]
fn mcp_lists_the_key_and_reads_a_node_by_key() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let mut mcp = Mcp::start(&path, "agente");
    let tools = mcp.send(json!({"jsonrpc":"2.0","id":97,"method":"tools/list"}));
    let get = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "graph_get_node")
        .unwrap()
        .clone();
    assert!(get["inputSchema"]["properties"]["key"].is_object());
    assert_eq!(get["inputSchema"]["required"], json!(["vault"]));

    let written = mcp
        .tool(
            "graph_put_batch",
            batch(vec![node(
                "regola",
                "solo percorsi relativi",
                Some("arco-graph:regola/percorsi-relativi"),
            )]),
        )
        .unwrap();
    let read = mcp
        .tool(
            "graph_get_node",
            json!({"vault":"m","key":"arco-graph:regola/percorsi-relativi"}),
        )
        .unwrap();
    assert_eq!(read["uid"], written["nodes"][0]);
    assert_eq!(read["node"]["key"], "arco-graph:regola/percorsi-relativi");
    mcp.close();
}
