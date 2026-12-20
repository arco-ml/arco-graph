//! K3a: the project of a vault and the export E1 of its shared knowledge, from the real entry
//! points. `vault_set_project` sets the project once and changes it only with `replace`;
//! `cli … export-conoscenza VAULT REPO` writes `REPO/conoscenza/arco`, the same bytes every time,
//! and refuses a vault without project, a session without management and two keys that differ
//! only by case, leaving the folder as it was.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

use super::ken_release::Mcp;
use super::{call, call_error};

fn config(path: &Path) {
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true}},
        "sessions":{"agente":{"vaults":{"m":{"write":true,"manage":true}}},
            "lettore":{"vaults":{"m":{"write":true}}}}
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn node(kind: &str, text: &str, key: Option<&str>) -> Value {
    let mut node =
        json!({"kind":kind,"original":text.as_bytes(),"access_ring":"Public","scope_id":0});
    if let Some(key) = key {
        node["key"] = json!(key);
    }
    node
}

fn export(path: &Path, user: &str, repo: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args([
            "cli",
            path.to_str().unwrap(),
            user,
            "export-conoscenza",
            "m",
        ])
        .arg(repo)
        .output()
        .unwrap()
}

fn files(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let name = path
                    .strip_prefix(folder)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                found.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    found
}

/// R-015 A2/E1: a hidden row must change neither the exported names nor the visible last
/// number. Compare every exported byte, and keep a privileged control so this cannot pass
/// merely because no sequences or no files were exported.
#[test]
fn e1_sequence_metadata_contains_no_hidden_names_keys_or_counters() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,
            "main_branch_ring":"Operational"}},
        "sessions":{
            "agente":{"vaults":{"m":{"write":true,"manage":true,"all_scopes":true,
                "context":{"max_ring":"Operational","allowed_scopes":[]}}}},
            "ristretto":{"vaults":{"m":{"manage":true,
                "context":{"max_ring":"Operational","allowed_scopes":[]}}}}
        }
    });
    std::fs::write(&path, config.to_string()).unwrap();
    call(
        &path,
        "agente",
        "vault_set_project",
        json!({"vault":"m","project":"arco-graph"}),
    );
    let scope = call(
        &path,
        "agente",
        "scope_register",
        json!({"vault":"m","name":"E1_SCOPE_HIDDEN"}),
    )["scope"]
        .as_u64()
        .unwrap();
    let row = |key: &str, sequence: &str, scope| {
        json!({
            "sequence":sequence,"document":{"key":key,"title":key,
                "ring":"Operational","scope":scope,"original":key.as_bytes(),"segments":[],"claims":[]}
        })
    };
    call(
        &path,
        "agente",
        "corpus_transaction",
        json!({"vault":"m","operations":[
            row("visibile/{n}", "registro/visibile", 0)
        ]}),
    );
    let repo = folder.path().join("repo");
    let full_repo = folder.path().join("completo");
    std::fs::create_dir(&repo).unwrap();
    std::fs::create_dir(&full_repo).unwrap();
    let before = export(&path, "ristretto", &repo);
    assert!(
        before.status.success(),
        "{}",
        String::from_utf8_lossy(&before.stderr)
    );
    let baseline = files(&repo.join("conoscenza/arco"));
    let index: Value = serde_json::from_slice(&baseline["indice.json"]).unwrap();
    assert_eq!(
        index["sequenze"],
        json!([{"nome":"registro/visibile","ultimo":1}])
    );
    call(
        &path,
        "agente",
        "corpus_transaction",
        json!({"vault":"m","operations":[
            row("E1_KEY_HIDDEN/{n}", "registro/visibile", scope),
            row("E1_ONLY_HIDDEN/{n}", "E1_SEQUENCE_HIDDEN", scope)
        ]}),
    );
    let after = export(&path, "ristretto", &repo);
    assert!(
        after.status.success(),
        "{}",
        String::from_utf8_lossy(&after.stderr)
    );
    let restricted = files(&repo.join("conoscenza/arco"));
    for (name, bytes) in &restricted {
        for marker in [
            "E1_KEY_HIDDEN",
            "E1_ONLY_HIDDEN",
            "E1_SEQUENCE_HIDDEN",
            "E1_SCOPE_HIDDEN",
        ] {
            assert!(
                !bytes
                    .windows(marker.len())
                    .any(|part| part == marker.as_bytes()),
                "hidden marker {marker} in {name}"
            );
        }
    }
    assert_eq!(
        restricted, baseline,
        "hidden writes changed the restricted export bytes"
    );
    let privileged = export(&path, "agente", &full_repo);
    assert!(
        privileged.status.success(),
        "{}",
        String::from_utf8_lossy(&privileged.stderr)
    );
    let full = files(&full_repo.join("conoscenza/arco"));
    let full_index: Value = serde_json::from_slice(&full["indice.json"]).unwrap();
    assert_eq!(
        full_index["sequenze"],
        json!([
            {"nome":"E1_SEQUENCE_HIDDEN","ultimo":1},
            {"nome":"registro/visibile","ultimo":2}
        ])
    );
    assert!(full.values().any(|bytes| {
        bytes
            .windows("E1_KEY_HIDDEN".len())
            .any(|part| part == b"E1_KEY_HIDDEN")
    }));
}

