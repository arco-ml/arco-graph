//! K4 from the real CLI: editable E2, byte-exact round trip, and no silently preferred E1.
use super::call;
use super::knowledge_import::{config, files, scope, source};
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Command, Output};

fn cli(path: &Path, mode: &str, vault: &str, repo: &Path, format: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["cli", path.to_str().unwrap(), "agente", mode, vault])
        .arg(repo)
        .args(["--formato", format])
        // E-8a9a: an import writes only with a mode.
        .args(if mode == "import-conoscenza" {
            &["--mode", "merge"][..]
        } else {
            &[]
        })
        .output()
        .unwrap()
}
fn ok(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
fn refused(output: Output, expected: &str) {
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "unexpected success: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(error.contains(expected), "{error}");
}

#[test]
fn e2_round_trip_keeps_every_e1_field_and_literal_original_bytes() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("config.json");
    config(&path);
    source(&path);
    call(
        &path,
        "agente",
        "corpus_import",
        json!({"vault":"m","document":{
            "key":"provenienza.md","title":"Provenienza","original":b"da un lavoro",
            "ring":"Public","scope":0,"segments":[],"claims":[],
            "subject":{"kind":"nota","name":"origine"},"fields":{"origine":"E-PROVA-ESTERNA"}
        }}),
    );
    // Delimiters, a property-looking quote and no final LF are all literal original text.
    let literal = "---\n# è\nquoted:: [[not-a-relation]]\n---\nfine";
    call(
        &path,
        "agente",
        "graph_put_batch",
        json!({"vault":"m","batch":{"nodes":[
        {"key":"arco-graph:nota/literal","kind":"nota","original":literal.as_bytes(),"access_ring":"Public","scope_id":0},
        {"key":"arco-graph:nota/binary","kind":"nota","original":[255,0,13,10],"access_ring":"Public","scope_id":0},
        {"key":"arco-graph:nota/brackets%]]","kind":"nota","original":[],"access_ring":"Public","scope_id":0}
    ],"edges":[{"source":{"New":0},"predicate":"deriva_da","target":{"New":2},
        "properties":{"status":"Inferred","weight_cost":0.5,"confidence":85,"attrs_json":[]}}]}}),
    );
    let a = root.path().join("a");
    let b = root.path().join("b");
    ok(cli(&path, "export-conoscenza", "m", &a, "arco"));
    let report = ok(cli(&path, "export-conoscenza", "m", &a, "testo"));
    assert_eq!(report["cartella"], "conoscenza/testo");
    let baseline = files(&a.join("conoscenza/testo"));
    let literal_file = String::from_utf8(baseline["nota/literal.md"].clone()).unwrap();
    assert!(
        literal_file.ends_with(literal),
        "body must not gain a final LF"
    );
    assert!(literal_file.contains("deriva_da:: [[arco-graph:nota/brackets%25%5D%5D]]"));
    ok(cli(&path, "export-conoscenza", "m", &a, "testo"));
    assert_eq!(
        baseline,
        files(&a.join("conoscenza/testo")),
        "repeat export"
    );
    scope(&path, "n");
    let imported = ok(cli(&path, "import-conoscenza", "n", &a, "testo"));
    assert_eq!(imported["archi_esterni"], json!([]));
    ok(cli(&path, "export-conoscenza", "n", &b, "testo"));
    ok(cli(&path, "export-conoscenza", "n", &b, "arco"));
    assert_eq!(
        baseline,
        files(&b.join("conoscenza/testo")),
        "E2 exact bytes"
    );
    assert_eq!(
        files(&a.join("conoscenza/arco")),
        files(&b.join("conoscenza/arco")),
        "E1 complete semantic projection"
    );
    refused(
        cli(&path, "import-conoscenza", "n", &a, "testo"),
        "not empty",
    );
}

#[test]
fn e2_edits_are_imported_and_conflicts_or_bad_headers_write_nothing() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("config.json");
    config(&path);
    call(
        &path,
        "agente",
        "vault_set_project",
        json!({"vault":"m","project":"arco-graph"}),
    );
    call(
        &path,
        "agente",
        "graph_put_batch",
        json!({"vault":"m","batch":{"nodes":[
        {"key":"arco-graph:nota/a","kind":"nota","original":b"prima","access_ring":"Public","scope_id":0},
        {"key":"arco-graph:nota/b","kind":"nota","original":b"seconda","access_ring":"Public","scope_id":0},
        {"key":"arco-graph:nota/c","kind":"nota","original":b"terza","access_ring":"Public","scope_id":0}
    ],"edges":[{"source":{"New":0},"predicate":"dipende_da","target":{"New":1}}]}}),
    );
    let repo = root.path().join("repo");
    ok(cli(&path, "export-conoscenza", "m", &repo, "testo"));
    ok(cli(&path, "export-conoscenza", "m", &repo, "arco"));
    let file = repo.join("conoscenza/testo/nota/a.md");
    let original = std::fs::read_to_string(&file).unwrap();
    let edited = original
        .replace("nota/b]]", "nota/c]]")
        .replace("---\nprima", "---\ncambiata\n");
    assert_ne!(original, edited);
    std::fs::write(&file, &edited).unwrap();
    let untouched = call(&path, "agente", "vault_status", json!({"vault":"n"}));
    refused(
        cli(&path, "import-conoscenza", "n", &repo, "testo"),
        "E1/E2 conflict",
    );
    assert_eq!(
        untouched,
        call(&path, "agente", "vault_status", json!({"vault":"n"})),
        "refused before project/staging writes"
    );
    // Keep only E2 in a distinct repository: no deleting the reference E1.
    let e2only = root.path().join("e2only");
    for (name, bytes) in files(&repo.join("conoscenza/testo")) {
        let target = e2only.join("conoscenza/testo").join(name);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, bytes).unwrap();
    }
    let f = e2only.join("conoscenza/testo/nota/a.md");
    std::fs::write(&f, edited.replacen("chiave: ", "chiave: null\nchiave: ", 1)).unwrap();
    refused(
        cli(&path, "import-conoscenza", "n", &e2only, "testo"),
        "duplicate front matter",
    );
    assert_eq!(
        untouched,
        call(&path, "agente", "vault_status", json!({"vault":"n"}))
    );
    std::fs::write(&f, &edited).unwrap();
    let extra = e2only.join("conoscenza/testo/non-indicizzato.md");
    std::fs::write(&extra, "non perdere questo file").unwrap();
    refused(
        cli(&path, "import-conoscenza", "n", &e2only, "testo"),
        "files not named",
    );
    std::fs::remove_file(extra).unwrap();
    ok(cli(&path, "import-conoscenza", "n", &e2only, "testo"));
    let back = root.path().join("back");
    ok(cli(&path, "export-conoscenza", "n", &back, "testo"));
    let body = std::fs::read_to_string(back.join("conoscenza/testo/nota/a.md")).unwrap();
    assert!(body.ends_with("cambiata\n"), "{body}");
    assert!(
        body.contains("dipende_da:: [[arco-graph:nota/c]]"),
        "{body}"
    );
    assert!(!body.contains("nota/b]]"));
    refused(
        cli(&path, "export-conoscenza", "m", &repo, "yaml"),
        "arco or testo",
    );
}
