//! K8 from the real entry points: `vault_backup` while notes are written, then
//! `restore-backup` into a new folder that is verified and holds what the backup held.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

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
