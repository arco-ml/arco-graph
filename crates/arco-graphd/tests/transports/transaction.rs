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
        json!({"key":"plan/task/none","document":null,"revision":revision,"purges":0})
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

fn numbered_page(key: &str, text: &str) -> Value {
    json!({"document":{"key":key,"title":key,"ring":"Public","scope":0,
        "original":text.as_bytes(),"segments":[],"claims":[]},
        "document_format":"markdown","sequence":"registro/note"})
}

fn page(vault: &str, key: &str, text: &str) -> Value {
    json!({"vault":vault,"document_format":"markdown","document":{"key":key,"title":key,
        "ring":"Public","scope":0,"original":text.as_bytes(),"segments":[],"claims":[]}})
}

fn link_targets(config: &Path, vault: &str, source: &str) -> Vec<String> {
    let reply = call(
        config,
        "plan",
        "corpus_document_links",
        json!({"vault":vault,"source_key":source,"limit":100}),
    );
    let mut found: Vec<String> = reply["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|link| format!("{}:{}", link["line"], link["target_key"].as_str().unwrap()))
        .collect();
    found.sort();
    found
}

/// R-015: a numbered Markdown page is found by its number. Its wiki alias and the targets
/// resolved from a numbered folder had `{n}`, so `[[1-nota]]` found nothing.
#[test]
fn a_numbered_markdown_page_has_the_alias_and_links_of_its_final_key() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true},
                  "n":{"path":"n","durability":"buffer","create":true}},
        "sessions":{"plan":{"vaults":{"m":{"manage":true,"write":true},"n":{"manage":true,"write":true}}}}
    });
    std::fs::write(&path, config.to_string()).unwrap();
    let nota = "# Nota\n";
    let indice = "# Indice\nVedi [l'allegato](allegato.md).\n";
    // E71 (revisore-01): a link whose own text has {n} keeps it, as from the final key.
    let manuale = "# Manuale\nVedi [quello](../{n}/target.md).\nE [questo](target.md).\nE [codificato](../%7Bn%3A0%7D/target.md).\n";
    // E71, second round (revisore-01): a key that already holds a would-be placeholder.
    let guida = "# Guida\nVedi [codificato](../%7Bn%3A1%7D/target.md).\n";
    let fonte = "# Fonte\nVedi [[1-nota]].\nE [la nota](1-nota.md).\n";
    // In m the two pages are numbered; in n the same pages are written at their final keys.
    for (key, text) in [
        ("registro/{n}-nota.md", nota),
        ("registro/{n}/indice.md", indice),
        ("manuale/{n}/indice.md", manuale),
        ("guida/{n}/{n:0}/indice.md", guida),
    ] {
        call(
            &path,
            "plan",
            "corpus_transaction",
            json!({"vault":"m","operations":[numbered_page(key, text)]}),
        );
    }
    for (key, text) in [
        ("registro/1-nota.md", nota),
        ("registro/2/indice.md", indice),
        ("manuale/3/indice.md", manuale),
        ("guida/4/{n:0}/indice.md", guida),
    ] {
        call(&path, "plan", "corpus_import", page("n", key, text));
    }
    for vault in ["m", "n"] {
        for (key, text) in [
            ("registro/2/allegato.md", "# Allegato\n"),
            ("registro/fonte.md", fonte),
            ("manuale/{n}/target.md", "# Letterale\n"),
            ("manuale/3/target.md", "# Numerato\n"),
            ("manuale/{n:0}/target.md", "# Codificato\n"),
            ("guida/4/{n:1}/target.md", "# Guida\n"),
        ] {
            call(&path, "plan", "corpus_import", page(vault, key, text));
        }
    }
    for vault in ["m", "n"] {
        assert_eq!(
            link_targets(&path, vault, "registro/fonte.md"),
            ["2:registro/1-nota.md", "3:registro/1-nota.md"],
            "{vault}"
        );
        assert_eq!(
            link_targets(&path, vault, "registro/2/indice.md"),
            ["2:registro/2/allegato.md"],
            "{vault}"
        );
        assert_eq!(
            link_targets(&path, vault, "manuale/3/indice.md"),
            [
                "2:manuale/{n}/target.md",
                "3:manuale/3/target.md",
                "4:manuale/{n:0}/target.md"
            ],
            "{vault}"
        );
        assert_eq!(
            link_targets(&path, vault, "guida/4/{n:0}/indice.md"),
            ["2:guida/4/{n:1}/target.md"],
            "{vault}"
        );
    }
}