#[test]
fn a_project_vault_exports_its_keyed_nodes_the_same_way_every_time() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let repo = folder.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    call(
        &path,
        "agente",
        "graph_put_batch",
        json!({"vault":"m","batch":{"nodes":[node("decisione","graph è solo Rust",None)],"edges":[]}}),
    );

    // Without a project nothing is exported, and nothing is written.
    let refused = export(&path, "agente", &repo);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("the vault has no project"));
    assert!(!repo.join("conoscenza").exists());

    // The project: set once, changed only with replace; the reserved keys stay the vault's.
    let error = call_error(
        &path,
        "lettore",
        "vault_set_project",
        json!({"vault":"m","project":"arco-graph"}),
    );
    assert!(error.contains("management permission required"), "{error}");
    let set = call(
        &path,
        "agente",
        "vault_set_project",
        json!({"vault":"m","project":"arco-graph"}),
    );
    assert_eq!(
        (set["changed"].clone(), set["register"].clone()),
        (json!(true), json!(1)),
        "{set}"
    );
    let error = call_error(
        &path,
        "agente",
        "vault_set_project",
        json!({"vault":"m","project":"arco-ken"}),
    );
    assert!(error.contains("needs replace"), "{error}");
    let error = call_error(
        &path,
        "agente",
        "corpus_import",
        json!({"vault":"m","document":{
        "key":"arco-graph/progetto","title":"arco-ken","ring":"Public","scope":0,
        "original":b"arco-ken","segments":[],"claims":[]}}),
    );
    assert!(error.contains("kept by the vault"), "{error}");
    // Over MCP the vault stays mounted, and vault_status names the project.
    let mut mcp = Mcp::start(&path, "agente");
    mcp.tool("vault_mount", json!({"vault":"m"})).unwrap();
    let status = mcp.tool("vault_status", json!({"vault":"m"})).unwrap();
    assert_eq!(status["project"], "arco-graph", "{status}");
    mcp.close();

    call(
        &path,
        "agente",
        "graph_put_batch",
        json!({"vault":"m","batch":{
        "nodes":[
            node("decisione","graph è solo Rust",Some("arco-graph:decisione/solo-rust")),
            node("regola","una regola",Some("arco-graph:regola/a/b:c%")),
            node("nota","senza chiave",None),
            node("idea","di un altro progetto",Some("arco-ken:idea/x")),
        ],
        "edges":[
            {"source":{"New":0},"target":{"New":1},"predicate":"applica","status":"Approved","confidence":90},
            {"source":{"New":0},"target":{"New":2},"predicate":"nota"},
            {"source":{"New":0},"target":{"New":3},"predicate":"ispira"},
        ]}}),
    );

    let first = export(&path, "agente", &repo);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let result: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(result["progetto"], "arco-graph");
    assert_eq!(result["cartella"], "conoscenza/arco");
    assert_eq!(
        (result["nodi"].clone(), result["archi"].clone()),
        (json!(2), json!(2)),
        "{result}"
    );
    assert_eq!(result["nodi_senza_chiave"], 2, "{result}");
    // The project and its register line are the vault's own documents: never exported.
    assert_eq!(result["documenti"], 0, "{result}");
    assert_eq!(result["nodi_di_altri_progetti"], 1, "{result}");
    assert_eq!(
        result["archi_saltati"],
        json!([{"da":"arco-graph:decisione/solo-rust",
        "predicato":"nota","motivo":"il nodo di arrivo non ha una chiave"}])
    );

    let target = repo.join("conoscenza").join("arco");
    let written = files(&target);
    assert_eq!(
        written.keys().cloned().collect::<Vec<_>>(),
        [
            "decisione/solo-rust.json",
            "indice.json",
            "regola/a%2Fb%3Ac%25.json"
        ]
    );
    let decision: Value = serde_json::from_slice(&written["decisione/solo-rust.json"]).unwrap();
    assert_eq!(decision["chiave"], "arco-graph:decisione/solo-rust");
    assert_eq!(decision["testo"], "graph è solo Rust");
    assert_eq!(decision["anello"], "Public");
    assert_eq!(decision["scope"], "global");
    let edges: Vec<_> = decision["archi"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| {
            (
                edge["predicato"].as_str().unwrap(),
                edge["a"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        edges,
        [
            ("applica", "arco-graph:regola/a/b:c%"),
            ("ispira", "arco-ken:idea/x")
        ]
    );
    let text = String::from_utf8(written["decisione/solo-rust.json"].clone()).unwrap();
    assert!(
        !text.contains("uid") && text.ends_with("}\n") && !text.contains(": "),
        "{text}"
    );
    // Canonical: keys in byte order at every depth.
    assert!(
        text.starts_with("{\"anello\":\"Public\",\"archi\":[{\"a\":"),
        "{text}"
    );
    let index: Value = serde_json::from_slice(&written["indice.json"]).unwrap();
    assert_eq!(index["formato"], "arco-conoscenza/1");
    assert_eq!(index["nodi"][1]["file"], "regola/a%2Fb%3Ac%25.json");

    // A second export gives the same bytes; a file left there by hand goes away.
    std::fs::write(target.join("estraneo.json"), b"{}").unwrap();
    let second = export(&path, "agente", &repo);
    assert!(second.status.success());
    assert_eq!(files(&target), written);
    assert!(!repo.join("conoscenza").join(".arco-nuovo").exists());

    // Without management, or with keys that would be one file on Windows, nothing changes.
    let refused = export(&path, "lettore", &repo);
    assert!(String::from_utf8_lossy(&refused.stderr).contains("management permission required"));
    call(
        &path,
        "agente",
        "graph_put_batch",
        json!({"vault":"m","batch":{"nodes":[
        node("decisione","maiuscole",Some("arco-graph:decisione/Solo-Rust"))],"edges":[]}}),
    );
    let refused = export(&path, "agente", &repo);
    assert!(!refused.status.success());
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(error.contains("differ only by case"), "{error}");
    assert_eq!(files(&target), written);
}

fn ringed(kind: &str, text: &str, key: Option<&str>, ring: &str) -> Value {
    let mut node = node(kind, text, key);
    node["access_ring"] = json!(ring);
    node
}

/// vault-01 (K3a respinto) and coord-01 (1672471f): only Public and Operational travel. One
/// document or node above Operational anywhere in the vault, of any project or of none, and the
/// export writes nothing, with how many and the first names for management. A text that NFC
/// would change goes as base64, so the file is all NFC and the text stays exact.
#[test]
fn nothing_above_operational_leaves_the_vault_and_the_file_stays_nfc() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,"main_branch_ring":"Secret"}},
        "sessions":{"agente":{"vaults":{"m":{"write":true,"manage":true,"all_scopes":true,
            "context":{"max_ring":"Secret","allowed_scopes":[]}}}}}
    });
    std::fs::write(&path, config.to_string()).unwrap();
    let repo = folder.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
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
        node("decisione","e\u{301} composta",Some("arco-graph:decisione/nfc"))],"edges":[]}}),
    );

    let first = export(&path, "agente", &repo);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let target = repo.join("conoscenza").join("arco");
    let written = files(&target);
    let text = String::from_utf8(written["decisione/nfc.json"].clone()).unwrap();
    assert!(!text.contains("\"testo\""), "{text}");
    let entry: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(entry["testo_base64"], "ZcyBIGNvbXBvc3Rh", "{text}");

    // A Coordination node without key, of no project, is enough.
    call(
        &path,
        "agente",
        "graph_put_batch",
        json!({"vault":"m","batch":{"nodes":[
        ringed("nota","coordinamento",None,"Coordination")],"edges":[]}}),
    );
    let refused = export(&path, "agente", &repo);
    assert!(!refused.status.success());
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(
        error.contains("the vault holds 1 documents or nodes above Operational"),
        "{error}"
    );
    // A Secret document and a Secret node of the project: counted and named.
    call(
        &path,
        "agente",
        "corpus_import",
        json!({"vault":"m","document":{"key":"riservato/doc",
        "title":"doc","ring":"Secret","scope":0,"original":b"segreto","segments":[],"claims":[]}}),
    );
    call(
        &path,
        "agente",
        "graph_put_batch",
        json!({"vault":"m","batch":{"nodes":[
        ringed("decisione","segreto",Some("arco-graph:decisione/segreta"),"Secret")],"edges":[]}}),
    );
    let refused = export(&path, "agente", &repo);
    assert!(!refused.status.success());
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(
        error.contains("the vault holds 3 documents or nodes above Operational"),
        "{error}"
    );
    assert!(
        error.contains("\"riservato/doc\"") && error.contains("\"arco-graph:decisione/segreta\""),
        "{error}"
    );
    assert_eq!(files(&target), written, "nothing written");
}

