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

/// G2: the write skew of plan-01 through MCP. A child is accepted while another call closes its
/// parent. Without a guard both land (the skew); with a guard on the parent the late call is
/// refused, names the parent and writes nothing. Guards count against the operations limit.
#[test]
fn a_guard_on_the_parent_closes_the_write_skew_over_mcp() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let mut mcp = Mcp::start(&path, "plan");
    let tools = mcp.send(json!({"jsonrpc":"2.0","id":98,"method":"tools/list"}));
    let transaction = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "corpus_transaction")
        .unwrap()
        .clone();
    assert_eq!(
        transaction["inputSchema"]["properties"]["guards"]["maxItems"],
        2
    );

    let parent = |key: &str, state: &str| {
        json!({"key":key,"title":key,"ring":"Public","scope":0,
            "original":state.as_bytes(),"segments":[],"claims":[]})
    };
    let open = |mcp: &mut Mcp, key: &str| {
        mcp.tool(
            "corpus_transaction",
            json!({"vault":"m","operations":[{"document":parent(key,"aperta"),"expected":"absent"}]}),
        )
        .unwrap()["documents"][0]["document"]
            .as_u64()
            .unwrap()
    };

    // Before: no guard. Both agents read P1 open; one closes it, the other accepts a child.
    let read = open(&mut mcp, "plan/storia/P1");
    mcp.tool(
        "corpus_transaction",
        json!({"vault":"m","operations":[{"document":parent("plan/storia/P1","chiusa"),"expected":read}]}),
    )
    .unwrap();
    let skew = mcp
        .tool(
            "corpus_transaction",
            json!({"vault":"m","operations":[{"document":row(1,"figlio di P1 accettato"),"expected":"absent"}]}),
        )
        .unwrap();
    assert_eq!(skew["written"], true, "without a guard the skew lands");

    // After: the same story on P2, with the parent guarded.
    let read = open(&mut mcp, "plan/storia/P2");
    let closed = mcp
        .tool(
            "corpus_transaction",
            json!({"vault":"m","operations":[{"document":parent("plan/storia/P2","chiusa"),"expected":read}]}),
        )
        .unwrap()["documents"][0]["document"]
        .as_u64()
        .unwrap();
    let read_doc = |mcp: &mut Mcp, key: &str| {
        mcp.tool("corpus_document", json!({"vault":"m","key":key}))
            .unwrap()
    };
    let before = read_doc(&mut mcp, "plan/none")["revision"].clone();
    let refused = mcp
        .tool(
            "corpus_transaction",
            json!({"vault":"m",
                "guards":[{"key":"plan/storia/P2","expected":read}],
                "operations":[{"document":row(2,"figlio di P2 accettato"),"expected":"absent"}]}),
        )
        .unwrap_err();
    assert_eq!(
        refused,
        format!("document plan/storia/P2 changed: active version is {closed}")
    );
    let after = read_doc(&mut mcp, "plan/registro/2");
    assert_eq!(after["revision"], before, "nothing written");
    assert_eq!(after["document"], Value::Null);

    // A guard that holds lets the write through; a guard is not a written document.
    let through = mcp
        .tool(
            "corpus_transaction",
            json!({"vault":"m",
                "guards":[{"key":"plan/storia/P2","expected":closed},{"key":"plan/regola/R","expected":"absent"}],
                "operations":[{"document":row(2,"figlio di P2 rifiutato, registrato")}]}),
        )
        .unwrap();
    assert_eq!(through["documents"].as_array().unwrap().len(), 1);

    // Operations and guards together stay within the limit (3 in this configuration).
    let crowded = mcp
        .tool(
            "corpus_transaction",
            json!({"vault":"m",
                "guards":[{"key":"plan/a","expected":"absent"},{"key":"plan/b","expected":"absent"}],
                "operations":[{"document":row(3,"x")},{"document":row(4,"y")}]}),
        )
        .unwrap_err();
    assert_eq!(crowded, "operations and guards together must be at most 3");
    mcp.close();
}

