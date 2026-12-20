//! K2: the shared zone of a project from the real entry points. In a vault with
//! `"shared_zone": true` a document, a node or a branch above Operational is refused, over the
//! CLI and over MCP stdio, with a text that names the shared zone; the operational vault of the
//! same project takes them as before. A shared zone with a main branch above Operational does
//! not mount.

use std::path::Path;

use serde_json::{Value, json};

use super::ken_release::Mcp;
use super::{TOKEN, call, call_error, http, start_http};

const SHARED_ZONE_RING: i64 = -32011;

const SHARED: &str = "arco-graph.condivisa";

fn config(path: &Path, shared_main: &str) {
    let config = json!({
        "vaults":{
            "arco-graph":{"path":"operativa","durability":"buffer","create":true,
                "main_branch_ring":"Secret"},
            SHARED:{"path":"condivisa","durability":"buffer","create":true,
                "main_branch_ring":shared_main,"shared_zone":true}
        },
        "sessions":{"agente":{"token_hash":blake3::hash(TOKEN.as_bytes()).to_hex().to_string(),"vaults":{
            "arco-graph":{"write":true,"manage":true,"all_scopes":true,
                "context":{"max_ring":"Secret","allowed_scopes":[]}},
            SHARED:{"write":true,"manage":true,"all_scopes":true,
                "context":{"max_ring":"Secret","allowed_scopes":[]}}
        }}}
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn document(vault: &str, key: &str, ring: &str) -> Value {
    json!({"vault":vault,"document":{"key":key,"title":key,"ring":ring,"scope":0,
        "original":key.as_bytes(),"segments":[],"claims":[]}})
}

fn node(vault: &str, ring: &str) -> Value {
    json!({"vault":vault,"batch":{"nodes":[{"kind":"decisione","original":b"solo rust",
        "access_ring":ring,"scope_id":0}],"edges":[]}})
}

#[test]
fn a_shared_zone_refuses_rings_above_operational_from_the_cli_and_mcp() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path, "Operational");

    // CLI: documents.
    for ring in ["Public", "Operational"] {
        call(
            &path,
            "agente",
            "corpus_import",
            document(SHARED, &format!("arco-graph:decisione/{ring}"), ring),
        );
    }
    for ring in ["Coordination", "Secret"] {
        let error = call_error(
            &path,
            "agente",
            "corpus_import",
            document(SHARED, "arco-graph:x/y", ring),
        );
        assert_eq!(
            error.trim(),
            format!(
                "Error: shared zone: ring {ring} is refused, a shared zone accepts only Public and Operational"
            )
        );
        // The operational vault of the project takes them as before.
        call(
            &path,
            "agente",
            "corpus_import",
            document("arco-graph", &format!("stato/{ring}"), ring),
        );
    }
    let absent = call(
        &path,
        "agente",
        "corpus_document",
        json!({"vault":SHARED,"key":"arco-graph:x/y",
        "context":{"max_ring":"Secret","allowed_scopes":[]}}),
    );
    assert_eq!(absent["document"], Value::Null, "{absent}");

    // JSON-RPC over HTTP: the refusal has its own code and names the ring in the data.
    {
        let (_server, address) = start_http(&path);
        let (status, reply) = http(
            &address,
            Some(TOKEN),
            None,
            json!({"jsonrpc":"2.0","id":1,
            "method":"corpus_import","params":document(SHARED, "arco-graph:x/y", "Secret")}),
        );
        assert_eq!(status, 200);
        let error = &reply.unwrap()["error"];
        assert_eq!(error["code"], SHARED_ZONE_RING, "{error}");
        assert_eq!(
            error["data"],
            json!({"refused":"shared_zone","ring":"Secret"})
        );
        assert!(
            error["message"]
                .as_str()
                .unwrap()
                .starts_with("shared zone: ring Secret is refused")
        );
    }

    // MCP stdio: nodes and branches; the data travel in structuredContent.
    let mut mcp = Mcp::start(&path, "agente");
    mcp.tool("graph_put_batch", node(SHARED, "Operational"))
        .unwrap();
    for ring in ["Coordination", "Secret"] {
        let reply = mcp.send(json!({"jsonrpc":"2.0","id":100,"method":"tools/call",
            "params":{"name":"graph_put_batch","arguments":node(SHARED, ring)}}));
        assert_eq!(reply["result"]["isError"], true);
        assert_eq!(
            reply["result"]["structuredContent"],
            json!({"refused":"shared_zone","ring":ring})
        );
        let error = mcp.tool("graph_put_batch", node(SHARED, ring)).unwrap_err();
        assert!(
            error.contains(&format!("shared zone: ring {ring} is refused")),
            "{error}"
        );
        let error = mcp
            .tool(
                "branch_control",
                json!({"vault":SHARED,"action":"fork","branch":0,
                "name":"conflitto/x","premise":"in arrivo","policy":{"ring":ring,"scopes":[]}}),
            )
            .unwrap_err();
        assert!(
            error.contains(&format!("shared zone: ring {ring} is refused")),
            "{error}"
        );
        mcp.tool("graph_put_batch", node("arco-graph", ring))
            .unwrap();
    }
    mcp.tool(
        "branch_control",
        json!({"vault":SHARED,"action":"fork","branch":0,
        "name":"conflitto/arco-graph:decisione/Operational","premise":"in arrivo",
        "policy":{"ring":"Operational","scopes":[]}}),
    )
    .unwrap();
    mcp.close();

    // A pack of the operational vault, which holds Secret, does not land in the shared zone.
    let pack = folder.path().join("operativa.arcopack");
    let cli = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .args(["cli", path.to_str().unwrap(), "agente"])
            .args(args)
            .output()
            .unwrap()
    };
    let out = cli(&[
        "export",
        "arco-graph",
        "0",
        pack.to_str().unwrap(),
        "arco-graph",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mapping = folder.path().join("mappa.json");
    std::fs::write(&mapping, r#"{"scopes":{}}"#).unwrap();
    let out = cli(&[
        "restore",
        SHARED,
        "0",
        pack.to_str().unwrap(),
        mapping.to_str().unwrap(),
    ]);
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        error.contains("shared zone: ring Secret is refused"),
        "{error}"
    );
}

#[test]
fn a_shared_zone_with_a_main_branch_above_operational_does_not_mount() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path, "Coordination");
    let error = call_error(
        &path,
        "agente",
        "corpus_import",
        document(SHARED, "arco-graph:x/y", "Public"),
    );
    assert!(
        error.contains("shared zone: ring Coordination is refused"),
        "{error}"
    );
    call(
        &path,
        "agente",
        "corpus_import",
        document("arco-graph", "stato/x", "Public"),
    );
}

