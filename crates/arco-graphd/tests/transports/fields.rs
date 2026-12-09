//! Fields of a document, field_indexes, corpus_select and corpus_field_values, from the CLI and MCP.

use std::path::Path;

use serde_json::{Value, json};

use super::ken_release::Mcp;
use super::{call, call_error};

fn config(path: &Path, indexes: &[&str]) {
    let config = json!({
        "vaults":{
            "m":{"path":"m","durability":"buffer","create":true,"field_indexes":indexes},
            "copia":{"path":"copia","durability":"buffer","create":true,"field_indexes":indexes}
        },
        "sessions":{"plan":{"vaults":{"m":{"manage":true,"write":true},"copia":{"manage":true,"write":true}}}}
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn task(name: &str, person: &str, state: &str, priority: i64) -> Value {
    let text = format!("{name}, affidato a {person}");
    json!({"document":{"key": format!("plan/task/{name}"), "title": name, "ring": "Public", "scope": 0,
        "original": text.as_bytes(),
        "segments": [{"text": text, "location": {"Lines": {"first": 1, "last": 1}}}],
        "claims": [{"subject":{"kind":"task","name":name},"predicate":"affidato_a",
                    "object":{"kind":"persona","name":person},"segment":0}],
        "subject": {"kind":"task","name":name},
        "fields": {"stato": state, "priorita": priority, "bloccato": false, "nota": null}}})
}

fn open_of(person: &str) -> Value {
    json!({"all":[{"field":"stato","equals":"aperto"},
                  {"related":"affidato_a","to":{"kind":"persona","name":person}}]})
}

fn names(reply: &Value) -> Vec<String> {
    reply["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn fields_are_written_selected_counted_and_exported() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path, &[]);
    call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[
            task("E-1","Etzel","aperto",1), task("E-2","Etzel","fatto",2),
            task("E-3","Ken","aperto",1), task("E-4","Etzel","aperto",3)]}),
    );

    // Without an index the answer is complete and names the field read without it.
    let slow = call(
        &path,
        "plan",
        "corpus_select",
        json!({"vault":"m","kind":"task","where":open_of("Etzel"),"fields":["stato"]}),
    );
    assert_eq!(names(&slow), ["E-1", "E-4"]);
    assert_eq!(slow["unindexed"], json!(["stato"]));
    assert_eq!(
        slow["entities"][0]["sources"][0],
        json!({"key":"plan/task/E-1","document":slow["entities"][0]["sources"][0]["document"],
               "version_revision":slow["revision"],"fields":{"stato":"aperto"}})
    );

    // Declaring the index builds it at the next mount; the answer is the same.
    config(&path, &["stato"]);
    let fast = call(
        &path,
        "plan",
        "corpus_select",
        json!({"vault":"m","kind":"task","where":open_of("Etzel"),"limit":1}),
    );
    assert_eq!(names(&fast), ["E-1"]);
    assert!(fast.get("unindexed").is_none());
    assert_eq!(fast["entities"][0]["sources"][0]["fields"]["priorita"], 1);
    assert_eq!(
        fast["entities"][0]["sources"][0]["fields"]["nota"],
        Value::Null
    );
    let next = call(
        &path,
        "plan",
        "corpus_select",
        json!({"vault":"m","kind":"task","where":open_of("Etzel"),"limit":1,
               "after":fast["next_after"]}),
    );
    assert_eq!(names(&next), ["E-4"]);
    assert!(next.get("next_after").is_none());

    // The document carries its subject and fields; a changed state is a new version.
    let e1 = call(
        &path,
        "plan",
        "corpus_document",
        json!({"vault":"m","key":"plan/task/E-1"}),
    );
    assert_eq!(e1["subject"], json!({"kind":"task","name":"E-1"}));
    assert_eq!(e1["fields"]["stato"], "aperto");
    let mut done = task("E-1", "Etzel", "fatto", 1);
    done["expected"] = e1["document"].clone();
    call(
        &path,
        "plan",
        "corpus_transaction",
        json!({"vault":"m","operations":[done]}),
    );
    let now = call(
        &path,
        "plan",
        "corpus_select",
        json!({"vault":"m","kind":"task","where":open_of("Etzel")}),
    );
    assert_eq!(names(&now), ["E-4"]);
    let then = call(
        &path,
        "plan",
        "corpus_select",
        json!({"vault":"m","kind":"task","where":open_of("Etzel"),"revision":e1["revision"]}),
    );
    assert_eq!(names(&then), ["E-1", "E-4"]);

    let values = call(
        &path,
        "plan",
        "corpus_field_values",
        json!({"vault":"m","field":"stato"}),
    );
    assert_eq!(values["indexed"], true);
    assert_eq!(
        values["values"],
        json!([{"value":"aperto","entities":2},{"value":"fatto","entities":2}])
    );

    // Refusals: fields without a subject, a float, a condition with both directions.
    let mut orphan = task("E-9", "Etzel", "aperto", 1);
    orphan["document"]
        .as_object_mut()
        .unwrap()
        .remove("subject");
    let error = call_error(
        &path,
        "plan",
        "corpus_import",
        json!({"vault":"m","document":orphan["document"]}),
    );
    assert!(error.contains("document fields need a subject"), "{error}");
    let mut float = task("E-9", "Etzel", "aperto", 1);
    float["document"]["fields"]["priorita"] = json!(2.5);
    assert!(
        !call_error(
            &path,
            "plan",
            "corpus_import",
            json!({"vault":"m","document":float["document"]})
        )
        .is_empty()
    );
    let error = call_error(
        &path,
        "plan",
        "corpus_select",
        json!({"vault":"m","kind":"task","where":{"related":"affidato_a",
               "to":{"kind":"persona","name":"Etzel"},"from":{"kind":"persona","name":"Ken"}}}),
    );
    assert!(error.contains("exactly one of to and from"), "{error}");

    // Export and restore carry the fields; the restored tasks answer the same question.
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
        "copia",
        "0",
        pack.to_str().unwrap(),
        mapping.to_str().unwrap(),
    ]);
    call(
        &path,
        "plan",
        "branch_control",
        json!({"vault":"copia","action":"merge","branch":restored["branch"]}),
    );
    let copy = call(
        &path,
        "plan",
        "corpus_select",
        json!({"vault":"copia","kind":"task","where":open_of("Etzel")}),
    );
    assert_eq!(names(&copy), ["E-4"]);
    assert!(copy.get("unindexed").is_none());

    // MCP lists the two calls and answers the same question.
    let mut mcp = Mcp::start(&path, "plan");
    let tools = mcp.send(json!({"jsonrpc":"2.0","id":99,"method":"tools/list"}));
    let tools = tools["result"]["tools"].as_array().unwrap();
    for name in ["corpus_select", "corpus_field_values"] {
        assert!(tools.iter().any(|tool| tool["name"] == name), "{name}");
    }
    let select = tools
        .iter()
        .find(|tool| tool["name"] == "corpus_select")
        .unwrap();
    assert_eq!(select["inputSchema"]["required"], json!(["vault", "kind"]));
    mcp.tool("vault_mount", json!({"vault":"m"})).unwrap();
    let reply = mcp
        .tool(
            "corpus_select",
            json!({"vault":"m","kind":"task","where":open_of("Etzel")}),
        )
        .unwrap();
    assert_eq!(names(&reply), ["E-4"]);
    mcp.close();
}

