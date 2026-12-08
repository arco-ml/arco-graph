//! corpus_transaction, corpus_document and expected in corpus_import, from the CLI and MCP.
//! The scenario is the plan-01 trial: a task moved to another person together with its log row.

use std::path::Path;

use serde_json::{Value, json};

use super::ken_release::Mcp;
use super::{call, call_error};

fn config(path: &Path) {
    let config = json!({
        "limits":{"transaction_operations":3},
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,"main_branch_ring":"Operational"}},
        "sessions":{
            "plan":{"vaults":{"m":{"manage":true,"write":true,"context":{"max_ring":"Operational","allowed_scopes":[]}}}},
            "lettore":{"vaults":{"m":{}}}
        }
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn task(name: &str, person: &str, ring: &str) -> Value {
    let text = format!("{name}, assegnato a {person}");
    json!({"key": format!("plan/task/{name}"), "title": name, "ring": ring, "scope": 0,
        "original": text.as_bytes(),
        "segments": [{"text": text, "location": {"Lines": {"first": 1, "last": 1}}}],
        "claims": [
            {"subject":{"kind":"task","name":name},"predicate":"appartiene_a",
             "object":{"kind":"progetto","name":"arco-ken"},"segment":0},
            {"subject":{"kind":"task","name":name},"predicate":"affidato_a",
             "object":{"kind":"persona","name":person},"segment":0}]})
}

fn row(n: u64, text: &str) -> Value {
    json!({"key": format!("plan/registro/{n}"), "title": format!("riga {n}"), "ring": "Public",
        "scope": 0, "original": text.as_bytes(), "segments": [], "claims": []})
}

fn tasks_of(config: &Path, person: &str) -> Vec<String> {
    let reply = call(
        config,
        "plan",
        "corpus_entity_relations",
        json!({"vault":"m","entity":{"kind":"persona","name":person},
               "predicate":"affidato_a","direction":"Reverse"}),
    );
    reply["relations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|relation| relation["subject"]["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The head revision of main, as every read reports it.
fn head(config: &Path) -> u64 {
    document(config, "plan", "plan/none")["revision"]
        .as_u64()
        .unwrap()
}

fn document(config: &Path, session: &str, key: &str) -> Value {
    call(
        config,
        session,
        "corpus_document",
        json!({"vault":"m","key":key}),
    )
}

#[test]
fn a_transaction_writes_all_or_nothing_and_expected_stops_stale_writes() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);

    // Two tasks and a log row in one call: one revision, Etzel is one entity.
    let created = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[
            {"document":task("E-1","Etzel","Public"),"expected":"absent"},
            {"document":task("E-2","Etzel","Public"),"expected":"absent"},
            {"document":row(1,"creati E-1 ed E-2")}]}),
    );
    assert_eq!(created["written"], true);
    let revision = created["revision"].as_u64().unwrap();
    let documents = created["documents"].as_array().unwrap();
    assert_eq!(documents.len(), 3);
    for (doc, key) in documents
        .iter()
        .zip(["plan/task/E-1", "plan/task/E-2", "plan/registro/1"])
    {
        assert_eq!(doc["key"], key);
        assert_eq!(doc["revision"], revision);
        assert_eq!(doc["written"], true);
    }
    assert_eq!(head(&path), revision);
    assert_eq!(tasks_of(&path, "Etzel"), ["E-1", "E-2"]);

    // The active version reads by key, with the UID corpus_transaction returned.
    let e1 = document(&path, "plan", "plan/task/E-1");
    assert_eq!(e1["document"], documents[0]["document"]);
    assert_eq!(e1["version_revision"], revision);
    assert_eq!(e1["title"], "E-1");
    assert_eq!(e1["claims"], 2);
    let e1_uid = e1["document"].as_u64().unwrap();
    let row_uid = documents[2]["document"].as_u64().unwrap();
    assert_eq!(
        document(&path, "plan", "plan/task/none"),
        json!({"key":"plan/task/none","document":null,"revision":revision})
    );

    // The move fails halfway: the log row expects a stale version. Nothing is written.
    let error = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[
            {"document":task("E-1","Ken","Public"),"expected":e1_uid},
            {"document":row(1,"E-1 spostato"),"expected":row_uid + 1000}]}),
    );
    assert_eq!(
        error.trim(),
        format!("Error: document plan/registro/1 changed: active version is {row_uid}")
    );
    assert_eq!(head(&path), revision);
    assert_eq!(tasks_of(&path, "Etzel"), ["E-1", "E-2"]);
    assert!(tasks_of(&path, "Ken").is_empty());

    // corpus_import takes expected too: a stale version and a key that must be absent.
    let stale = call_error(
        &path,
        "plan",
        "corpus_import",
        json!({"vault":"m","document":task("E-2","Ken","Public"),"expected":1}),
    );
    assert!(stale.contains("document plan/task/E-2 changed: active version is"));
    let present = call_error(
        &path,
        "plan",
        "corpus_import",
        json!({"vault":"m","document":row(1,"di nuovo"),"expected":"absent"}),
    );
    assert_eq!(
        present.trim(),
        format!("Error: document plan/registro/1 changed: active version is {row_uid}")
    );

    // Without expected, corpus_import answers as in v0.5.0.
    let same = call(
        &path,
        "plan",
        "corpus_import",
        json!({"vault":"m","document":row(1,"creati E-1 ed E-2")}),
    );
    assert_eq!(
        same,
        json!({"document":row_uid,"revision":revision,"written":false,"claims":0})
    );

    // With the right versions the move and its log row land in one revision.
    let moved = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[
            {"document":task("E-1","Ken","Public"),"expected":e1_uid},
            {"document":row(1,"E-1 spostato"),"expected":row_uid},
            {"document":task("E-2","Etzel","Public")}]}),
    );
    let after = moved["revision"].as_u64().unwrap();
    assert!(after > revision);
    assert_eq!(moved["documents"][2]["written"], false);
    assert_eq!(moved["documents"][2]["revision"], revision);
    assert_eq!(tasks_of(&path, "Etzel"), ["E-2"]);
    assert_eq!(tasks_of(&path, "Ken"), ["E-1"]);
    let moved_uid = moved["documents"][0]["document"].as_u64().unwrap();
    assert_ne!(moved_uid, e1_uid);
    assert_eq!(
        document(&path, "plan", "plan/task/E-1")["document"],
        moved_uid
    );
    // The earlier version still reads at its revision.
    let old = call(
        &path,
        "plan",
        "corpus_document",
        json!({"vault":"m","key":"plan/task/E-1","revision":revision}),
    );
    assert_eq!(old["document"], e1_uid);

    // Nothing changes: no revision.
    let again = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[{"document":row(1,"E-1 spostato")}]}),
    );
    assert_eq!(again["written"], false);
    assert_eq!(head(&path), after);
}