/// E78: literal names cannot exhaust an implementation-only pool of placeholders.
#[test]
fn a_numbered_page_keeps_sixty_four_literal_marker_links() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true},
                  "n":{"path":"n","durability":"buffer","create":true}},
        "sessions":{"plan":{"vaults":{"m":{"manage":true,"write":true},"n":{"manage":true,"write":true}}}}
    });
    std::fs::write(&path, config.to_string()).unwrap();
    let text = format!(
        "# Index\n{}",
        (0..64)
            .map(|i| format!("[link {i}](../%7Bn%3A{i}%7D/target.md)\n"))
            .collect::<String>()
    );
    for vault in ["m", "n"] {
        let targets: Vec<_> = (0..64)
            .map(|i| {
                let mut target =
                    numbered_page(&format!("manuale/{{n:{i}}}/target.md"), "# Target\n");
                target.as_object_mut().unwrap().remove("sequence");
                target
            })
            .collect();
        call(
            &path,
            "plan",
            "corpus_transaction",
            json!({"vault":vault,"operations":targets}),
        );
    }
    call(
        &path,
        "plan",
        "corpus_import",
        page("n", "manuale/1/indice.md", &text),
    );
    let expected = link_targets(&path, "n", "manuale/1/indice.md");
    assert_eq!(expected.len(), 64);
    call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m", "operations":[
            numbered_page("manuale/{n}/indice.md", &text)
        ]}),
    );
    assert_eq!(link_targets(&path, "m", "manuale/1/indice.md"), expected);
}

/// E79: the tldr heading must be matched against the actual numbered filename, including
/// the second number of a batch and the next number after reopening the vault.
#[test]
fn a_numbered_tldr_filename_uses_its_final_heading_and_next_sequence_number() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,"document_reference_profile":"tldr"},
                  "n":{"path":"n","durability":"buffer","create":true,"document_reference_profile":"tldr"}},
        "sessions":{"plan":{"vaults":{"m":{"manage":true,"write":true},"n":{"manage":true,"write":true}}}}
    });
    std::fs::write(&path, config.to_string()).unwrap();
    for vault in ["m", "n"] {
        call(
            &path,
            "plan",
            "corpus_import",
            page(vault, "manuale/other.md", "# other\n"),
        );
    }
    let text = |n| format!("# tool-{n}\n\n> See `other`.\n");
    call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m", "operations":[
            numbered_page("manuale/tool-{n}.md", &text(1)),
            numbered_page("manuale/tool-{n}.md", &text(2))
        ]}),
    );
    call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m", "operations":[
            numbered_page("manuale/tool-{n}.md", &text(3)),
            numbered_page("manuale/tool-{n}.md", &text(999))
        ]}),
    );
    for n in 1..=4 {
        let key = format!("manuale/tool-{n}.md");
        call(
            &path,
            "plan",
            "corpus_import",
            page("n", &key, &text(if n == 4 { 999 } else { n })),
        );
        let expected = link_targets(&path, "n", &key);
        if n == 4 {
            assert!(expected.is_empty());
        } else {
            assert_eq!(expected, ["3:manuale/other.md"]);
        }
        assert_eq!(link_targets(&path, "m", &key), expected, "{key}");
    }
}

