//! G13: `cli rebuild` from the real entry points. A vault with history is rebuilt entry by
//! entry; arco-graphd started on the copy answers the head, an old revision and a selection
//! exactly as the source did. A destination that exists and a vault held by a running service
//! are refused.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use super::{TOKEN, call, http, start_http};

fn config(path: &Path, vault: &str) {
    let config = json!({
        "vaults":{"m":{"path":vault,"durability":"buffer","create":true,
            "field_indexes":["progetto","padre"]}},
        "sessions":{"ken":{
            "token_hash":blake3::hash(TOKEN.as_bytes()).to_hex().to_string(),
            "vaults":{"m":{"manage":true,"write":true}}
        }}
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn element(name: &str, parent: Option<&str>, state: &str) -> Value {
    json!({"document":{"key":format!("plan/elemento/{name}"),"title":format!("{name} {state}"),
        "ring":"Public","scope":0,"original":state.as_bytes(),"segments":[],"claims":[],
        "subject":{"kind":"elemento","name":name},
        "fields":{"progetto":"PRG-1","padre":parent,"stato":state}}})
}

fn rebuild(config: &Path, destination: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["cli", config.to_str().unwrap(), "ken", "rebuild", "m"])
        .arg(destination)
        .output()
        .unwrap()
}

/// The reads compared before and after: documents at the head and at the first revision, with
/// originals, and the children of E-1.
fn reads(first: u64) -> Vec<(&'static str, Value)> {
    let keys = json!(["plan/elemento/E-1", "plan/elemento/E-2"]);
    vec![
        (
            "corpus_documents",
            json!({"vault":"m","keys":keys,"originals":true}),
        ),
        (
            "corpus_documents",
            json!({"vault":"m","keys":keys,"originals":true,"revision":first}),
        ),
        (
            "corpus_select",
            json!({"vault":"m","kind":"elemento",
            "where":{"field":"padre","equals":"E-1"}}),
        ),
    ]
}

#[test]
fn a_rebuilt_vault_answers_like_the_source_at_the_head_and_in_its_history() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path, "m");
    let first = call(
        &path,
        "ken",
        "corpus_transaction",
        json!({"vault":"m","operations":[
        element("E-1", None, "aperto"), element("E-2", Some("E-1"), "aperto")]}),
    );
    let first = first["revision"].as_u64().unwrap();
    call(
        &path,
        "ken",
        "corpus_transaction",
        json!({"vault":"m","operations":[
        element("E-1", None, "chiuso")]}),
    );
    let before: Vec<Value> = reads(first)
        .into_iter()
        .map(|(method, params)| call(&path, "ken", method, params))
        .collect();
    assert!(
        before[0].to_string().contains("E-1 chiuso"),
        "{}",
        before[0]
    );
    assert!(
        before[1].to_string().contains("E-1 aperto"),
        "{}",
        before[1]
    );

    // Refused while a service holds the vault (a service mounts it at its first call).
    let (server, address) = start_http(&path);
    let (status, _) = http(
        &address,
        Some(TOKEN),
        None,
        json!({"jsonrpc":"2.0","id":1,"method":"vault_status","params":{"vault":"m"}}),
    );
    assert_eq!(status, 200);
    let (status, _) = http(
        &address,
        Some(TOKEN),
        None,
        json!({"jsonrpc":"2.0","id":2,
        "method":"corpus_select","params":{"vault":"m","kind":"elemento"}}),
    );
    assert_eq!(status, 200);
    let held = rebuild(&path, &folder.path().join("copia"));
    assert!(
        !held.status.success(),
        "{}",
        String::from_utf8_lossy(&held.stdout)
    );
    eprintln!(
        "refused while held: {}",
        String::from_utf8_lossy(&held.stderr).trim()
    );
    assert!(!folder.path().join("copia").exists());
    drop(server);

    let out = rebuild(&path, &folder.path().join("copia"));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["ok"], json!(true), "{report}");
    assert_eq!(report["verify"]["ok"], json!(true), "{report}");

    // A destination that exists is refused and left as it is.
    let again = rebuild(&path, &folder.path().join("copia"));
    assert!(!again.status.success());
    assert!(
        String::from_utf8_lossy(&again.stderr).contains("the rebuild destination must not exist")
    );

    // The service on the copy answers the same, through HTTP.
    config(&path, "copia");
    let (_server, address) = start_http(&path);
    for ((method, params), expected) in reads(first).into_iter().zip(&before) {
        let (status, reply) = http(
            &address,
            Some(TOKEN),
            None,
            json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}),
        );
        assert_eq!(status, 200);
        assert_eq!(&reply.unwrap()["result"], expected, "{method}");
    }
}
