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

    // A list: one unknown key refuses it all, then both go with one report.
    for key in ["t1", "t2"] {
        call(
            &path,
            "ken",
            "corpus_import",
            note(key, "Marco vive a Roma", "Marco"),
        );
    }
    for (given, why) in [
        (
            json!({"vault":"m","keys":["t1","manca"]}),
            "unknown document key",
        ),
        (json!({"vault":"m","keys":[]}), "no document key"),
        (
            json!({"vault":"m","key":"t1","keys":["t2"]}),
            "either key or keys",
        ),
        (json!({"vault":"m"}), "either key or keys"),
    ] {
        let refused = call_error(&path, "ken", "corpus_purge", given);
        assert!(refused.contains(why), "{refused}");
    }
    let list = call(
        &path,
        "ken",
        "corpus_purge",
        json!({"vault":"m","keys":["t1","t2"]}),
    );
    assert_eq!(list["keys"], json!(["t1", "t2"]), "{list}");
    assert_eq!(list["documents"], 2, "{list}");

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

    // G13: `cli rebuild` copies only the live entries, so the rebuilt vault keeps the keys and
    // holds no byte of the note either, while the source still has it in its journal.
    assert_ne!(
        files_with(&folder.path().join("m"), SECRET.as_bytes()),
        Vec::<String>::new()
    );
    let rebuilt = folder.path().join("m-ricostruito");
    let output = cli(&path, &["rebuild", "m", rebuilt.to_str().unwrap()]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        files_with(&rebuilt, SECRET.as_bytes()),
        Vec::<String>::new()
    );
}

/// G4: a vault with `"keep_history": true` refuses corpus_purge and branch_control prune, even to
/// management. The document, its older versions and the head stay as they were; a vault without
/// the setting still purges and prunes.
#[test]
fn a_vault_that_keeps_history_refuses_purge_and_prune() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{
            "compiti":{"path":"compiti","durability":"buffer","create":true,"keep_history":true},
            "m":{"path":"m","durability":"buffer","create":true}
        },
        "sessions":{"ken":{"vaults":{
            "compiti":{"manage":true,"write":true},
            "m":{"manage":true,"write":true}
        }}}
    });
    std::fs::write(&path, config.to_string()).unwrap();
    let mut first = note("plan/task/E-1", "creato", "Ken");
    first["vault"] = json!("compiti");
    let old = call(&path, "ken", "corpus_import", first)["revision"]
        .as_u64()
        .unwrap();
    let mut second = note("plan/task/E-1", "preso", "Ken");
    second["vault"] = json!("compiti");
    let head = call(&path, "ken", "corpus_import", second)["revision"]
        .as_u64()
        .unwrap();

    let refused = call_error(
        &path,
        "ken",
        "corpus_purge",
        json!({"vault":"compiti","key":"plan/task/E-1"}),
    );
    assert_eq!(
        refused.trim(),
        "Error: corpus_purge is refused: vault compiti keeps its history (\"keep_history\": true)"
    );
    let pruned = call_error(
        &path,
        "ken",
        "branch_control",
        json!({"vault":"compiti","action":"prune","branch":0,"keep_last_revs":1,"keep_duration_ms":0}),
    );
    assert_eq!(
        pruned.trim(),
        "Error: branch_control prune is refused: vault compiti keeps its history (\"keep_history\": true)"
    );
    let now = call(
        &path,
        "ken",
        "corpus_document",
        json!({"vault":"compiti","key":"plan/task/E-1"}),
    );
    assert_eq!(now["version_revision"], head);
    assert_eq!(now["revision"], head, "the refusal wrote nothing");
    let before = call(
        &path,
        "ken",
        "corpus_document",
        json!({"vault":"compiti","key":"plan/task/E-1","revision":old}),
    );
    assert_eq!(
        before["version_revision"], old,
        "the older version is still there"
    );

    // The other vault, without the setting, purges as before.
    call(&path, "ken", "corpus_import", note("nota", "x", "Marco"));
    let purged = call(
        &path,
        "ken",
        "corpus_purge",
        json!({"vault":"m","key":"nota"}),
    );
    assert!(purged.is_object(), "{purged}");
    assert_eq!(
        call(
            &path,
            "ken",
            "corpus_document",
            json!({"vault":"m","key":"nota"})
        )["document"],
        Value::Null
    );
}

#[test]
fn keys_read_from_a_file_are_purged_together_or_not_at_all() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    call(&path, "ken", "vault_mount", json!({"vault":"m"}));
    for key in ["a", "b", "c"] {
        call(&path, "ken", "corpus_import", note(key, key, "Ada"));
    }
    let file = folder.path().join("purge.json");
    let parameters = format!("@{}", file.display());
    let purge = |user: &str| {
        Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .args([
                "cli",
                path.to_str().unwrap(),
                user,
                "call",
                "corpus_purge",
                &parameters,
            ])
            .output()
            .unwrap()
    };
    let exists = |key: &str| {
        !call(
            &path,
            "ken",
            "corpus_document",
            json!({"vault":"m","key":key}),
        )["document"]
            .is_null()
    };
    let refused = |user: &str, content: Option<&str>, reason: &str| {
        match content {
            Some(content) => std::fs::write(&file, content).unwrap(),
            None => assert!(!file.exists()),
        }
        let output = purge(user);
        let error = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(!output.status.success(), "{content:?}");
        assert!(error.contains(reason), "{content:?}: {error}");
        assert!(["a", "b", "c"].iter().all(|key| exists(key)), "{content:?}");
    };
    refused("ken", None, "parameters file");
    refused("ken", Some(""), "parameters file");
    refused(
        "ken",
        Some(r#"{"vault":"m","keys":["a","#),
        "parameters file",
    );
    refused("ken", Some(r#"{"vault":"m","keys":[]}"#), "no document key");
    refused(
        "ken",
        Some(r#"{"vault":"m","keys":["a","nope"]}"#),
        "unknown document key",
    );
    refused("scrittore", Some(r#"{"vault":"m","keys":["a"]}"#), "manag");

    std::fs::write(&file, "\u{feff}{\"vault\":\"m\",\"keys\":[\"a\",\"b\"]}").unwrap();
    let output = purge("ken");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["documents"], 2);
    assert!(!exists("a") && !exists("b") && exists("c"));
}

#[test]
fn the_reads_say_when_a_purge_has_removed_something() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    call(&path, "ken", "corpus_import", note("nota", "uno", "Marco"));
    call(&path, "ken", "corpus_import", note("altra", "due", "Marco"));
    let one = |key: &str| {
        call(
            &path,
            "ken",
            "corpus_document",
            json!({"vault":"m","key":key}),
        )
    };
    let many = || {
        let keys = json!({"vault":"m","keys":["nota","altra"]});
        call(&path, "ken", "corpus_documents", keys)
    };
    assert_eq!(one("nota")["purges"], 0);
    assert_eq!(many()["purges"], 0);
    let revision = one("nota")["revision"].clone();
    call(
        &path,
        "ken",
        "corpus_purge",
        json!({"vault":"m","key":"nota"}),
    );
    let after = one("nota");
    assert_eq!(after["document"], Value::Null, "{after}");
    assert_eq!(after["revision"], revision, "{after}");
    assert!(after["purges"].as_u64().unwrap() > 0, "{after}");
    assert_eq!(many()["purges"], after["purges"]);
}
