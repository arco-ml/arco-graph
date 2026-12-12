//! G11: a guard of `corpus_transaction` on a `corpus_select`. The writer compares the entities
//! the selection answers now with those it answered at the revision of its first page; if they
//! differ (a child born or gone), nothing is written and the conflict has the code and the text
//! of a document conflict, with the key `select:<kind>`.

use std::path::Path;

use serde_json::{Value, json};

use super::ken_release::Mcp;
use super::{TOKEN, http, start_http};

const DOCUMENT_CHANGED: i64 = -32010;

fn config(path: &Path) {
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,
            "field_indexes":["progetto","padre"]}},
        "sessions":{"plan":{
            "token_hash":blake3::hash(TOKEN.as_bytes()).to_hex().to_string(),
            "vaults":{"m":{"manage":true,"write":true}}
        }}
    });
    std::fs::write(path, config.to_string()).unwrap();
}

/// An element of a project; a child names its parent in the field `padre`.
fn element(name: &str, parent: Option<&str>, state: &str) -> Value {
    let key = format!("plan/elemento/{name}");
    json!({"document":{"key":key,"title":name,"ring":"Public","scope":0,
        "original":state.as_bytes(),"segments":[],"claims":[],
        "subject":{"kind":"elemento","name":name},
        "fields":{"progetto":"PRG-1","padre":parent,"stato":state}}})
}

fn rpc(address: &str, method: &str, params: Value) -> Value {
    let (status, reply) = http(
        address,
        Some(TOKEN),
        None,
        json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}),
    );
    assert_eq!(status, 200);
    reply.unwrap()
}

fn children_of(parent: &str) -> Value {
    json!({"kind":"elemento","where":{"all":[{"field":"progetto","equals":"PRG-1"},
        {"field":"padre","equals":parent}]}})
}

/// The first page of the children of E-1: the revision for the guard and the names.
fn read_children(address: &str) -> (u64, Vec<String>) {
    let mut select = children_of("E-1");
    select["vault"] = json!("m");
    let page = rpc(address, "corpus_select", select);
    let names = page["result"]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap().to_owned())
        .collect();
    (page["result"]["revision"].as_u64().unwrap(), names)
}

fn close_parent(address: &str, revision: u64) -> Value {
    rpc(
        address,
        "corpus_transaction",
        json!({"vault":"m",
            "guards":[{"select":children_of("E-1"),"revision":revision}],
            "operations":[element("E-1", None, "chiuso")]}),
    )
}

#[test]
fn closing_a_parent_sees_a_child_born_after_its_read_over_http() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let (_server, address) = start_http(&path);
    let setup = rpc(
        &address,
        "corpus_transaction",
        json!({"vault":"m","operations":[element("E-1", None, "aperto"),
            element("E-2", Some("E-1"), "aperto"), element("E-9", Some("E-8"), "aperto")]}),
    );
    assert!(setup.get("result").is_some(), "{setup}");

    // The closing gesture reads the children; meanwhile another client adds one.
    let (revision, names) = read_children(&address);
    assert_eq!(names, ["E-2"]);
    let born = rpc(
        &address,
        "corpus_transaction",
        json!({"vault":"m","operations":[element("E-3", Some("E-1"), "aperto")]}),
    );
    assert!(born.get("result").is_some(), "{born}");
    let refused = close_parent(&address, revision);
    assert_eq!(refused["error"]["code"], DOCUMENT_CHANGED, "{refused}");
    assert_eq!(
        refused["error"]["message"],
        "document select:elemento changed: active version is absent"
    );
    assert_eq!(
        refused["error"]["data"],
        json!({"conflict":"document_changed","key":"select:elemento","active":null,
            "guard":"select","revision":revision,"entered":1,"left":0})
    );
    let (_, names) = read_children(&address);
    assert_eq!(names, ["E-2", "E-3"], "the refused closing wrote nothing");
    let parent = rpc(
        &address,
        "corpus_document",
        json!({"vault":"m","key":"plan/elemento/E-1"}),
    );
    assert_eq!(
        parent["result"]["document"],
        setup["result"]["documents"][0]["document"]
    );

    // Read again: a change elsewhere (another parent's child) does not stop the closing.
    let (revision, _) = read_children(&address);
    let elsewhere = rpc(
        &address,
        "corpus_transaction",
        json!({"vault":"m","operations":[element("E-10", Some("E-8"), "aperto")]}),
    );
    assert!(elsewhere.get("result").is_some(), "{elsewhere}");
    let closed = close_parent(&address, revision);
    assert!(closed.get("result").is_some(), "{closed}");
}

#[test]
fn a_select_guard_is_declared_and_malformed_guards_are_refused() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let (_server, address) = start_http(&path);
    let mut mcp = Mcp::start(&path, "plan");
    let tools = mcp.send(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
    mcp.close();
    let transaction = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "corpus_transaction")
        .unwrap()
        .clone();
    let items = &transaction["inputSchema"]["properties"]["guards"]["items"];
    assert_eq!(items["properties"]["select"]["required"], json!(["kind"]));
    assert!(items["properties"]["revision"].is_object(), "{items}");

    let refuse = |guard: Value| {
        let reply = rpc(
            &address,
            "corpus_transaction",
            json!({"vault":"m","guards":[guard],"operations":[element("E-1", None, "aperto")]}),
        );
        reply["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    let both = refuse(json!({"key":"plan/x","expected":"absent",
        "select":{"kind":"elemento"},"revision":0}));
    assert!(
        both.contains("key and expected, or select and revision"),
        "{both}"
    );
    let half = refuse(json!({"select":{"kind":"elemento"}}));
    assert!(
        half.contains("key and expected, or select and revision"),
        "{half}"
    );
    let typo = refuse(json!({"select":{"kind":"elemento","limit":5},"revision":0}));
    assert!(typo.contains("unknown field `limit`"), "{typo}");
    let future = refuse(json!({"select":{"kind":"elemento"},"revision":999}));
    assert!(future.contains("after the head"), "{future}");
    let empty = refuse(json!({"select":{"kind":" "},"revision":0}));
    assert!(empty.contains("needs a kind"), "{empty}");
}