/// E-94e0b29d0a08: a vault that already holds a Secret document does not mount as a shared zone,
/// over the CLI and HTTP, and the error names it; as an operational vault it opens as before.
#[test]
fn a_vault_with_secret_documents_does_not_mount_as_a_shared_zone() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let write = |zone: bool| {
        let mut entry = json!({"path":"m","durability":"buffer","create":true,
            "main_branch_ring": if zone { "Operational" } else { "Secret" }});
        if zone {
            entry["shared_zone"] = json!(true);
        }
        let config = json!({"vaults":{"m":entry},
            "sessions":{"agente":{"token_hash":blake3::hash(TOKEN.as_bytes()).to_hex().to_string(),
                "vaults":{"m":{"write":true,"manage":true,"all_scopes":true,
                "context":{"max_ring":"Secret","allowed_scopes":[]}}}},
            "lettore":{"vaults":{"m":{}}}}});
        std::fs::write(&path, config.to_string()).unwrap();
    };
    write(false);
    call(
        &path,
        "agente",
        "corpus_import",
        document("m", "riservato/uno", "Secret"),
    );
    call(
        &path,
        "agente",
        "corpus_import",
        document("m", "pubblico/uno", "Public"),
    );
    // A node, not a document, above Operational counts too (vault-01: Coordination, not only Secret).
    let mut coordination = node("m", "Coordination");
    coordination["batch"]["nodes"][0]["key"] = json!("arco-graph:decisione/coordinamento");
    call(&path, "agente", "graph_put_batch", coordination);

    write(true);
    // Without management the caller learns how many there are, not their names.
    let error = call_error(
        &path,
        "lettore",
        "corpus_document",
        json!({"vault":"m","key":"pubblico/uno"}),
    );
    assert!(
        error.contains("holds 2 documents or nodes above Operational"),
        "{error}"
    );
    assert!(
        !error.contains("riservato") && !error.contains("the first"),
        "{error}"
    );
    let error = call_error(
        &path,
        "agente",
        "corpus_document",
        json!({"vault":"m","key":"pubblico/uno"}),
    );
    assert!(
        error.contains("holds 2 documents or nodes above Operational"),
        "{error}"
    );
    assert!(error.contains("\"riservato/uno\""), "{error}");
    assert!(
        error.contains("\"arco-graph:decisione/coordinamento\""),
        "{error}"
    );
    {
        let (_server, address) = start_http(&path);
        let (status, reply) = http(
            &address,
            Some(TOKEN),
            None,
            json!({"jsonrpc":"2.0","id":1,
            "method":"corpus_document","params":{"vault":"m","key":"pubblico/uno"}}),
        );
        assert_eq!(status, 200);
        let error = &reply.unwrap()["error"];
        assert_eq!(error["code"], SHARED_ZONE_RING, "{error}");
        assert_eq!(
            error["data"],
            json!({"refused":"shared_zone","above":2,"first":["riservato/uno","arco-graph:decisione/coordinamento"]})
        );
    }

    write(false);
    let read = call(
        &path,
        "agente",
        "corpus_document",
        json!({"vault":"m","key":"riservato/uno",
        "context":{"max_ring":"Secret","allowed_scopes":[]}}),
    );
    assert_eq!(read["key"], "riservato/uno", "{read}");
    assert_eq!(read["ring"], "Secret", "{read}");
}
