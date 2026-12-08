//! corpus_purge from the real entry points: the CLI and MCP. A note written by mistake leaves
//! every head, revision, search and export; a rebuild from the export leaves no byte of it.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use super::{call, call_error};

const SECRET: &str = "zq7Wm4Kx9Rb2Tf8Hp3Nv";

fn config(path: &Path) {
    let config = json!({
        "vaults":{
            "m":{"path":"m","durability":"buffer","create":true},
            "nuovo":{"path":"nuovo","durability":"buffer","create":true}
        },
        "sessions":{
            "ken":{"vaults":{"m":{"manage":true,"write":true},"nuovo":{"manage":true,"write":true}}},
            "scrittore":{"vaults":{"m":{"write":true}}}
        }
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn note(key: &str, text: &str, person: &str) -> Value {
    json!({"vault":"m","document":{
        "key": key, "title": key, "ring": "Public", "scope": 0,
        "original": text.as_bytes(),
        "segments": [{"text": text, "location": {"Lines": {"first": 1, "last": 1}}}],
        "claims": [{"subject":{"kind":"persona","name":person},"predicate":"vive_a",
                    "object":{"kind":"luogo","name":"Roma"},"segment":0}]
    }})
}

fn cli(config: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["cli", config.to_str().unwrap(), "ken"])
        .args(args)
        .output()
        .unwrap()
}

fn files_with(folder: &Path, needle: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if std::fs::read(&path)
                .unwrap()
                .windows(needle.len())
                .any(|window| window == needle)
            {
                found.push(path.display().to_string());
            }
        }
    }
    found
}

#[test]
fn a_purged_note_leaves_every_read_and_a_rebuild_leaves_no_byte() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let person = format!("Persona {SECRET}");
    let first = call(
        &path,
        "ken",
        "corpus_import",
        note("nota", &format!("prima {SECRET}"), &person),
    );
    let (old, uid) = (
        first["revision"].as_u64().unwrap(),
        first["document"].clone(),
    );
    call(
        &path,
        "ken",
        "corpus_import",
        note("nota", &format!("seconda {SECRET}"), &person),
    );
    call(
        &path,
        "ken",
        "corpus_import",
        note("altra", "Marco vive a Roma", "Marco"),
    );

    // Writing is not enough to purge, and the tool takes no call context.
    let refused = call_error(
        &path,
        "scrittore",
        "corpus_purge",
        json!({"vault":"m","key":"nota"}),
    );
    assert!(
        refused.contains("management permission required"),
        "{refused}"
    );
    let refused = call_error(
        &path,
        "ken",
        "corpus_purge",
        json!({"vault":"m","key":"nota","context":{"max_ring":"Public","allowed_scopes":[]}}),
    );
    assert!(
        refused.contains("does not take a call context"),
        "{refused}"
    );

    let report = call(
        &path,
        "ken",
        "corpus_purge",
        json!({"vault":"m","key":"nota"}),
    );
    assert_eq!(report["documents"], 2, "{report}");
    assert_eq!(report["entities"], 1, "{report}");
    assert_eq!(report["kept_entities"], 1, "{report}");
    let again = call_error(
        &path,
        "ken",
        "corpus_purge",
        json!({"vault":"m","key":"nota"}),
    );
    assert!(again.contains("unknown document key"), "{again}");

    for revision in [Value::Null, json!(old)] {
        let view = json!({"vault":"m","branch":0,"revision":revision});
        let mut search = view.clone();
        search["query"] = json!(SECRET);
        search["include_native"] = json!(true);
        let hits = call(&path, "ken", "corpus_search", search);
        assert_eq!(hits.to_string().matches(SECRET).count(), 0, "{hits}");
        let mut relations = view.clone();
        relations["limit"] = json!(100);
        let rows = call(&path, "ken", "corpus_relations", relations);
        assert!(!rows.to_string().contains(SECRET), "{rows}");
    }
    let raw = call(
        &path,
        "ken",
        "get_raw_blob",
        json!({"vault":"m","branch":0,"revision":old,"uid":uid}),
    );
    assert_eq!(raw["bytes"], Value::Null, "{raw}");

    let verify = cli(&path, &["verify", "m"]);
    assert!(
        verify.status.success(),
        "{}",
        String::from_utf8_lossy(&verify.stderr)
    );

    // Export holds no byte of the note; a vault rebuilt from it holds none on disk.
    let pack = folder.path().join("m.arcopack");
    let output = cli(
        &path,
        &["export", "m", "0", pack.to_str().unwrap(), "prova"],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = std::fs::read(&pack).unwrap();
    assert!(
        !bytes
            .windows(SECRET.len())
            .any(|window| window == SECRET.as_bytes())
    );
    let mapping = folder.path().join("mappa.json");
    std::fs::write(&mapping, r#"{"scopes":{}}"#).unwrap();
    let output = cli(
        &path,
        &[
            "restore",
            "nuovo",
            "0",
            pack.to_str().unwrap(),
            mapping.to_str().unwrap(),
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let restored: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(restored["documents"], 1, "{restored}");
    assert_eq!(
        files_with(&folder.path().join("nuovo"), SECRET.as_bytes()),
        Vec::<String>::new()
    );
    let search = json!({"vault":"nuovo","branch":restored["branch"],"query":"Marco"});
    let hits = call(&path, "ken", "corpus_search", search);
    assert!(hits.to_string().contains("altra"), "{hits}");
}