/// A guard sees what the call may read: a hidden document reads as absent, and a failed guard
/// does not tell its version.
#[test]
fn a_guard_reads_within_the_session_from_the_cli() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let hidden = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[{"document":task("S-1","Etzel","Operational")}]}),
    )["documents"][0]["document"]
        .as_u64()
        .unwrap();
    let public = json!({"max_ring":"Public","allowed_scopes":[]});
    let absent = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","context":public,
            "guards":[{"key":"plan/task/S-1","expected":"absent"}],
            "operations":[{"document":row(1,"a")}]}),
    );
    assert_eq!(absent["written"], true);
    let guessed = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","context":public,
            "guards":[{"key":"plan/task/S-1","expected":hidden}],
            "operations":[{"document":row(2,"b")}]}),
    );
    assert_eq!(
        guessed.trim(),
        "Error: document plan/task/S-1 changed: active version is absent"
    );
    let staff = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","guards":[{"key":"plan/task/S-1","expected":hidden}],
            "operations":[{"document":row(2,"b")}]}),
    );
    assert_eq!(staff["written"], true);
    let unknown = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","guards":[{"key":"plan/x","expected":"absent","oltre":1}],
            "operations":[{"document":row(3,"c")}]}),
    );
    assert!(unknown.starts_with("Error:"), "{unknown}");
}

fn numbered(text: &str) -> Value {
    json!({"document":{"key":"plan/registro/{n}","title":"riga {n}","ring":"Public","scope":0,
        "original":text.as_bytes(),"segments":[],"claims":[]},"sequence":"registro/arco-ken"})
}

fn sequence_page(config: &Path, vault: &str, name: &str, after: u64, limit: u64) -> Value {
    call(
        config,
        "plan",
        "corpus_sequence",
        json!({"vault":vault,"sequence":name,"after":after,"limit":limit}),
    )
}

fn numbers(page: &Value) -> Vec<(u64, String)> {
    page["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|doc| {
            (
                doc["number"].as_u64().unwrap(),
                doc["key"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_sequence_numbers_log_rows_reads_after_n_and_survives_export_restore_and_merge() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true},
                  "nuovo":{"path":"nuovo","durability":"buffer","create":true}},
        "sessions":{"plan":{"vaults":{"m":{"manage":true,"write":true},"nuovo":{"manage":true,"write":true}}}}
    });
    std::fs::write(&path, config.to_string()).unwrap();

    // A task and two numbered log rows in one transaction.
    let first = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[
            numbered("creato E-1"),
            {"document":task("E-1","Etzel","Public")},
            numbered("assegnato E-1")]}),
    );
    let docs = first["documents"].as_array().unwrap();
    assert_eq!(docs[0]["key"], "plan/registro/1");
    assert_eq!(docs[0]["number"], 1);
    assert_eq!(docs[0]["sequence"], "registro/arco-ken");
    assert!(docs[1].get("number").is_none());
    assert_eq!(docs[2]["key"], "plan/registro/2");
    assert_eq!(
        document(&path, "plan", "plan/registro/2")["title"],
        "riga 2"
    );

    // A refused transaction gives no number.
    call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[numbered("perso"),
            {"document":task("E-1","Ken","Public"),"expected":"absent"}]}),
    );
    let third = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[numbered("spostato E-1")]}),
    );
    assert_eq!(third["documents"][0]["number"], 3);

    // Rows after a number, in pages.
    let page = sequence_page(&path, "m", "registro/arco-ken", 0, 2);
    assert_eq!(
        numbers(&page),
        [(1, "plan/registro/1".into()), (2, "plan/registro/2".into())]
    );
    assert_eq!(page["next_after"], 2);
    let page = sequence_page(&path, "m", "registro/arco-ken", 2, 2);
    assert_eq!(numbers(&page), [(3, "plan/registro/3".into())]);
    assert!(page.get("next_after").is_none());
    // Older revision: only the rows numbered by then.
    let old = call(
        &path,
        "plan",
        "corpus_sequence",
        json!({"vault":"m","sequence":"registro/arco-ken","revision":docs[0]["revision"]}),
    );
    assert_eq!(numbers(&old).len(), 2);

    // Refusals.
    let error = call_error(
        &path,
        "plan",
        "corpus_sequence",
        json!({"vault":"m","sequence":"registro/arco-ken","limit":0}),
    );
    assert_eq!(
        error.trim(),
        "Error: sequence limit must be between 1 and 1000"
    );
    let mut fixed = numbered("x");
    fixed["document"]["key"] = json!("plan/registro/fisso");
    let error = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[fixed]}),
    );
    assert!(error.contains("a numbered document key must contain {n}"));

    // Export, restore in another vault, merge: the numbers continue in the namespace.
    let pack = folder.path().join("m.arcopack");
    let run = |args: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .arg("cli")
            .arg(&path)
            .arg("plan")
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    run(&["export", "m", "0", pack.to_str().unwrap(), "plan"]);
    let mapping = folder.path().join("mappa.json");
    std::fs::write(&mapping, r#"{"scopes":{}}"#).unwrap();
    let restored = run(&[
        "restore",
        "nuovo",
        "0",
        pack.to_str().unwrap(),
        mapping.to_str().unwrap(),
    ]);
    let name = restored["sequences"][0].as_str().unwrap().to_owned();
    assert!(name.ends_with("/registro/arco-ken"), "{restored}");
    let namespace = name.trim_end_matches("/registro/arco-ken").to_owned();
    call(
        &path,
        "plan",
        "branch_control",
        json!({"vault":"nuovo","action":"merge","branch":restored["branch"]}),
    );
    let page = sequence_page(&path, "nuovo", &name, 0, 10);
    assert_eq!(
        numbers(&page),
        [1, 2, 3].map(|n| (n, format!("{namespace}/plan/registro/{n}")))
    );
    let mut next = numbered("dopo il ripristino");
    next["sequence"] = json!(name);
    next["document"]["key"] = json!(format!("{namespace}/plan/registro/{{n}}"));
    let continued = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"nuovo","operations":[next]}),
    );
    assert_eq!(continued["documents"][0]["number"], 4);

    // MCP lists the sequence call and the sequence field.
    let mut mcp = Mcp::start(&path, "plan");
    let tools = mcp.send(json!({"jsonrpc":"2.0","id":99,"method":"tools/list"}));
    let tools = tools["result"]["tools"].as_array().unwrap();
    let sequence = tools
        .iter()
        .find(|tool| tool["name"] == "corpus_sequence")
        .unwrap();
    assert_eq!(
        sequence["inputSchema"]["required"],
        json!(["vault", "sequence"])
    );
    let transaction = tools
        .iter()
        .find(|tool| tool["name"] == "corpus_transaction")
        .unwrap();
    assert!(
        transaction["inputSchema"]["properties"]["operations"]["items"]["properties"]["sequence"]
            .is_object()
    );
    let reply = mcp
        .tool(
            "corpus_sequence",
            json!({"vault":"m","sequence":"registro/arco-ken","after":2}),
        )
        .unwrap();
    assert_eq!(numbers(&reply), [(3, "plan/registro/3".into())]);
    mcp.close();
}

