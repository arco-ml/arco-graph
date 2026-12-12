//! G7: corpus_sequence_restore recreates a sequence from rows written with their numbers
//! already in the key (a move from another store), so the next numbered transaction takes
//! `last + 1`. Management only; the refusals are those of the core.

use std::path::Path;

use serde_json::{Value, json};

use super::{call, call_error};

fn config(path: &Path) {
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true}},
        "sessions":{
            "plan":{"vaults":{"m":{"manage":true,"write":true}}},
            "scrittore":{"vaults":{"m":{"write":true}}}
        }
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn row(key: &str, text: &str) -> Value {
    json!({"key":key,"title":key,"ring":"Public","scope":0,"original":text.as_bytes(),
        "segments":[],"claims":[]})
}

/// Rows 3, 5 and 7 of an old log, written with their numbers and no sequence.
fn old_rows(path: &Path) {
    let operations: Vec<Value> = [3, 5, 7]
        .iter()
        .map(|n| json!({"document":row(&format!("plan/registro/{n}"), &format!("riga {n}"))}))
        .collect();
    call(
        path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":operations}),
    );
}

fn entries() -> Value {
    json!([{"number":3,"key":"plan/registro/3"},{"number":5,"key":"plan/registro/5"},
           {"number":7,"key":"plan/registro/7"}])
}

#[test]
fn a_restored_sequence_reads_in_number_order_and_the_next_row_takes_last_plus_one() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    old_rows(&path);

    let restored = call(
        &path,
        "plan",
        "corpus_sequence_restore",
        json!({"vault":"m","sequence":"plan/registro","last":7,"entries":entries()}),
    );
    assert_eq!(restored["sequence"], "plan/registro");
    assert_eq!(restored["last"], 7);
    assert_eq!(restored["entries"], 3);
    assert!(restored["revision"].as_u64().is_some(), "{restored}");

    let page = call(
        &path,
        "plan",
        "corpus_sequence",
        json!({"vault":"m","sequence":"plan/registro"}),
    );
    let numbers: Vec<(u64, String)> = page["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["number"].as_u64().unwrap(),
                d["key"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        numbers,
        [
            (3, "plan/registro/3"),
            (5, "plan/registro/5"),
            (7, "plan/registro/7")
        ]
        .map(|(n, k)| (n, k.to_owned()))
        .to_vec()
    );

    let next = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[{"document":row("plan/registro/{n}","riga nuova"),
            "sequence":"plan/registro"}]}),
    );
    assert_eq!(next["documents"][0]["number"], 8, "{next}");
    assert_eq!(next["documents"][0]["key"], "plan/registro/8");
}

#[test]
fn restore_refuses_what_the_core_refuses_and_needs_management() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    old_rows(&path);
    let restore = |user: &str, params: Value| {
        let mut p = json!({"vault":"m","sequence":"plan/registro"});
        for (name, value) in params.as_object().unwrap() {
            p[name] = value.clone();
        }
        call_error(&path, user, "corpus_sequence_restore", p)
    };

    let denied = restore("scrittore", json!({"last":7,"entries":entries()}));
    assert!(
        denied.contains("management permission required"),
        "{denied}"
    );

    let above = restore("plan", json!({"last":6,"entries":entries()}));
    assert!(above.contains("outside its counter"), "{above}");
    let zero = restore(
        "plan",
        json!({"last":7,"entries":[{"number":0,"key":"plan/registro/3"}]}),
    );
    assert!(zero.contains("outside its counter"), "{zero}");
    let missing = restore(
        "plan",
        json!({"last":9,"entries":[{"number":9,"key":"plan/registro/9"}]}),
    );
    assert!(missing.contains("missing document"), "{missing}");
    // Two entries with the same number: an ambiguous restore must not pass silently.
    let twice = restore(
        "plan",
        json!({"last":7,"entries":[{"number":3,"key":"plan/registro/3"},{"number":3,"key":"plan/registro/5"}]}),
    );
    assert!(twice.contains("sequence number 3 appears twice"), "{twice}");
    // One key under two numbers would put the same document twice in the sequence.
    let same_key = restore(
        "plan",
        json!({"last":7,"entries":[{"number":3,"key":"plan/registro/3"},{"number":5,"key":"plan/registro/3"}]}),
    );
    assert!(
        same_key.contains("key plan/registro/3 appears twice in entries"),
        "{same_key}"
    );
    // last 0 restores nothing, and the core would accept it again and again.
    let nothing = restore("plan", json!({"last":0,"entries":[]}));
    assert!(nothing.contains("last must be at least 1"), "{nothing}");
    let unknown = restore("plan", json!({"last":7,"entries":entries(),"oltre":1}));
    assert!(unknown.contains("unknown field"), "{unknown}");
    let unknown_entry = restore(
        "plan",
        json!({"last":7,"entries":[{"number":3,"key":"plan/registro/3","oltre":1}]}),
    );
    assert!(unknown_entry.contains("unknown field"), "{unknown_entry}");

    // None of the refusals created the sequence: the first good call still works, the second is refused.
    call(
        &path,
        "plan",
        "corpus_sequence_restore",
        json!({"vault":"m","sequence":"plan/registro","last":7,"entries":entries()}),
    );
    let again = restore("plan", json!({"last":7,"entries":entries()}));
    assert!(again.contains("already exists"), "{again}");
}