/// R-015: a sequence valid at its source, with a name of 192 to 256 bytes, no longer fitted
/// under the 65-byte namespace and broke the restore halfway. Its restored name is now the
/// blake3 of the name, said in `sequence_names`, and its numbers continue from there.
#[test]
fn a_long_sequence_name_is_restored_under_its_hash_and_continues() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true},
                  "nuovo":{"path":"nuovo","durability":"buffer","create":true}},
        "sessions":{"plan":{"vaults":{"m":{"manage":true,"write":true},"nuovo":{"manage":true,"write":true}}}}
    });
    std::fs::write(&path, config.to_string()).unwrap();
    let long = format!("registro/{}", "x".repeat(247));
    assert_eq!(long.len(), 256);
    for (sequence, key) in [
        (long.as_str(), "plan/lungo/{n}"),
        ("registro/arco-ken", "plan/registro/{n}"),
    ] {
        for _ in 0..2 {
            let mut row = numbered("riga");
            row["sequence"] = json!(sequence);
            row["document"]["key"] = json!(key);
            call(
                &path,
                "plan",
                "corpus_transaction",
                json!({"vault":"m","operations":[row]}),
            );
        }
    }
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
    let pairs = restored["sequence_names"].as_array().unwrap();
    assert_eq!(pairs.len(), 2, "{restored}");
    let restored_name = |origin: &str| {
        pairs.iter().find(|pair| pair["origin"] == origin).unwrap()["restored"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let short = restored_name("registro/arco-ken");
    let namespace = short.trim_end_matches("/registro/arco-ken").to_owned();
    let hashed = restored_name(&long);
    assert_eq!(
        hashed,
        format!("{namespace}/h/{}", blake3::hash(long.as_bytes()))
    );
    assert_eq!(hashed.len(), 131);
    let mut listed: Vec<&str> = restored["sequences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    listed.sort_unstable();
    let mut expected = vec![short.as_str(), hashed.as_str()];
    expected.sort_unstable();
    assert_eq!(listed, expected);
    call(
        &path,
        "plan",
        "branch_control",
        json!({"vault":"nuovo","action":"merge","branch":restored["branch"]}),
    );
    let page = sequence_page(&path, "nuovo", &hashed, 0, 10);
    assert_eq!(
        numbers(&page),
        [1, 2].map(|n| (n, format!("{namespace}/plan/lungo/{n}")))
    );
    let mut next = numbered("dopo il ripristino");
    next["sequence"] = json!(hashed);
    next["document"]["key"] = json!(format!("{namespace}/plan/lungo/{{n}}"));
    let continued = call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"nuovo","operations":[next]}),
    );
    assert_eq!(continued["documents"][0]["number"], 3);
}

fn branches(config: &Path, vault: &str) -> Vec<Value> {
    call(
        config,
        "plan",
        "branch_control",
        json!({"vault":vault,"action":"list"}),
    )
    .as_array()
    .unwrap()
    .clone()
}

fn incomplete(config: &Path, vault: &str) -> Vec<u64> {
    branches(config, vault)
        .iter()
        .filter(|record| record["incomplete"] == true)
        .map(|record| record["branch_id"].as_u64().unwrap())
        .collect()
}

