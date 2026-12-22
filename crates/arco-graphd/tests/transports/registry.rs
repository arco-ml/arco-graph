//! Safety net for restructuring the service: the MCP catalog stays byte for byte the same, and
//! every call keeps the permission it needs.
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use super::{call, call_error, fixture};

const CATALOG: &str = "tests/fixtures/tools-list.json";

fn tools_list(config: &std::path::Path) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["stdio", config.to_str().unwrap(), "staff"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    for message in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    ] {
        writeln!(input, "{message}").unwrap();
    }
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    line.clear();
    output.read_line(&mut line).unwrap();
    drop(input);
    child.wait().unwrap();
    serde_json::from_str::<Value>(&line).unwrap()["result"].clone()
}

#[test]
fn the_mcp_catalog_is_unchanged() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("server.json");
    fixture(&config);
    let actual = serde_json::to_string_pretty(&tools_list(&config)).unwrap() + "\n";
    let expected = std::fs::read_to_string(CATALOG)
        .unwrap()
        .replace("\r\n", "\n");
    if actual != expected {
        let written = temp.keep().join("tools-list.actual.json");
        std::fs::write(&written, &actual).unwrap();
        panic!(
            "tools/list differs from {CATALOG}; actual written to {}",
            written.display()
        );
    }
}

/// Write and management calls, as the service checks them today.
const WRITE: &[&str] = &[
    "graph_put_batch",
    "graph_update_node",
    "graph_index_motif",
    "corpus_import",
    "corpus_transaction",
];

#[test]
fn every_call_keeps_its_permission() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("server.json");
    fixture(&config);
    call(&config, "staff", "vault_mount", json!({"vault":"alpha"}));
    let names: Vec<String> = tools_list(&config)["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect();
    // Well-formed requests for the calls whose parameters are read before the check.
    let manage = [
        ("vault_mount", json!({"vault":"alpha"})),
        ("vault_unmount", json!({"vault":"alpha"})),
        ("vault_pack_originals", json!({"vault":"alpha"})),
        ("corpus_purge", json!({"vault":"alpha","key":"k"})),
        ("vault_backup", json!({"vault":"alpha"})),
        ("vault_set_project", json!({"vault":"alpha","project":"p"})),
        (
            "corpus_sequence_restore",
            json!({"vault":"alpha","sequence":"s","last":1,"entries":[]}),
        ),
        ("scope_register", json!({"vault":"alpha","name":"s"})),
        (
            "branch_control",
            json!({"vault":"alpha","action":"prune","branch":0,"keep_last_revs":1,"keep_duration_ms":0}),
        ),
    ];
    for (method, params) in &manage {
        let error = call_error(&config, "visitor", method, params.clone());
        assert!(
            error.contains("management permission required"),
            "{method}: {error}"
        );
    }
    for method in WRITE {
        let error = call_error(&config, "visitor", method, json!({"vault":"alpha"}));
        assert!(
            error.contains("write permission required"),
            "{method}: {error}"
        );
    }
    for action in [
        json!({"action":"fork","branch":0,"name":"n","premise":"p"}),
        json!({"action":"merge","branch":1}),
        json!({"action":"discard","branch":1,"outcome":"o"}),
        json!({"action":"pin","branch":0,"revision":0}),
    ] {
        let mut params = action.clone();
        params["vault"] = json!("alpha");
        let error = call_error(&config, "visitor", "branch_control", params);
        assert!(
            error.contains("write permission required"),
            "{action}: {error}"
        );
    }
    // Every other call reads: no permission refusal, whatever else is wrong with the request.
    for name in &names {
        if WRITE.contains(&name.as_str()) || manage.iter().any(|(m, _)| m == name) {
            continue;
        }
        let output = super::cli_output(&config, "visitor", name, json!({"vault":"alpha"}));
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(!text.contains("permission required"), "{name}: {text}");
    }
    // No call reaches a vault the session is not granted.
    for name in &names {
        let error = call_error(&config, "visitor", name, json!({"vault":"beta"}));
        assert!(error.contains("vault not authorized"), "{name}: {error}");
    }
    assert_eq!(names.len(), 37);
}
