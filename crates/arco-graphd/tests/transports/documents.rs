//! G9: corpus_documents reads many keys in one call, in one view: for each key what
//! corpus_document gives (active version, title, subject and fields), the original when asked,
//! and null for a key that is absent or that the session does not see.

use std::path::Path;

use base64::Engine;
use serde_json::{Value, json};

use super::{call, call_error};

fn config(path: &Path) {
    let config = json!({
        "limits":{"transaction_operations":4},
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,
            "main_branch_ring":"Operational","field_indexes":["stato"]}},
        "sessions":{"plan":{"vaults":{"m":{"manage":true,"write":true,
            "context":{"max_ring":"Operational","allowed_scopes":[]}}}}}
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn doc(key: &str, text: &str, ring: &str) -> Value {
    json!({"key":key,"title":format!("titolo di {key}"),"ring":ring,"scope":0,
        "original":text.as_bytes(),"segments":[],"claims":[]})
}

fn write(path: &Path) {
    let mut task = doc("plan/elemento/E-1", "{\"stato\":\"aperto\"}", "Public");
    task["subject"] = json!({"kind":"elemento","name":"E-1"});
    task["fields"] = json!({"stato":"aperto"});
    call(
        path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[
            {"document":task},
            {"document":doc("plan/storia/E-1","[passo 1]","Public")},
            {"document":doc("plan/riservato","solo operativo","Operational")}]}),
    );
}

fn one(path: &Path, key: &str, extra: Value) -> Value {
    let mut params = json!({"vault":"m","key":key});
    for (name, value) in extra.as_object().unwrap() {
        params[name] = value.clone();
    }
    call(path, "plan", "corpus_document", params)
}

#[test]
fn many_keys_in_one_view_answer_like_corpus_document_in_the_order_asked() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    write(&path);

    let keys = ["plan/storia/E-1", "plan/manca", "plan/elemento/E-1"];
    let many = call(
        &path,
        "plan",
        "corpus_documents",
        json!({"vault":"m","keys":keys}),
    );
    let rows = many["documents"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{many}");
    let revision = many["revision"].as_u64().unwrap();
    for (row, key) in rows.iter().zip(keys) {
        let single = one(&path, key, json!({}));
        assert_eq!(row["key"], key);
        assert_eq!(row["document"], single["document"], "{key}");
        assert_eq!(single["revision"].as_u64().unwrap(), revision);
        if !single["document"].is_null() {
            for field in ["title", "version_revision", "ring", "scope", "claims"] {
                assert_eq!(row[field], single[field], "{key} {field}");
            }
        }
        assert!(row.get("original_base64").is_none(), "{row}");
    }
    assert!(rows[1]["document"].is_null());
    assert_eq!(rows[2]["subject"], json!({"kind":"elemento","name":"E-1"}));
    assert_eq!(rows[2]["fields"], json!({"stato":"aperto"}));

    let with = call(
        &path,
        "plan",
        "corpus_documents",
        json!({"vault":"m","keys":keys,"originals":true}),
    );
    let original = |row: &Value| {
        base64::engine::general_purpose::STANDARD
            .decode(row["original_base64"].as_str().unwrap())
            .unwrap()
    };
    assert_eq!(original(&with["documents"][0]), b"[passo 1]");
    assert!(with["documents"][1].get("original_base64").is_none());
    assert_eq!(original(&with["documents"][2]), b"{\"stato\":\"aperto\"}");
}

#[test]
fn a_hidden_key_reads_as_absent_and_the_call_has_its_limits() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    write(&path);

    let public = json!({"context":{"max_ring":"Public","allowed_scopes":[]}});
    let mut params =
        json!({"vault":"m","keys":["plan/riservato","plan/storia/E-1"],"originals":true});
    params["context"] = public["context"].clone();
    let narrowed = call(&path, "plan", "corpus_documents", params);
    assert!(narrowed["documents"][0]["document"].is_null(), "{narrowed}");
    assert!(narrowed["documents"][0].get("original_base64").is_none());
    assert!(one(&path, "plan/riservato", public)["document"].is_null());
    assert!(!narrowed["documents"][1]["document"].is_null());

    let too_many = call_error(
        &path,
        "plan",
        "corpus_documents",
        json!({"vault":"m","keys":["a","b","c","d","e"]}),
    );
    assert!(
        too_many.contains("keys must be between 1 and 4"),
        "{too_many}"
    );
    let none = call_error(
        &path,
        "plan",
        "corpus_documents",
        json!({"vault":"m","keys":[]}),
    );
    assert!(none.contains("keys must be between 1 and 4"), "{none}");
    let unknown = call_error(
        &path,
        "plan",
        "corpus_documents",
        json!({"vault":"m","keys":["a"],"original":true}),
    );
    assert!(
        unknown.contains("corpus_documents does not take the field original"),
        "{unknown}"
    );
}