#[test]
fn restore_keeps_fields_of_operational_documents() {
    // Ken's documents are Operational: the restore branch is too, and must still find each subject.
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let grant = json!({"manage":true,"write":true,"all_scopes":true,
                       "context":{"max_ring":"Operational","allowed_scopes":[]}});
    let vault = |name: &str| {
        json!({"path":name,"durability":"buffer","create":true,"field_indexes":["stato"],
               "main_branch_ring":"Operational"})
    };
    std::fs::write(
        &path,
        json!({"vaults":{"m":vault("m"),"copia":vault("copia")},
               "sessions":{"ken":{"vaults":{"m":grant,"copia":grant}}}})
        .to_string(),
    )
    .unwrap();
    let mut doc = task("E-1", "Etzel", "aperto", 1);
    doc["document"]["ring"] = json!("Operational");
    doc["vault"] = json!("m");
    call(&path, "ken", "corpus_import", doc);

    let run = |args: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .arg("cli")
            .arg(&path)
            .arg("ken")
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
    let pack = folder.path().join("m.arcopack");
    run(&["export", "m", "0", pack.to_str().unwrap(), "ken"]);
    let mapping = folder.path().join("mappa.json");
    std::fs::write(&mapping, r#"{"scopes":{}}"#).unwrap();
    let restored = run(&[
        "restore",
        "copia",
        "0",
        pack.to_str().unwrap(),
        mapping.to_str().unwrap(),
    ]);
    call(
        &path,
        "ken",
        "branch_control",
        json!({"vault":"copia","action":"merge","branch":restored["branch"]}),
    );
    let copy = call(
        &path,
        "ken",
        "corpus_select",
        json!({"vault":"copia","kind":"task","where":open_of("Etzel")}),
    );
    assert_eq!(names(&copy), ["E-1"]);
}