fn imported(path: &Path, document: Value) -> u64 {
    let written = call(path, "agente", "corpus_import", document);
    written["document"].as_u64().unwrap()
}

/// K3b (coord-01, f7ae20c1): documents and the entities they name go by key. A document of the
/// project has a file with all an import needs to write it again: title, segments, claims,
/// fields, references and its sequence number; a plan document is arco-plan's; an entity has no
/// file and is named by `<project>:<tipo>/<nome>`; two entities that would share a key refuse.
#[test]
fn documents_and_entities_go_by_key_with_what_an_import_needs() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,"main_branch_ring":"Operational"}},
        "sessions":{"agente":{"vaults":{"m":{"write":true,"manage":true,
            "context":{"max_ring":"Operational","allowed_scopes":[]}}}}}
    });
    std::fs::write(&path, config.to_string()).unwrap();
    let repo = folder.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    call(
        &path,
        "agente",
        "vault_set_project",
        json!({"vault":"m","project":"arco-graph"}),
    );
    let task = imported(
        &path,
        json!({"vault":"m","document":{"key":"plan/task/T-1","title":"T-1","ring":"Public","scope":0,
        "original":b"T-1","segments":[{"text":"T-1","location":{"Lines":{"first":1,"last":1}}}],
        "claims":[{"subject":{"kind":"task","name":"T-1"},"predicate":"affidato_a",
            "object":{"kind":"persona","name":"Mario Rossi"},"segment":0}]}}),
    );
    let text = "# ESP32\nVedi la [scheda](scheda.md).\n";
    let note = imported(
        &path,
        json!({"vault":"m","document_format":"markdown","document":{"key":"note/esp32.md",
        "title":"ESP32","ring":"Public","scope":0,"original":text.as_bytes(),
        "segments":[{"text":"Vedi la scheda.","location":{"Lines":{"first":2,"last":2}}}],
        "claims":[{"subject":{"kind":"Componente","name":"ESP32"},"predicate":"usa",
            "object":{"kind":"protocollo","name":"Wi  Fi"},"segment":0}],
        "subject":{"kind":"Componente","name":"ESP32"},
        "fields":{"stato":"scelto","pin":38,"wifi":true,"nota":null}}}),
    );
    call(
        &path,
        "agente",
        "corpus_transaction",
        json!({"vault":"m","operations":[{"document":{"key":"registro/{n}","title":"riga {n}",
        "ring":"Public","scope":0,"original":b"prima riga","segments":[],"claims":[]},
        "sequence":"registro/prove"}]}),
    );
    let relations = call(
        &path,
        "agente",
        "corpus_relations",
        json!({"vault":"m","limit":10}),
    );
    let esp32 = relations["relations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|relation| relation["predicate"] == "usa")
        .unwrap()["subject_uid"]
        .as_u64()
        .unwrap();
    call(
        &path,
        "agente",
        "graph_put_batch",
        json!({"vault":"m","batch":{
        "nodes":[node("decisione","si usa ESP32",Some("arco-graph:decisione/usa-esp32"))],
        "edges":[
            {"source":{"New":0},"target":{"Existing":note},"predicate":"documenta"},
            {"source":{"New":0},"target":{"Existing":esp32},"predicate":"sceglie"},
            {"source":{"New":0},"target":{"Existing":task},"predicate":"per"},
        ]}}),
    );

    let first = export(&path, "agente", &repo);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let result: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(
        (
            result["nodi"].clone(),
            result["documenti"].clone(),
            result["archi"].clone(),
            result["nodi_di_altri_progetti"].clone(),
            result["nodi_senza_chiave"].clone(),
        ),
        (json!(1), json!(2), json!(3), json!(1), json!(0)),
        "{result}"
    );
    assert_eq!(result["archi_saltati"], json!([]), "{result}");
    assert_eq!(result["testi_normalizzati"], json!([]), "{result}");

    let target = repo.join("conoscenza").join("arco");
    let written = files(&target);
    assert_eq!(
        written.keys().cloned().collect::<Vec<_>>(),
        [
            "decisione/usa-esp32.json",
            "documento/note%2Fesp32.md.json",
            "documento/registro%2F1.json",
            "indice.json"
        ]
    );
    let decision: Value = serde_json::from_slice(&written["decisione/usa-esp32.json"]).unwrap();
    let edges: Vec<_> = decision["archi"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| {
            (
                edge["predicato"].as_str().unwrap(),
                edge["a"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        edges,
        [
            ("documenta", "arco-graph:documento/note/esp32.md"),
            ("per", "arco-plan:task/T-1"),
            ("sceglie", "arco-graph:componente/esp32"),
        ]
    );
    let raw = String::from_utf8(written["documento/note%2Fesp32.md.json"].clone()).unwrap();
    assert!(
        !raw.contains("uid") && !raw.contains("\"scope\":0"),
        "{raw}"
    );
    let document: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(document["chiave"], "arco-graph:documento/note/esp32.md");
    assert_eq!(document["tipo"], "document");
    assert_eq!(document["titolo"], "ESP32");
    assert_eq!(document["testo"], text);
    assert_eq!(document["scope"], "global");
    assert_eq!(
        document["segmenti"],
        json!([{"luogo":{"righe":[2,2]},"testo":"Vedi la scheda."}])
    );
    assert_eq!(
        document["affermazioni"],
        json!([{"soggetto":{"tipo":"Componente","nome":"ESP32"},"predicato":"usa",
            "oggetto":{"tipo":"protocollo","nome":"Wi  Fi"},"segmento":0}])
    );
    assert_eq!(
        document["campi"],
        json!({"soggetto":{"tipo":"Componente","nome":"ESP32"},
            "valori":{"nota":null,"pin":38,"stato":"scelto","wifi":true}})
    );
    assert_eq!(
        document["riferimenti"]["a"],
        json!([{"documento":"arco-graph:documento/note/scheda.md","riga":2}]),
        "{raw}"
    );
    let row: Value = serde_json::from_slice(&written["documento/registro%2F1.json"]).unwrap();
    assert_eq!(row["chiave"], "arco-graph:documento/registro/1");
    assert_eq!(row["titolo"], "riga 1");
    assert_eq!(row["sequenza"], json!({"nome":"registro/prove","numero":1}));
    let index: Value = serde_json::from_slice(&written["indice.json"]).unwrap();
    assert_eq!(
        index["sequenze"],
        json!([{"nome":"registro/prove","ultimo":1}]),
        "the vault's own register is not knowledge: {index}"
    );

    let second = export(&path, "agente", &repo);
    assert!(second.status.success());
    assert_eq!(files(&target), written);

    // The same entity in another ring is another entity with the same key: nothing is written.
    imported(
        &path,
        json!({"vault":"m","document":{"key":"note/riservata","title":"r","ring":"Operational",
        "scope":0,"original":b"r","segments":[{"text":"r","location":{"Lines":{"first":1,"last":1}}}],
        "claims":[{"subject":{"kind":"componente","name":"esp32"},"predicate":"usa",
            "object":{"kind":"protocollo","name":"BLE"},"segment":0}]}}),
    );
    let refused = export(&path, "agente", &repo);
    assert!(!refused.status.success());
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(
        error.contains("entities of different scopes or rings give the same key")
            && error.contains("\"arco-graph:componente/esp32\""),
        "{error}"
    );
    assert_eq!(files(&target), written, "nothing written");
}

/// vault-01 (K3b verified with a test hole): a document and a keyed node that give the same E1
/// key would be one file; the export refuses with both named and writes nothing.
#[test]
fn a_document_and_a_node_with_the_same_key_refuse_the_export() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let repo = folder.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    call(
        &path,
        "agente",
        "vault_set_project",
        json!({"vault":"m","project":"arco-graph"}),
    );
    imported(
        &path,
        json!({"vault":"m","document":{"key":"note/x","title":"x","ring":"Public","scope":0,
        "original":b"x","segments":[],"claims":[]}}),
    );
    call(
        &path,
        "agente",
        "graph_put_batch",
        json!({"vault":"m","batch":{"nodes":[
        node("documento","lo stesso nome",Some("arco-graph:documento/note/x"))],"edges":[]}}),
    );
    let refused = export(&path, "agente", &repo);
    assert!(!refused.status.success());
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(
        error.contains("two nodes of the vault give the key \"arco-graph:documento/note/x\""),
        "{error}"
    );
    assert!(!repo.join("conoscenza").exists(), "nothing written");
}
