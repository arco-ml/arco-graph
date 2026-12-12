//! G3: a document that changed under a write is a JSON-RPC error with its own code and the key
//! and the active version in the data; in MCP the same data travel in `structuredContent`. The
//! message keeps the text of before, for the readers of the text.

use std::path::Path;

use serde_json::{Value, json};

use super::ken_release::Mcp;
use super::{TOKEN, http, start_http};

const DOCUMENT_CHANGED: i64 = -32010;

fn config(path: &Path) {
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true}},
        "sessions":{"plan":{
            "token_hash":blake3::hash(TOKEN.as_bytes()).to_hex().to_string(),
            "vaults":{"m":{"manage":true,"write":true}}
        }}
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn row(key: &str, text: &str) -> Value {
    json!({"key":key,"title":key,"ring":"Public","scope":0,"original":text.as_bytes(),
        "segments":[],"claims":[]})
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

#[test]
fn a_conflict_has_its_code_and_names_key_and_active_version_over_http() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let (_server, address) = start_http(&path);
    let written = rpc(
        &address,
        "corpus_import",
        json!({"vault":"m","document":row("plan/storia/P","aperta")}),
    );
    let active = written["result"]["document"].clone();
    assert!(active.is_u64(), "{written}");

    // expected on the written document.
    let changed = rpc(
        &address,
        "corpus_import",
        json!({"vault":"m","expected":"absent","document":row("plan/storia/P","chiusa")}),
    );
    assert_eq!(changed["error"]["code"], DOCUMENT_CHANGED, "{changed}");
    assert_eq!(
        changed["error"]["data"],
        json!({"conflict":"document_changed","key":"plan/storia/P","active":active})
    );
    assert_eq!(
        changed["error"]["message"],
        format!("document plan/storia/P changed: active version is {active}")
    );

    // A guard that does not hold, on a document that is there and on one that is not.
    let guarded = rpc(
        &address,
        "corpus_transaction",
        json!({"vault":"m","guards":[{"key":"plan/storia/P","expected":"absent"}],
            "operations":[{"document":row("plan/compito/F","figlio")}]}),
    );
    assert_eq!(guarded["error"]["code"], DOCUMENT_CHANGED, "{guarded}");
    assert_eq!(guarded["error"]["data"]["key"], "plan/storia/P");
    assert_eq!(guarded["error"]["data"]["active"], active);
    let absent = rpc(
        &address,
        "corpus_transaction",
        json!({"vault":"m","guards":[{"key":"plan/storia/Q","expected":active}],
            "operations":[{"document":row("plan/compito/F","figlio")}]}),
    );
    assert_eq!(absent["error"]["code"], DOCUMENT_CHANGED, "{absent}");
    assert_eq!(
        absent["error"]["data"],
        json!({"conflict":"document_changed","key":"plan/storia/Q","active":null})
    );
    assert!(
        absent["error"]["message"]
            .as_str()
            .unwrap()
            .ends_with("is absent")
    );

    // Any other refusal keeps -32000 and no data.
    let other = rpc(
        &address,
        "corpus_transaction",
        json!({"vault":"m","operations":[],"guard":[]}),
    );
    assert_eq!(other["error"]["code"], -32000, "{other}");
    assert!(other["error"].get("data").is_none());
}

#[test]
fn mcp_carries_the_conflict_in_structured_content() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let mut mcp = Mcp::start(&path, "plan");
    let active = mcp
        .tool(
            "corpus_import",
            json!({"vault":"m","document":row("plan/storia/P","aperta")}),
        )
        .unwrap()["document"]
        .clone();
    let reply = mcp.send(
        json!({"jsonrpc":"2.0","id":50,"method":"tools/call","params":{
        "name":"corpus_transaction","arguments":{"vault":"m",
        "guards":[{"key":"plan/storia/P","expected":"absent"}],
        "operations":[{"document":row("plan/compito/F","figlio")}]}}}),
    );
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert_eq!(
        reply["result"]["structuredContent"],
        json!({"conflict":"document_changed","key":"plan/storia/P","active":active})
    );
    assert_eq!(
        reply["result"]["content"][0]["text"],
        format!("document plan/storia/P changed: active version is {active}")
    );
    let other = mcp.send(
        json!({"jsonrpc":"2.0","id":51,"method":"tools/call","params":{
        "name":"corpus_document","arguments":{"vault":"m","key":7}}}),
    );
    assert_eq!(other["result"]["isError"], true);
    assert!(other["result"].get("structuredContent").is_none());
    mcp.close();
}