/// R-015: a restore stopped halfway (shutdown, kill, power) left an active branch that looked
/// complete and could be merged. A finished restore now writes a note on its branch; an
/// `arcopack` branch without it is listed as incomplete, its merge is refused (coord-01, Q1 a),
/// and the next restore says so. The test makes that branch the way a crash leaves it: forked,
/// active, with no note.
#[test]
fn a_restore_stopped_halfway_is_recognized_and_never_merged() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true},
                  "nuovo":{"path":"nuovo","durability":"buffer","create":true}},
        "sessions":{"plan":{"vaults":{"m":{"manage":true,"write":true},"nuovo":{"manage":true,"write":true}}}}
    });
    std::fs::write(&path, config.to_string()).unwrap();
    call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[numbered("una riga")]}),
    );
    let pack = folder.path().join("m.arcopack");
    let mapping = folder.path().join("mappa.json");
    std::fs::write(&mapping, r#"{"scopes":{}}"#).unwrap();
    let cli = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .arg("cli")
            .arg(&path)
            .arg("plan")
            .args(args)
            .output()
            .unwrap()
    };
    assert!(
        cli(&["export", "m", "0", pack.to_str().unwrap(), "plan"])
            .status
            .success()
    );
    let restore = || {
        let output = cli(&[
            "restore",
            "nuovo",
            "0",
            pack.to_str().unwrap(),
            mapping.to_str().unwrap(),
        ]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        (
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };

    // A finished restore: its note, not incomplete, nothing said.
    let (first, warning) = restore();
    let done = first["branch"].as_u64().unwrap();
    let record = branches(&path, "nuovo")
        .into_iter()
        .find(|record| record["branch_id"] == done)
        .unwrap();
    assert_eq!(
        record["outcome_note"], "completo: 1 documenti, 1 nodi, 0 archi, 1 sequenze",
        "{record}"
    );
    assert!(record.get("incomplete").is_none(), "{record}");
    assert!(first.get("incomplete_restores").is_none(), "{first}");
    assert!(warning.is_empty(), "{warning}");

    // What a crash leaves: an active arcopack branch without the note.
    let stopped = call(
        &path,
        "plan",
        "branch_control",
        json!({"vault":"nuovo","action":"fork","branch":0,"name":"arcopack",
            "premise":"Importazione isolata del grafo"}),
    )["branch_id"]
        .as_u64()
        .unwrap();
    assert_eq!(incomplete(&path, "nuovo"), [stopped]);
    let refused = call_error(
        &path,
        "plan",
        "branch_control",
        json!({"vault":"nuovo","action":"merge","branch":stopped}),
    );
    assert!(
        refused.contains(&format!(
            "branch {stopped} is a restore that stopped before the end: discard it with branch_control discard"
        )),
        "{refused}"
    );
    // vault_status on a mounted vault lists it too.
    let mut mcp = Mcp::start(&path, "plan");
    let tool = |mcp: &mut Mcp, id: u64, name: &str, arguments: Value| {
        let reply = mcp.send(json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":name,"arguments":arguments}}));
        serde_json::from_str::<Value>(reply["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap()
    };
    tool(
        &mut mcp,
        1,
        "branch_control",
        json!({"vault":"nuovo","action":"list"}),
    );
    let status = tool(&mut mcp, 2, "vault_status", json!({"vault":"nuovo"}));
    assert_eq!(status["incomplete_restores"], json!([stopped]), "{status}");
    drop(mcp);

    // The next restore says it, in the answer and in plain words.
    let (second, warning) = restore();
    assert_eq!(second["incomplete_restores"], json!([stopped]), "{second}");
    assert!(
        warning.contains(&format!(
            "branches [{stopped}] are restores that stopped before the end"
        )),
        "{warning}"
    );
    assert_eq!(incomplete(&path, "nuovo"), [stopped]);

    // Discarded, it is gone; a finished restore merges.
    call(
        &path,
        "plan",
        "branch_control",
        json!({"vault":"nuovo","action":"discard","branch":stopped,"outcome":"interrotto"}),
    );
    assert!(incomplete(&path, "nuovo").is_empty());
    call(
        &path,
        "plan",
        "branch_control",
        json!({"vault":"nuovo","action":"merge","branch":done}),
    );
}

/// R-015: the sequence rows of an export. A session that sees every document exports every
/// sequence whole. A restricted session never gets a pack with traces of documents it does not
/// see: the export is refused whole (it was before R-015 too), so the filter of
/// `sequence_names` and `sequence_numbers` is proved in the core test `sequence_visibility`.
#[test]
fn a_restricted_session_gets_no_pack_with_traces_of_invisible_sequences() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,"main_branch_ring":"Secret"}},
        "sessions":{
            "plan":{"vaults":{"m":{"manage":true,"write":true,
                "context":{"max_ring":"Secret","allowed_scopes":[1]}}}},
            "ristretto":{"vaults":{"m":{"manage":true,
                "context":{"max_ring":"Secret","allowed_scopes":[]}}}}
        }
    });
    std::fs::write(&path, config.to_string()).unwrap();
    let scope = call(
        &path,
        "plan",
        "scope_register",
        json!({"vault":"m","name":"riservato"}),
    )["scope"]
        .as_u64()
        .unwrap();
    assert_eq!(scope, 1);
    for (sequence, key, scope) in [
        ("visibile/registro", "plan/aperto/{n}", 0),
        ("visibile/registro", "plan/aperto/{n}", 1),
        ("nascosto/registro", "plan/chiuso/{n}", 1),
        ("nascosto/registro", "plan/chiuso/{n}", 1),
        ("nascosto/registro", "plan/chiuso/{n}", 1),
    ] {
        let mut row = numbered("riga");
        row["sequence"] = json!(sequence);
        row["document"]["key"] = json!(key);
        row["document"]["scope"] = json!(scope);
        call(
            &path,
            "plan",
            "corpus_transaction",
            json!({"vault":"m","operations":[row]}),
        );
    }
    let export = |session: &str, file: &str| {
        let pack = folder.path().join(file);
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .arg("cli")
            .arg(&path)
            .arg(session)
            .args(["export", "m", "0", pack.to_str().unwrap(), "plan"])
            .output()
            .unwrap();
        (output, pack)
    };
    let (output, pack) = export("plan", "intero.arcopack");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let whole: Value = serde_json::from_slice(&std::fs::read(pack).unwrap()).unwrap();
    let sequences: Vec<(String, u64, usize)> = whole["sequences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap().to_owned(),
                s["last"].as_u64().unwrap(),
                s["entries"].as_array().unwrap().len(),
            )
        })
        .collect();
    assert_eq!(
        sequences,
        [
            ("nascosto/registro".to_owned(), 3, 3),
            ("visibile/registro".to_owned(), 2, 2)
        ]
    );
    let (output, pack) = export("ristretto", "ristretto.arcopack");
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("export needs a session that sees every document of the branch")
    );
    assert!(!pack.exists());
}