/// A field corpus_transaction does not know is refused before anything is read or written: a
/// misspelt `guard` must not pass as a transaction without guards.
#[test]
fn an_unknown_transaction_field_is_refused_and_names_the_field() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let typo = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","guard":[{"key":"plan/storia/P","expected":"absent"}],
            "operations":[{"document":row(1,"a")}]}),
    );
    assert_eq!(
        typo.trim(),
        "Error: corpus_transaction does not take the field guard (it takes vault, branch, context, operations, guards)"
    );
    assert_eq!(
        document(&path, "plan", "plan/registro/1")["document"],
        Value::Null
    );
    // The known fields still work, the call context included.
    let fine = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","branch":0,"context":{"max_ring":"Public","allowed_scopes":[]},
            "guards":[],"operations":[{"document":row(1,"a")}]}),
    );
    assert_eq!(fine["written"], true);
}

/// G2b, note (1) of plan-01: a field the document does not know is refused too, in
/// corpus_transaction and in corpus_import, and nothing is written.
#[test]
fn an_unknown_document_field_is_refused_in_both_writes() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let mut typo = row(1, "a");
    typo["subjetc"] = json!({"kind":"compito","name":"E-1"});
    let in_transaction = call_error(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[{"document":typo.clone()}]}),
    );
    assert!(
        in_transaction.contains("unknown field `subjetc`"),
        "{in_transaction}"
    );
    let in_import = call_error(
        &path,
        "plan",
        "corpus_import",
        json!({"vault":"m","document":typo}),
    );
    assert!(in_import.contains("unknown field `subjetc`"), "{in_import}");
    assert_eq!(
        document(&path, "plan", "plan/registro/1")["document"],
        Value::Null
    );
}