#[test]
fn transactions_are_refused_whole_and_documents_stay_inside_the_session() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let operations =
        |n: u64| -> Vec<Value> { (1..=n).map(|i| json!({"document":row(i,"x")})).collect() };

    let too_many = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":operations(4)}),
    );
    assert_eq!(too_many.trim(), "Error: operations must be between 1 and 3");
    let none = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[]}),
    );
    assert_eq!(none.trim(), "Error: operations must be between 1 and 3");
    let twice = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[{"document":row(1,"a")},{"document":row(1,"b")}]}),
    );
    assert!(twice.contains("a document key appears twice in the transaction"));
    // The second document is invalid: the first is not written either.
    let mut invalid = row(2, "b");
    invalid["title"] = json!(" ");
    let error = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[{"document":row(1,"a")},{"document":invalid}]}),
    );
    assert!(error.contains("document key and title are required"));
    assert_eq!(
        document(&path, "plan", "plan/registro/1")["document"],
        Value::Null
    );
    let bad = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[{"document":row(1,"a"),"expected":"present"}]}),
    );
    assert!(bad.starts_with("Error:"));
    let read_only = call_error(
        &path,
        "lettore",
        "corpus_transaction",
        json!({"vault":"m","operations":operations(1)}),
    );
    assert!(read_only.contains("write permission required"));

    // An operational task: the public reader sees no document, the writer sees it.
    let written = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[{"document":task("S-1","Etzel","Operational")}]}),
    );
    assert_eq!(written["written"], true);
    assert_eq!(
        document(&path, "lettore", "plan/task/S-1")["document"],
        Value::Null
    );
    assert_eq!(
        document(&path, "plan", "plan/task/S-1")["document"],
        written["documents"][0]["document"]
    );
    // A call context narrows the writer: the document is outside it.
    let narrowed = call(
        &path,
        "plan",
        "corpus_document",
        json!({"vault":"m","key":"plan/task/S-1","context":{"max_ring":"Public","allowed_scopes":[]}}),
    );
    assert_eq!(narrowed["document"], Value::Null);
    let outside = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[{"document":task("S-2","Etzel","Operational")}],
               "context":{"max_ring":"Public","allowed_scopes":[]}}),
    );
    assert!(outside.contains("document classification is outside this context"));
}

#[test]
fn mcp_lists_the_new_tools_and_a_second_writer_with_the_same_version_loses() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let mut mcp = Mcp::start(&path, "plan");
    let tools = mcp.send(json!({"jsonrpc":"2.0","id":99,"method":"tools/list"}));
    let tools = tools["result"]["tools"].as_array().unwrap();
    let find = |name: &str| {
        tools
            .iter()
            .find(|tool| tool["name"] == name)
            .unwrap_or_else(|| panic!("{name} listed"))
            .clone()
    };
    let transaction = find("corpus_transaction");
    assert_eq!(
        transaction["inputSchema"]["properties"]["operations"]["maxItems"],
        3
    );
    assert_eq!(
        transaction["inputSchema"]["required"],
        json!(["vault", "operations"])
    );
    assert_eq!(
        find("corpus_document")["inputSchema"]["required"],
        json!(["vault", "key"])
    );
    assert!(find("corpus_import")["inputSchema"]["properties"]["expected"].is_object());

    let first = mcp
        .tool(
            "corpus_transaction",
            json!({"vault":"m","operations":[{"document":task("E-1","Etzel","Public")}]}),
        )
        .unwrap();
    let uid = first["documents"][0]["document"].as_u64().unwrap();
    assert_eq!(
        mcp.tool(
            "corpus_document",
            json!({"vault":"m","key":"plan/task/E-1"})
        )
        .unwrap()["document"],
        uid
    );
    // Two writers read the same version; the first write wins, the second gets the conflict.
    let ken = mcp
        .tool(
            "corpus_transaction",
            json!({"vault":"m","operations":[{"document":task("E-1","Ken","Public"),"expected":uid}]}),
        )
        .unwrap();
    let winner = ken["documents"][0]["document"].as_u64().unwrap();
    let late = mcp
        .tool(
            "corpus_transaction",
            json!({"vault":"m","operations":[{"document":task("E-1","Plan","Public"),"expected":uid}]}),
        )
        .unwrap_err();
    assert_eq!(
        late,
        format!("document plan/task/E-1 changed: active version is {winner}")
    );
    mcp.close();
}
