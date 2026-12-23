//! K8 from the real entry points: `vault_backup` while notes are written, then
//! `restore-backup` into a new folder that is verified and holds what the backup held.

use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use std::io::Write;

use super::{call, call_error};

fn config(path: &Path, vault: &str) {
    let config = json!({
        "vaults":{ "m":{"path":vault,"durability":"buffer","create":true} },
        "sessions":{
            "ken":{"vaults":{"m":{"manage":true,"write":true}}},
            "scrittore":{"vaults":{"m":{"write":true}}}
        }
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn note(key: &str, text: &str) -> Value {
    json!({"vault":"m","document":{
        "key": key, "title": key, "ring": "Public", "scope": 0,
        "original": text.as_bytes(),
        "segments": [{"text": text, "location": {"Lines": {"first": 1, "last": 1}}}],
        "claims": []
    }})
}

#[test]
fn a_backup_is_restored_into_a_new_folder_with_what_it_held() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path, "m");
    call(&path, "ken", "corpus_import", note("prima", "ricetta uno"));
    assert!(
        call_error(&path, "scrittore", "vault_backup", json!({"vault":"m"}))
            .contains("management permission required")
    );

    let report = call(&path, "ken", "vault_backup", json!({"vault":"m"}));
    let id = report["id"].as_str().unwrap().to_owned();
    assert!(report["entries"].as_u64().unwrap() > 0, "{report}");
    call(&path, "ken", "corpus_import", note("dopo", "scritta dopo"));

    let restored = folder.path().join("restored");
    let run = |id: &str| {
        Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .args([
                "cli",
                path.to_str().unwrap(),
                "ken",
                "restore-backup",
                "m",
                id,
            ])
            .arg(&restored)
            .output()
            .unwrap()
    };
    let output = run(&id);
    assert!(output.status.success(), "{output:?}");
    // Never over an existing folder.
    assert!(!run(&id).status.success());

    let other = folder.path().join("other.json");
    config(&other, "restored");
    let read = |key: &str| {
        call(
            &other,
            "ken",
            "corpus_document",
            json!({"vault":"m","key":key}),
        )
    };
    assert_eq!(read("prima")["title"], "prima");
    assert!(read("dopo")["document"].is_null(), "{}", read("dopo"));
}

/// E-b3c1: on stdio a request sent after `vault_backup` is answered without waiting for the
/// copy, and at the end of the input the copy asked is still finished and answered.
#[test]
fn stdio_answers_other_requests_while_a_backup_runs() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path, "m");
    let mut server = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["stdio", path.to_str().unwrap(), "ken"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let tool = |id: u32, name: &str, arguments: Value| {
        json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":name,"arguments":arguments}})
    };
    let requests = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        tool(2, "vault_mount", json!({"vault":"m"})),
        // Something to copy, sent here: it is too long for a command line.
        tool(3, "corpus_import", note("peso", &"riga ".repeat(60_000))),
        tool(4, "vault_backup", json!({"vault":"m"})),
        tool(5, "vault_status", json!({"vault":"m"})),
    ];
    let mut input = server.stdin.take().unwrap();
    for request in requests {
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let output = server.wait_with_output().unwrap();
    assert!(output.status.success());
    let replies: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let ids: Vec<_> = replies.iter().map(|reply| reply["id"].as_u64()).collect();
    assert_eq!(
        ids,
        [Some(1), Some(2), Some(3), Some(5), Some(4)],
        "{replies:?}"
    );
    assert!(
        replies[4]["result"]["content"].is_array() && replies[4]["result"]["isError"] != true,
        "{replies:?}"
    );
}
