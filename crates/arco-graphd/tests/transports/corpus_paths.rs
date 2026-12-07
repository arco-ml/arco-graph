use super::{call, call_error, fixture};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn import_table(config: &Path, key: &str, rows: &str) -> Value {
    let path = config.with_file_name(key);
    fs::write(
        &path,
        format!("# Registro\n\n| Soggetto | Relazione | Oggetto |\n|---|---|---|\n{rows}\n"),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .arg("cli")
        .arg(config)
        .args(["staff", "import", "alpha", "0", key])
        .arg(path)
        .args(["public", "0"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn paths(config: &Path, reader: &str, last: &str, branch: u64, revision: Option<u64>) -> Value {
    call(
        config,
        reader,
        "corpus_paths",
        json!({
            "vault":"alpha","branch":branch,"revision":revision,
            "topic":{"kind":"argomento","name":"rumore del banco"},
            "steps":["motiva","produce",last]
        }),
    )
}

#[test]
fn topic_paths_cite_each_document_and_follow_only_visible_evidence_in_the_selected_view() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.json");
    fixture(&config);
    // Same predicate, earlier UID, wrong output kind. A limit of one must still return the document.
    import_table(
        &config,
        "officina.md",
        "| attivita: prova sul banco | produce | pezzo: distanziale |",
    );
    import_table(
        &config,
        "riunione.md",
        "| argomento: rumore del banco | motiva | attivita: prova sul banco |",
    );
    import_table(
        &config,
        "registro.md",
        "| attivita: prova sul banco | produce | documento: scheda B |",
    );
    import_table(
        &config,
        "scheda-b.md",
        "| documento: scheda B | propone | soluzione: supporto elastico |",
    );
    // Sharing a topic with an independently produced document is not a production link.
    import_table(
        &config,
        "rassegna.md",
        "| documento: rassegna | cita | argomento: rumore del banco |\n| documento: rassegna | verifica | soluzione: telaio nuovo |",
    );
    let public = paths(&config, "visitor", "propone", 0, None);
    let rows = public["paths"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(public["truncated"], false);
    let chain = rows[0].as_array().unwrap();
    assert_eq!(chain.len(), 3);
    for (i, (key, predicate)) in [
        ("riunione.md", "motiva"),
        ("registro.md", "produce"),
        ("scheda-b.md", "propone"),
    ]
    .into_iter()
    .enumerate()
    {
        let edge = &chain[i];
        assert_eq!(edge["predicate"], predicate);
        assert_eq!(edge["sources"].as_array().unwrap().len(), 1);
        let citation = &edge["sources"][0];
        assert_eq!(citation["key"], key);
        assert_eq!(citation["location"], json!({"Lines":{"first":5,"last":5}}));
        if i > 0 {
            assert_eq!(chain[i - 1]["object_uid"], edge["subject_uid"]);
        }
    }
    assert_eq!(chain[2]["object"]["name"], "supporto elastico");
    let context = |reader: &str, branch: u64, revision: Option<u64>| {
        call(
            &config,
            reader,
            "corpus_topic_context",
            json!({
                "vault":"alpha","branch":branch,"revision":revision,"topic":"rumore del banco","limit":1
            }),
        )
    };
    let public_context = context("visitor", 0, None);
    assert_eq!(
        public_context["documents"],
        json!({"paths":[&chain[..2]],"truncated":false})
    );
    assert_eq!(
        public_context["proposed"],
        json!({"paths":public["paths"],"truncated":false})
    );
    assert_eq!(
        public_context["verified"],
        json!({"paths":[],"truncated":false})
    );
    assert_eq!(
        paths(&config, "staff", "verifica", 0, None)["paths"],
        json!([])
    );

    // A private homonym is a distinct entity until the writer confirms which document it denotes.
    let fork = call(&config, "staff", "branch_control", json!({
        "vault":"alpha","action":"fork","branch":0,"name":"revisione","premise":"collaudo riservato",
        "policy":{"ring":"Secret","scopes":[2]}
    }))["branch_id"].as_u64().unwrap();
    let subject = &chain[2]["subject"];
    let object = &chain[2]["object"];
    let text = "Il verbale di collaudo conferma il supporto elastico della scheda B.";
    let verification = json!({
        "vault":"alpha","branch":fork,"document":{"key":"collaudo","title":"Verbale","original":text.as_bytes(),
        "ring":"Secret","scope":2,"segments":[{"text":text,"location":{"Page":2}}],
        "claims":[{"subject":subject,"predicate":"verifica","object":object,"segment":0}]}
    });
    call(&config, "staff", "corpus_import", verification.clone());
    assert_eq!(
        paths(&config, "staff", "verifica", fork, None)["paths"],
        json!([])
    );
    let mut confirmed = verification.clone();
    confirmed["entity_refs"] = json!([
        {"entity":subject,"uid":chain[2]["subject_uid"]},
        {"entity":object,"uid":chain[2]["object_uid"]}
    ]);
    let at = call(&config, "staff", "corpus_import", confirmed)["revision"]
        .as_u64()
        .unwrap();
    let verified = paths(&config, "staff", "verifica", fork, Some(at));
    assert_eq!(verified["paths"].as_array().unwrap().len(), 1);
    let last = &verified["paths"][0][2];
    assert_eq!(last["predicate"], "verifica");
    assert_eq!(last["sources"][0]["key"], "collaudo");
    assert_eq!(last["sources"][0]["location"], json!({"Page":2}));
    assert_eq!(
        context("staff", fork, Some(at))["verified"]["paths"],
        verified["paths"]
    );
    assert_eq!(context("visitor", 0, None), public_context);
    assert_eq!(
        paths(&config, "visitor", "propone", 0, None)["paths"],
        public["paths"]
    );
    assert_eq!(
        paths(&config, "visitor", "verifica", 0, None)["paths"],
        json!([])
    );

    assert!(call_error(&config, "visitor", "corpus_paths", json!({
        "vault":"alpha","branch":fork,"topic":{"kind":"argomento","name":"rumore del banco"},
        "steps":["motiva","produce","verifica"]
    })).contains("unknown branch"));
    import_table(&config, "registro.md", "");
    let current = context("visitor", 0, None);
    for role in ["documents", "proposed", "verified"] {
        assert_eq!(current[role], json!({"paths":[],"truncated":false}));
    }
    // Each CLI invocation reopens the vault. Withdrawal breaks the middle step on main.
    assert_eq!(
        paths(&config, "visitor", "propone", 0, None)["paths"],
        json!([])
    );
    assert_eq!(
        paths(&config, "staff", "verifica", 0, None)["paths"],
        json!([])
    );
    assert_eq!(
        paths(
            &config,
            "visitor",
            "propone",
            0,
            public["revision"].as_u64()
        ),
        public
    );
    assert_eq!(
        paths(&config, "staff", "propone", fork, None)["paths"],
        public["paths"]
    );
    assert_eq!(
        paths(&config, "staff", "verifica", fork, None)["paths"],
        verified["paths"]
    );
    let mut withdrawn = verification;
    withdrawn["document"]["claims"] = json!([]);
    withdrawn["document"]["original"] = json!(b"Verifica ritirata.".as_slice());
    withdrawn["document"]["segments"] = json!([]);
    call(&config, "staff", "corpus_import", withdrawn);
    assert_eq!(
        paths(&config, "staff", "verifica", fork, None)["paths"],
        json!([])
    );
    assert_eq!(
        paths(&config, "staff", "verifica", fork, Some(at)),
        verified
    );
}