/// E70 (revisore-01): a short sequence name can be the very `h/<hash>` a long one is restored
/// under. The pack is refused before any branch, with both names, instead of halfway.
#[test]
fn two_sequences_restored_under_one_name_are_refused_before_the_branch() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true},
                  "nuovo":{"path":"nuovo","durability":"buffer","create":true}},
        "sessions":{"plan":{"vaults":{"m":{"manage":true,"write":true},"nuovo":{"manage":true,"write":true}}}}
    });
    std::fs::write(&path, config.to_string()).unwrap();
    let long = "c".repeat(256);
    let short = format!("h/{}", blake3::hash(long.as_bytes()));
    for (sequence, key) in [
        (long.as_str(), "plan/lungo/{n}"),
        (short.as_str(), "plan/corto/{n}"),
    ] {
        let mut row = numbered("riga");
        row["sequence"] = json!(sequence);
        row["document"]["key"] = json!(key);
        call(
            &path,
            "plan",
            "corpus_transaction",
            json!({"vault":"m","operations":[row]}),
        );
    }
    let pack = folder.path().join("m.arcopack");
    let mapping = folder.path().join("mappa.json");
    std::fs::write(&mapping, r#"{"scopes":{}}"#).unwrap();
    let cli = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .arg("cli")
            .arg(&path)
            .arg("plan")
            .args(args)
            .output()
            .unwrap()
    };
    assert!(
        cli(&["export", "m", "0", pack.to_str().unwrap(), "plan"])
            .status
            .success()
    );
    let before = call(
        &path,
        "plan",
        "branch_control",
        json!({"vault":"nuovo","action":"list"}),
    );
    let output = cli(&[
        "restore",
        "nuovo",
        "0",
        pack.to_str().unwrap(),
        mapping.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("two sequences of the arcopack would be restored under the same name")
            && error.contains(&format!("\"{long}\""))
            && error.contains(&format!("\"{short}\"")),
        "{error}"
    );
    let after = call(
        &path,
        "plan",
        "branch_control",
        json!({"vault":"nuovo","action":"list"}),
    );
    assert_eq!(after, before, "a branch was created");
}
