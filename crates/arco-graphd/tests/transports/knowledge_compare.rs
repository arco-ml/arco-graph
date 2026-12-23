//! K5a: all comparison outcomes through real CLI processes, with semantic storage unchanged
//! in --prova. The operational alignment is separate from the shared vault and repository.
use super::call;
use super::knowledge_import::files;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

fn config(path: &Path) {
    let vaults = json!({
        "source":{"path":"source","create":true,"durability":"buffer"},
        "shared":{"path":"shared","create":true,"durability":"buffer","shared_zone":true},
        "op":{"path":"op","create":true,"durability":"buffer"},
        "op2":{"path":"op2","create":true,"durability":"buffer"}
    });
    let rights: BTreeMap<_, _> = ["source", "shared", "op", "op2"]
        .map(|n| (n, json!({"manage":true,"write":true})))
        .into();
    std::fs::write(
        path,
        json!({"vaults":vaults,"sessions":{"s":{"vaults":rights},
        "no-op":{"vaults":{"shared":{"manage":true},"op":{}}}}})
        .to_string(),
    )
    .unwrap();
}
fn cli(path: &Path, mode: &str, vault: &str, repo: &Path, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["cli", path.to_str().unwrap(), "s", mode, vault])
        .arg(repo)
        .args(options)
        .args(written(mode, options))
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
fn export(path: &Path, repo: &Path, vault: &str, format: &str) {
    ok(cli(
        path,
        "export-conoscenza",
        vault,
        repo,
        &["--formato", format],
    ));
}
fn storage(path: &Path, vault: &str) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["cli", path.to_str().unwrap(), "s", "verify", vault])
        .output()
        .unwrap();
    let mut report = ok(output);
    assert_eq!(report["ok"], true);
    report.as_object_mut().unwrap().remove("millis");
    report
}
fn operational_state(path: &Path) -> arco_core::KnowledgeState {
    let vault = arco_core::Vault::open(
        path.parent().unwrap().join("op"),
        arco_core::PersistMode::Buffer,
    )
    .unwrap();
    vault.knowledge_state("p").unwrap()
}

fn states(value: &Value) -> BTreeMap<String, String> {
    value["nodi"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["chiave"].as_str().unwrap().into(),
                r["esito"].as_str().unwrap().into(),
            )
        })
        .collect()
}
fn edit_body(file: &Path, body: &str) {
    let markdown = std::fs::read_to_string(file).unwrap();
    let end = markdown[4..].find("\n---\n").unwrap() + 4 + 5;
    std::fs::write(file, format!("{}{body}", &markdown[..end])).unwrap();
}

fn edit_header(file: &Path, field: &str, change: impl FnOnce(&mut Value)) {
    let markdown = std::fs::read_to_string(file).unwrap();
    let end = markdown[4..].find("\n---\n").unwrap() + 4;
    let mut change = Some(change);
    let mut result = String::from("---\n");
    for line in markdown[4..end].lines() {
        if let Some(value) = line.strip_prefix(&format!("{field}: ")) {
            let mut value: Value = serde_json::from_str(value).unwrap();
            change.take().unwrap()(&mut value);
            result.push_str(&format!("{field}: {value}\n"));
        } else {
            result.push_str(line);
            result.push('\n');
        }
    }
    assert!(change.is_none(), "missing header {field}");
    result.push_str(&markdown[end + 1..]);
    std::fs::write(file, result).unwrap();
}

/// E-8a9a: an import writes only with a mode; `merge` is what these tests had before it.
fn written(mode: &str, options: &[&str]) -> &'static [&'static str] {
    if mode == "import-conoscenza" && !options.contains(&"--prova") && !options.contains(&"--mode")
    {
        &["--mode", "merge"]
    } else {
        &[]
    }
}

fn apply(path: &Path, repo: &Path) -> Value {
    ok(cli(
        path,
        "import-conoscenza",
        "shared",
        repo,
        &["--operativo", "op", "--formato", "testo"],
    ))
}

fn probe(path: &Path, repo: &Path) -> Output {
    cli(
        path,
        "import-conoscenza",
        "shared",
        repo,
        &["--prova", "--operativo", "op", "--formato", "testo"],
    )
}

fn seed_apply(path: &Path) {
    call(
        path,
        "s",
        "vault_set_project",
        json!({"vault":"source","project":"p"}),
    );
    for body in ["prima\nseconda", "conservata"] {
        call(
            path,
            "s",
            "corpus_transaction",
            json!({"vault":"source","operations":[{
            "document":{"key":"log/{n}","title":"Nota {n}","original":body.as_bytes(),
                "ring":"Public","scope":0,"segments":[],"claims":[]},"sequence":"log"}]}),
        );
    }
    let nodes: Vec<_> = ["a", "b", "c", "vault-only", "omitted"]
        .iter()
        .map(|name| {
            json!({"key":format!("p:nota/{name}"),"kind":"nota","original":name.as_bytes(),
            "access_ring":"Public","scope_id":0})
        })
        .collect();
    let made = call(
        path,
        "s",
        "graph_put_batch",
        json!({"vault":"source","batch":{
        "nodes":nodes,"edges":[{"source":{"New":0},"predicate":"old","target":{"New":1}}]}}),
    );
    let a = made["nodes"][0].as_u64().unwrap();
    let c = made["nodes"][2].as_u64().unwrap();
    // Source fixture through the public SDK: sourced native edges have no MCP write method.
    let v = arco_core::Vault::open(
        path.parent().unwrap().join("source"),
        arco_core::PersistMode::Buffer,
    )
    .unwrap();
    let document = v
        .snapshot()
        .unwrap()
        .corpus_document("log/1")
        .unwrap()
        .unwrap()
        .uid;
    let batch = arco_proto::SourcedBatch {
        document,
        nodes: vec![],
        edges: vec![arco_proto::SourcedEdge {
            edge: arco_proto::NewEdge {
                source: arco_proto::Endpoint::Existing(a),
                target: arco_proto::Endpoint::Existing(c),
                predicate: "citato".into(),
                properties: arco_proto::EdgeProperties {
                    confidence: 75,
                    ..Default::default()
                },
            },
            lines: arco_proto::LineRange { first: 1, last: 2 },
        }],
    };
    v.graph_put_sourced_batch_on(0, batch).unwrap();
    v.flush().unwrap();
}

#[test]
fn selective_apply_versions_documents_keeps_native_identity_and_extends_populated_sequences() {
    use arco_core::{PersistMode, Vault};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "testo");
    let initial = apply(&path, &repo);
    assert_eq!(initial["base_confermata"], true, "{initial}");
    let (a, old_doc, old_rev) = {
        let v = Vault::open(dir.path().join("shared"), PersistMode::Buffer).unwrap();
        let s = v.snapshot().unwrap();
        (
            s.node_by_key("p:nota/a").unwrap().unwrap(),
            s.corpus_document("log/1").unwrap().unwrap().uid,
            s.revision(),
        )
    };
    let only = call(
        &path,
        "s",
        "graph_get_node",
        json!({"vault":"shared","key":"p:nota/vault-only"}),
    );
    call(
        &path,
        "s",
        "graph_update_node",
        json!({"vault":"shared","uid":only["uid"],"horizon":7}),
    );
    let folder = repo.join("conoscenza/testo");
    edit_body(&folder.join("nota/a.md"), "nuovo contenuto nativo");
    edit_body(
        &folder.join("documento/log%2F1.md"),
        "prima aggiornata\nseconda\nterza",
    );
    edit_header(&folder.join("nota/a.md"), "relazioni", |relations| {
        let list = relations.as_array_mut().unwrap();
        list.retain(|e| e["collegamento"] != "old:: [[p:nota/b]]");
        list[0]["confidenza"] = json!(88);
        list.push(
            json!({"collegamento":"new:: [[p:nota/b]]","stato":"Inferred",
                "confidenza":60,"costo":0.3,"attributi":{"da":"file"}}),
        );
        list.reverse(); // Set order is not a semantic difference after the merge.
    });
    // Omit an existing native node and an old sequence row. Neither is a deletion.
    let index_path = folder.join("indice.json");
    let mut index: Value = serde_json::from_slice(&std::fs::read(&index_path).unwrap()).unwrap();
    let removed: Vec<_> = index["nodi"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["chiave"] == "p:nota/omitted" || r["chiave"] == "p:documento/log/2")
        .map(|r| r["file"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(removed.len(), 2, "{index}");
    index["nodi"]
        .as_array_mut()
        .unwrap()
        .retain(|r| r["chiave"] != "p:nota/omitted" && r["chiave"] != "p:documento/log/2");
    index["sequenze"][0]["ultimo"] = json!(20);
    std::fs::write(&index_path, index.to_string()).unwrap();
    for file in removed {
        std::fs::remove_file(folder.join(file)).unwrap();
    }
    let input = files(&repo);
    let preview = ok(probe(&path, &repo));
    assert_eq!(preview["conflitti"], 0, "{preview}");
    assert_eq!(states(&preview)["p:nota/vault-only"], "cambiato_nel_vault");
    let result = apply(&path, &repo);
    assert_eq!(result["applicato"], true, "{result}");
    assert_eq!(result["base_confermata"], true, "{result}");
    assert_eq!(input, files(&repo), "import must not edit the repository");
    {
        let v = Vault::open(dir.path().join("shared"), PersistMode::Buffer).unwrap();
        let s = v.snapshot().unwrap();
        let doc = s.corpus_document("log/1").unwrap().unwrap();
        assert_ne!(doc.uid, old_doc);
        assert_eq!(s.node_by_key("p:nota/a").unwrap(), Some(a));
        assert_eq!(s.original(a).unwrap().unwrap(), b"nuovo contenuto nativo");
        assert_eq!(
            s.original(doc.uid).unwrap().unwrap(),
            b"prima aggiornata\nseconda\nterza"
        );
        assert_eq!(s.original(old_doc).unwrap().unwrap(), b"prima\nseconda");
        let old = v.snapshot_on(0, Some(old_rev)).unwrap();
        assert_eq!(old.original(a).unwrap().unwrap(), b"a");
        assert_eq!(old.corpus_document("log/1").unwrap().unwrap().uid, old_doc);
        assert!(s.node_by_key("p:nota/omitted").unwrap().is_some());
        assert!(s.corpus_document("log/2").unwrap().is_some());
        assert_eq!(
            s.sequence_numbers("log").unwrap(),
            (20, vec![(1, "log/1".into()), (2, "log/2".into())])
        );
        let native = s.native_snapshot().unwrap();
        let edges: Vec<_> = native.edges.iter().filter(|e| e.source == a).collect();
        assert_eq!(edges.len(), 2, "{edges:?}");
        assert!(!edges.iter().any(|e| e.predicate == "old"));
        let cited = edges.iter().find(|e| e.predicate == "citato").unwrap();
        assert_eq!(cited.properties.confidence, 88);
        assert_eq!(
            cited.citation.as_ref().unwrap().document,
            old_doc,
            "the portable citation hash keeps the cited bytes, not the new active head"
        );
        let only = s.node(only["uid"].as_u64().unwrap()).unwrap().unwrap();
        assert_eq!(only.horizon, 7);
    }
    let stable = call(&path, "s", "vault_status", json!({"vault":"shared"}));
    let again = apply(&path, &repo);
    assert_eq!(again["applicato"], false, "{again}");
    assert_eq!(
        stable,
        call(&path, "s", "vault_status", json!({"vault":"shared"}))
    );
    assert_eq!(ok(probe(&path, &repo))["conflitti"], 0);
    call(
        &path,
        "s",
        "corpus_transaction",
        json!({"vault":"shared","operations":[{
        "document":{"key":"log/{n}","title":"prossima","original":b"21","ring":"Public","scope":0,"segments":[],"claims":[]},"sequence":"log"}]}),
    );
    let v = Vault::open(dir.path().join("shared"), PersistMode::Buffer).unwrap();
    assert!(
        v.snapshot()
            .unwrap()
            .corpus_document("log/21")
            .unwrap()
            .is_some()
    );
}

#[test]
fn selective_conflicts_and_approved_edges_refuse_before_merge_and_keep_base_and_repository() {
    use arco_core::{PersistMode, Vault};
    for case in ["both", "approved-properties", "approved-remove"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        config(&path);
        seed_apply(&path);
        if case.starts_with("approved") {
            let v = Vault::open(dir.path().join("source"), PersistMode::Buffer).unwrap();
            let s = v.snapshot().unwrap();
            let n = s.native_snapshot().unwrap();
            let old = n.edges.iter().find(|e| e.predicate == "citato").unwrap();
            let mut props = old.properties.clone();
            props.status = arco_proto::EpistemicStatus::Approved;
            let c = old.citation.as_ref().unwrap();
            v.graph_put_sourced_batch_on(
                0,
                arco_proto::SourcedBatch {
                    document: c.document,
                    nodes: vec![],
                    edges: vec![arco_proto::SourcedEdge {
                        edge: arco_proto::NewEdge {
                            source: arco_proto::Endpoint::Existing(old.source),
                            target: arco_proto::Endpoint::Existing(old.target),
                            predicate: old.predicate.clone(),
                            properties: props,
                        },
                        lines: c.lines,
                    }],
                },
            )
            .unwrap();
            v.flush().unwrap();
        }
        let repo = dir.path().join("repo");
        export(&path, &repo, "source", "testo");
        apply(&path, &repo);
        let folder = repo.join("conoscenza/testo");
        let a = folder.join("nota/a.md");
        match case {
            "both" => {
                let uid = call(
                    &path,
                    "s",
                    "graph_get_node",
                    json!({"vault":"shared","key":"p:nota/a"}),
                )["uid"]
                    .clone();
                call(
                    &path,
                    "s",
                    "graph_update_node",
                    json!({"vault":"shared","uid":uid,"horizon":7}),
                );
                edit_body(&a, "file divergence");
                edit_body(
                    &folder.join("nota/b.md"),
                    "independent change must wait too",
                );
            }
            "approved-properties" => edit_header(&a, "relazioni", |r| {
                for e in r.as_array_mut().unwrap() {
                    if e["stato"] == "Approved" {
                        e["confidenza"] = json!(2);
                    }
                }
            }),
            "approved-remove" => edit_header(&a, "relazioni", |r| {
                r.as_array_mut()
                    .unwrap()
                    .retain(|e| e["stato"] != "Approved");
            }),
            _ => unreachable!(),
        }
        let before = [storage(&path, "shared"), storage(&path, "op")];
        let statuses = [
            call(&path, "s", "vault_status", json!({"vault":"shared"})),
            call(&path, "s", "vault_status", json!({"vault":"op"})),
        ];
        let input = files(&repo);
        let preview = probe(&path, &repo);
        assert!(!preview.status.success(), "{case}");
        let comparison: Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(
            comparison["conflitti"], 1,
            "one conflicting key, not one per edge: {case}: {comparison}"
        );
        let actual = cli(
            &path,
            "import-conoscenza",
            "shared",
            &repo,
            &["--operativo", "op", "--formato", "testo"],
        );
        assert!(!actual.status.success(), "{case}");
        let report: Value = serde_json::from_slice(&actual.stdout).unwrap();
        assert_eq!(report["confronto"]["nodi"], comparison["nodi"], "{case}");
        // Only a real divergence gets a waiting branch (S5); a refused edit of an approved edge does not.
        assert_eq!(
            report["rami_conflitto"].as_array().unwrap().len(),
            usize::from(case == "both"),
            "{case}: {report}"
        );
        assert_eq!(report["applicato"], false, "{case}: {report}");
        assert_eq!(report["base_confermata"], false, "{case}: {report}");
        assert!(report["errore"].is_string());
        assert!(report["testo"].is_string());
        // A conflict branch adds a branch to the shared vault; main stays as it was.
        if case != "both" {
            assert_eq!(
                before,
                [storage(&path, "shared"), storage(&path, "op")],
                "{case}"
            );
        }
        assert_eq!(before[1], storage(&path, "op"), "{case}");
        let statuses = if case == "both" {
            [
                call(&path, "s", "vault_status", json!({"vault":"shared"})),
                statuses[1].clone(),
            ]
        } else {
            statuses
        };
        assert_eq!(
            statuses,
            [
                call(&path, "s", "vault_status", json!({"vault":"shared"})),
                call(&path, "s", "vault_status", json!({"vault":"op"}))
            ],
            "{case}"
        );
        assert_eq!(input, files(&repo), "{case}");
        if case == "both" {
            let human = cli(
                &path,
                "import-conoscenza",
                "shared",
                &repo,
                &["--operativo", "op", "--formato", "testo", "--umano"],
            );
            assert!(!human.status.success());
            let human = String::from_utf8(human.stdout).unwrap();
            assert!(
                human.contains("conflitto (non sovrascritto)") && human.contains("Errore:"),
                "{human}"
            );
        }
    }
}

#[test]
fn selective_sequence_metadata_only_update_and_bad_edge_sets_use_the_same_preflight() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "testo");
    apply(&path, &repo);
    let index_path = repo.join("conoscenza/testo/indice.json");
    let mut index: Value = serde_json::from_slice(&std::fs::read(&index_path).unwrap()).unwrap();
    index["sequenze"][0]["ultimo"] = json!(31);
    std::fs::write(&index_path, index.to_string()).unwrap();
    let preview = ok(probe(&path, &repo));
    assert!(states(&preview).values().all(|v| v == "uguale"));
    let report = apply(&path, &repo);
    assert_eq!(report["sequenze"], 1, "{report}");
    assert_eq!(report["nodi"], 0);
    assert_eq!(report["documenti"], 0);
    let stable = call(&path, "s", "vault_status", json!({"vault":"shared"}));
    index["sequenze"][0]["ultimo"] = json!(2);
    std::fs::write(index_path, index.to_string()).unwrap();
    assert_eq!(apply(&path, &repo)["applicato"], false);
    assert_eq!(
        stable,
        call(&path, "s", "vault_status", json!({"vault":"shared"}))
    );
    let human = cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &[
            "--prova",
            "--operativo",
            "op",
            "--formato",
            "testo",
            "--umano",
        ],
    );
    assert!(human.status.success());
    assert!(
        String::from_utf8(human.stdout)
            .unwrap()
            .contains("Nessuna scrittura (--prova)")
    );
    // Both E1 and E2 reject contradictory duplicate triples, rather than choosing an order.
    let file = repo.join("conoscenza/testo/nota/a.md");
    edit_header(&file, "relazioni", |r| {
        let list = r.as_array_mut().unwrap();
        let mut other = list[0].clone();
        other["confidenza"] = json!(1);
        list.push(other);
    });
    let checks = [storage(&path, "shared"), storage(&path, "op")];
    for args in [
        vec!["--prova", "--operativo", "op", "--formato", "testo"],
        vec!["--operativo", "op", "--formato", "testo"],
    ] {
        let out = cli(&path, "import-conoscenza", "shared", &repo, &args);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("conflicting duplicate edge"));
    }
    assert_eq!(checks, [storage(&path, "shared"), storage(&path, "op")]);
}

#[test]
fn selective_e1_apply_updates_the_same_native_identity_as_e2() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "arco");
    ok(cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--operativo", "op"],
    ));
    let before = call(
        &path,
        "s",
        "graph_get_node",
        json!({"vault":"shared","key":"p:nota/a"}),
    )["uid"]
        .clone();
    let folder = repo.join("conoscenza/arco");
    let file = folder.join("nota/a.json");
    let mut entry: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let body = "cafe\u{301}"; // Literal decomposed UTF-8 must remain byte-identical.
    entry["testo"] = json!(body);
    entry["blake3"] = json!(blake3::hash(body.as_bytes()).to_hex().to_string());
    let bytes = entry.to_string();
    std::fs::write(&file, &bytes).unwrap();
    let index_file = folder.join("indice.json");
    let mut index: Value = serde_json::from_slice(&std::fs::read(&index_file).unwrap()).unwrap();
    let row = index["nodi"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["chiave"] == "p:nota/a")
        .unwrap();
    row["blake3"] = json!(blake3::hash(bytes.as_bytes()).to_hex().to_string());
    std::fs::write(index_file, index.to_string()).unwrap();
    let preview = ok(cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--prova", "--operativo", "op"],
    ));
    assert_eq!(states(&preview)["p:nota/a"], "cambiato_nel_file");
    let applied = ok(cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--operativo", "op"],
    ));
    assert_eq!(applied["nodi"], 1, "{applied}");
    assert_eq!(applied["base_confermata"], true);
    assert_eq!(
        before,
        call(
            &path,
            "s",
            "graph_get_node",
            json!({"vault":"shared","key":"p:nota/a"})
        )["uid"]
    );
    let again = ok(cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--operativo", "op"],
    ));
    assert_eq!(again["applicato"], false);
    assert_eq!(again["base_confermata"], true);
    let e2 = dir.path().join("e2");
    export(&path, &e2, "source", "testo");
    edit_body(&e2.join("conoscenza/testo/nota/a.md"), body);
    assert_eq!(states(&ok(probe(&path, &e2)))["p:nota/a"], "uguale");
    assert_eq!(apply(&path, &e2)["applicato"], false);
    let v =
        arco_core::Vault::open(dir.path().join("shared"), arco_core::PersistMode::Buffer).unwrap();
    assert_eq!(
        v.snapshot()
            .unwrap()
            .original(before.as_u64().unwrap())
            .unwrap()
            .unwrap(),
        body.as_bytes()
    );
}

#[test]
fn selective_preflight_reports_hidden_or_case_folded_native_reservations_without_writes() {
    for hidden in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        config(&path);
        seed_apply(&path);
        let mut settings: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        settings["vaults"]["shared"]["main_branch_ring"] = json!("Operational");
        std::fs::write(&path, settings.to_string()).unwrap();
        call(
            &path,
            "s",
            "vault_set_project",
            json!({"vault":"shared","project":"p"}),
        );
        let occupied = if hidden { "p:nota/a" } else { "p:nota/A" };
        call(
            &path,
            "s",
            "graph_put_batch",
            json!({"vault":"shared","batch":{"nodes":[{
            "key":occupied,"kind":"nota","original":b"reserved","access_ring":if hidden {"Operational"} else {"Public"},"scope_id":0}],"edges":[]}}),
        );
        let mut settings: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        settings["sessions"]["s"]["vaults"]["shared"]["context"] =
            json!({"max_ring":"Public","allowed_scopes":[]});
        std::fs::write(&path, settings.to_string()).unwrap();
        let repo = dir.path().join("repo");
        export(&path, &repo, "source", "testo");
        let checks = [storage(&path, "shared"), storage(&path, "op")];
        let input = files(&repo);
        let out = probe(&path, &repo);
        assert!(!out.status.success());
        let comparison: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(states(&comparison)["p:nota/a"], "conflitto", "{comparison}");
        let actual = cli(
            &path,
            "import-conoscenza",
            "shared",
            &repo,
            &["--operativo", "op", "--formato", "testo"],
        );
        assert!(!actual.status.success());
        let actual: Value = serde_json::from_slice(&actual.stdout).unwrap();
        assert_eq!(actual["applicato"], false);
        assert_eq!(actual["confronto"]["nodi"], comparison["nodi"]);
        assert_eq!(checks, [storage(&path, "shared"), storage(&path, "op")]);
        assert_eq!(input, files(&repo));
    }
}

#[test]
fn selective_document_metadata_fields_claims_and_links_version_together_and_ignore_set_order() {
    use arco_core::{
        CorpusInput, DocumentFields, DocumentLinkInput, DocumentReference, DocumentTarget,
        DocumentWrite, FieldValue, PersistMode, Vault,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    {
        let v = Vault::open(dir.path().join("source"), PersistMode::Buffer).unwrap();
        v.set_project("p", false, "test").unwrap();
        let input = |key: &str| CorpusInput {
            key: key.into(),
            title: key.into(),
            original: b"prima\nseconda".to_vec(),
            ring: arco_proto::AccessRing::Public,
            scope: 0,
            segments: vec![],
            claims: vec![],
        };
        let mut memo = DocumentWrite::new(input("memo.md"));
        memo.fields = Some(DocumentFields {
            subject: arco_core::Entity {
                kind: "tema".into(),
                name: "memo".into(),
            },
            fields: BTreeMap::from([("stato".into(), FieldValue::Text("prima".into()))]),
        });
        memo.links = Some(DocumentLinkInput {
            aliases: vec!["Z".into(), "A".into()],
            references: vec![DocumentReference {
                target: DocumentTarget::Key("target.md".into()),
                line: 2,
            }],
        });
        v.transact(0, vec![memo, DocumentWrite::new(input("target.md"))])
            .unwrap();
        v.flush().unwrap();
    }
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "testo");
    apply(&path, &repo);
    let old = {
        let v = Vault::open(dir.path().join("shared"), PersistMode::Buffer).unwrap();
        v.snapshot()
            .unwrap()
            .corpus_document("memo.md")
            .unwrap()
            .unwrap()
            .uid
    };
    let memo = repo.join("conoscenza/testo/documento/memo.md.md");
    edit_header(&memo, "titolo", |v| *v = json!("Titolo aggiornato"));
    edit_header(&memo, "campi", |v| v["valori"]["stato"] = json!("dopo"));
    edit_header(&memo, "segmenti", |v| {
        *v = json!([{"testo":"prima","luogo":{"righe":[1,1]}}])
    });
    edit_header(&memo, "affermazioni", |v| {
        *v = json!([{"soggetto":{"tipo":"tema","nome":"memo"},"predicato":"usa",
        "oggetto":{"tipo":"tema","nome":"target"},"segmento":0}])
    });
    edit_header(&memo, "riferimenti", |v| {
        v["alias"] = json!(["Z", "New", "A", "A"]);
        v["a"] = json!([{"documento":"p:documento/target.md","riga":2},{"documento":"p:documento/target.md","riga":1}]);
    });
    assert_eq!(ok(probe(&path, &repo))["conflitti"], 0);
    let report = apply(&path, &repo);
    assert_eq!(report["documenti"], 1, "{report}");
    assert_eq!(report["base_confermata"], true);
    {
        let v = Vault::open(dir.path().join("shared"), PersistMode::Buffer).unwrap();
        let s = v.snapshot().unwrap();
        let doc = s.corpus_document("memo.md").unwrap().unwrap();
        assert_ne!(old, doc.uid);
        assert_eq!(doc.title, "Titolo aggiornato");
        assert_eq!(doc.segments.len(), 1);
        assert_eq!(doc.claims.len(), 1);
        assert_eq!(
            s.document_fields(doc.uid).unwrap().unwrap().fields["stato"],
            FieldValue::Text("dopo".into())
        );
        assert_eq!(
            s.document_fields(old).unwrap().unwrap().fields["stato"],
            FieldValue::Text("prima".into())
        );
        let links = s.document_link_input(doc.uid).unwrap().unwrap();
        assert_eq!(links.aliases, vec!["A", "New", "Z"]);
        assert_eq!(links.references.len(), 2);
        assert_eq!(s.original(doc.uid).unwrap().unwrap(), b"prima\nseconda");
    }
    let stable = call(&path, "s", "vault_status", json!({"vault":"shared"}));
    edit_header(&memo, "riferimenti", |v| {
        v["alias"].as_array_mut().unwrap().reverse();
        v["a"].as_array_mut().unwrap().reverse();
    });
    assert_eq!(apply(&path, &repo)["applicato"], false);
    assert_eq!(
        stable,
        call(&path, "s", "vault_status", json!({"vault":"shared"}))
    );
}

#[test]
fn selective_native_body_change_keeps_approved_citation_and_literal_attribute_bytes() {
    use arco_core::{PersistMode, Vault};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "testo");
    apply(&path, &repo);
    let expected = {
        let v = Vault::open(dir.path().join("shared"), PersistMode::Buffer).unwrap();
        let s = v.snapshot().unwrap();
        let n = s.native_snapshot().unwrap();
        let e = n.edges.iter().find(|e| e.predicate == "citato").unwrap();
        let mut props = e.properties.clone();
        props.status = arco_proto::EpistemicStatus::Approved;
        let c = e.citation.as_ref().unwrap();
        v.graph_put_sourced_batch_on(
            0,
            arco_proto::SourcedBatch {
                document: c.document,
                nodes: vec![],
                edges: vec![arco_proto::SourcedEdge {
                    edge: arco_proto::NewEdge {
                        source: arco_proto::Endpoint::Existing(e.source),
                        target: arco_proto::Endpoint::Existing(e.target),
                        predicate: e.predicate.clone(),
                        properties: props,
                    },
                    lines: c.lines,
                }],
            },
        )
        .unwrap();
        let plain = n.edges.iter().find(|e| e.predicate == "old").unwrap();
        let mut props = plain.properties.clone();
        props.status = arco_proto::EpistemicStatus::Approved;
        props.attrs_json = "{\"z\":2,\"a\":\"cafe\u{301}\"}".as_bytes().to_vec();
        v.remove_edge_on(0, plain.source, &plain.predicate, plain.target)
            .unwrap();
        v.graph_put_batch_on(
            0,
            arco_proto::GraphBatch {
                nodes: vec![],
                edges: vec![arco_proto::NewEdge {
                    source: arco_proto::Endpoint::Existing(plain.source),
                    target: arco_proto::Endpoint::Existing(plain.target),
                    predicate: "café".into(),
                    properties: props,
                }],
            },
        )
        .unwrap();
        v.flush().unwrap();
        let n = v.snapshot().unwrap().native_snapshot().unwrap();
        format!("{:?}", n.edges)
    };
    export(&path, &repo, "shared", "testo"); // NFC/order in E2 must not rewrite the stored approval.
    assert_eq!(apply(&path, &repo)["applicato"], false); // Equal current vault confirms the new base.
    edit_body(
        &repo.join("conoscenza/testo/nota/a.md"),
        "only the native content changes",
    );
    edit_header(&repo.join("conoscenza/testo/nota/a.md"), "relazioni", |r| {
        for edge in r.as_array_mut().unwrap() {
            if let Some(link) = edge["collegamento"]
                .as_str()
                .filter(|s| s.starts_with("café::"))
            {
                edge["collegamento"] = json!(link.replace("café", "cafe\u{301}"));
            }
        }
    });
    assert_eq!(ok(probe(&path, &repo))["conflitti"], 0);
    let report = apply(&path, &repo);
    assert_eq!(report["nodi"], 1, "{report}");
    assert_eq!(report["archi"], 0, "{report}");
    assert_eq!(report["base_confermata"], true);
    let v = Vault::open(dir.path().join("shared"), PersistMode::Buffer).unwrap();
    let n = v.snapshot().unwrap().native_snapshot().unwrap();
    assert_eq!(format!("{:?}", n.edges), expected);
}

fn keep_files(repo: &Path, keys: &[&str]) {
    let folder = repo.join("conoscenza/testo");
    let index_path = folder.join("indice.json");
    let mut index: Value = serde_json::from_slice(&std::fs::read(&index_path).unwrap()).unwrap();
    for row in index["nodi"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| !keys.contains(&r["chiave"].as_str().unwrap()))
    {
        std::fs::remove_file(folder.join(row["file"].as_str().unwrap())).unwrap();
    }
    index["nodi"]
        .as_array_mut()
        .unwrap()
        .retain(|r| keys.contains(&r["chiave"].as_str().unwrap()));
    std::fs::write(index_path, index.to_string()).unwrap();
}

#[test]
fn pending_foreign_reference_round_trips_reopens_and_resolves_without_fake_nodes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let a = call(
        &path,
        "s",
        "graph_get_node",
        json!({"vault":"source","key":"p:nota/a"}),
    )["uid"]
        .clone();
    call(
        &path,
        "s",
        "graph_put_batch",
        json!({"vault":"source","batch":{"nodes":[{
        "key":"other:nota/external","kind":"nota","original":b"foreign","access_ring":"Public","scope_id":0}],
        "edges":[{"source":{"Existing":a},"predicate":"esterno","target":{"New":0},"confidence":63,"weight_cost":0.3,"attrs_json":br#"{"dato":true}"#}]}}),
    );
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "testo");
    let original = files(&repo.join("conoscenza/testo"));
    let imported = apply(&path, &repo);
    assert_eq!(imported["base_confermata"], true, "{imported}");
    assert_eq!(imported["riferimenti_conservati"], 1, "{imported}");
    assert!(
        call(
            &path,
            "s",
            "graph_get_node",
            json!({"vault":"shared","key":"other:nota/external"})
        )["uid"]
            .is_null()
    );
    let before = [storage(&path, "shared"), storage(&path, "op")];
    let before_state = operational_state(&path);
    let status = call(&path, "s", "vault_status", json!({"vault":"shared"}));
    assert_eq!(ok(probe(&path, &repo))["conflitti"], 0);
    assert_eq!(before, [storage(&path, "shared"), storage(&path, "op")]);
    assert_eq!(before_state, operational_state(&path));
    let retry = apply(&path, &repo);
    assert_eq!(retry["applicato"], false, "{retry}");
    assert_eq!(retry["riferimenti_conservati"], 1);
    assert_eq!(before_state, operational_state(&path));
    assert_eq!(
        status,
        call(&path, "s", "vault_status", json!({"vault":"shared"}))
    );
    let e2 = dir.path().join("e2");
    ok(cli(
        &path,
        "export-conoscenza",
        "shared",
        &e2,
        &["--formato", "testo", "--operativo", "op"],
    ));
    assert_eq!(
        original,
        files(&e2.join("conoscenza/testo")),
        "complete E2 including relation metadata"
    );
    let e1_source = dir.path().join("e1-source");
    export(&path, &e1_source, "source", "arco");
    let e1 = dir.path().join("e1");
    ok(cli(
        &path,
        "export-conoscenza",
        "shared",
        &e1,
        &["--operativo", "op"],
    ));
    assert_eq!(
        files(&e1_source.join("conoscenza/arco")),
        files(&e1.join("conoscenza/arco"))
    );
    // Independent E1 import with a new shared root and a new operational base.
    let mut cfg: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    cfg["vaults"]["shared2"] =
        json!({"path":"shared2","create":true,"durability":"buffer","shared_zone":true});
    cfg["vaults"]["op3"] = json!({"path":"op3","create":true,"durability":"buffer"});
    for name in ["shared2", "op3"] {
        cfg["sessions"]["s"]["vaults"][name] = json!({"manage":true,"write":true});
    }
    std::fs::write(&path, cfg.to_string()).unwrap();
    assert_eq!(
        ok(cli(
            &path,
            "import-conoscenza",
            "shared2",
            &e1,
            &["--prova", "--operativo", "op3"]
        ))["conflitti"],
        0
    );
    assert!(!dir.path().join("shared2").exists());
    assert!(!dir.path().join("op3").exists());
    let independent = ok(cli(
        &path,
        "import-conoscenza",
        "shared2",
        &e1,
        &["--operativo", "op3"],
    ));
    assert_eq!(independent["riferimenti_conservati"], 1);
    assert_eq!(independent["base_confermata"], true);
    let e1_again = dir.path().join("e1-again");
    ok(cli(
        &path,
        "export-conoscenza",
        "shared2",
        &e1_again,
        &["--operativo", "op3"],
    ));
    assert_eq!(
        files(&e1_source.join("conoscenza/arco")),
        files(&e1_again.join("conoscenza/arco"))
    );
    // Processes reopened the vaults above. Now the foreign destination becomes visible.
    call(
        &path,
        "s",
        "graph_put_batch",
        json!({"vault":"shared","batch":{"nodes":[{
        "key":"other:nota/external","kind":"nota","original":b"arrived","access_ring":"Public","scope_id":0}],"edges":[]}}),
    );
    let resolved = apply(&path, &repo);
    assert_eq!(resolved["riferimenti_conservati"], 0, "{resolved}");
    assert_eq!(resolved["archi"], 1);
    let v =
        arco_core::Vault::open(dir.path().join("shared"), arco_core::PersistMode::Buffer).unwrap();
    let s = v.snapshot().unwrap();
    let n = s.native_snapshot().unwrap();
    let edge = n.edges.iter().find(|e| e.predicate == "esterno").unwrap();
    assert_eq!(edge.properties.confidence, 63);
    assert_eq!(edge.properties.weight_cost, 0.3);
    assert_eq!(edge.properties.attrs_json, br#"{"dato":true}"#);
    drop(s);
    drop(v);
    let op = arco_core::Vault::open(dir.path().join("op"), arco_core::PersistMode::Buffer).unwrap();
    assert!(op.knowledge_state("p").unwrap().references.is_empty());
}

#[test]
fn pending_reference_resolves_when_only_the_missing_destination_file_arrives() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let complete = dir.path().join("complete");
    export(&path, &complete, "source", "testo");
    let initial = dir.path().join("initial");
    export(&path, &initial, "source", "testo");
    keep_files(
        &initial,
        &[
            "p:nota/a",
            "p:nota/c",
            "p:nota/omitted",
            "p:nota/vault-only",
            "p:documento/log/1",
            "p:documento/log/2",
        ],
    );
    let first = apply(&path, &initial);
    assert_eq!(first["riferimenti_conservati"], 1, "{first}");
    let a = call(
        &path,
        "s",
        "graph_get_node",
        json!({"vault":"shared","key":"p:nota/a"}),
    )["uid"]
        .clone();
    let arrival = dir.path().join("arrival");
    export(&path, &arrival, "source", "testo");
    keep_files(&arrival, &["p:nota/b"]);
    let result = apply(&path, &arrival);
    assert_eq!(result["riferimenti_conservati"], 0, "{result}");
    assert_eq!(result["nodi"], 1);
    assert_eq!(result["archi"], 1);
    assert_eq!(
        a,
        call(
            &path,
            "s",
            "graph_get_node",
            json!({"vault":"shared","key":"p:nota/a"})
        )["uid"]
    );
    let final_repo = dir.path().join("final");
    ok(cli(
        &path,
        "export-conoscenza",
        "shared",
        &final_repo,
        &["--formato", "testo", "--operativo", "op"],
    ));
    assert_eq!(
        files(&complete.join("conoscenza/testo")),
        files(&final_repo.join("conoscenza/testo"))
    );
}

#[test]
fn pending_approved_citation_is_preserved_and_validated_before_its_document_arrives() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let doc=call(&path,"s","corpus_import",json!({"vault":"source","document":{
        "key":"proof.md","title":"Proof","original":b"first\nsecond","ring":"Public","scope":0,"segments":[],"claims":[]}}))["document"].as_u64().unwrap();
    {
        let v = arco_core::Vault::open(dir.path().join("source"), arco_core::PersistMode::Buffer)
            .unwrap();
        let s = v.snapshot().unwrap();
        let a = s.node_by_key("p:nota/a").unwrap().unwrap();
        let b = s.node_by_key("p:nota/b").unwrap().unwrap();
        v.graph_put_sourced_batch_on(
            0,
            arco_proto::SourcedBatch {
                document: doc,
                nodes: vec![],
                edges: vec![arco_proto::SourcedEdge {
                    edge: arco_proto::NewEdge {
                        source: arco_proto::Endpoint::Existing(a),
                        target: arco_proto::Endpoint::Existing(b),
                        predicate: "future-proof".into(),
                        properties: arco_proto::EdgeProperties {
                            status: arco_proto::EpistemicStatus::Approved,
                            confidence: 90,
                            ..Default::default()
                        },
                    },
                    lines: arco_proto::LineRange { first: 1, last: 2 },
                }],
            },
        )
        .unwrap();
        v.flush().unwrap();
    }
    let initial = dir.path().join("initial");
    export(&path, &initial, "source", "testo");
    keep_files(
        &initial,
        &[
            "p:nota/a",
            "p:nota/b",
            "p:nota/c",
            "p:nota/omitted",
            "p:nota/vault-only",
            "p:documento/log/1",
            "p:documento/log/2",
        ],
    );
    let source = initial.join("conoscenza/testo/nota/a.md");
    edit_header(&source, "relazioni", |relations| {
        for edge in relations.as_array_mut().unwrap() {
            if edge["collegamento"] == "future-proof:: [[p:nota/b]]" {
                edge["citazione"].as_object_mut().unwrap().remove("blake3");
            }
        }
    });
    let first = apply(&path, &initial);
    assert_eq!(first["riferimenti_conservati"], 1, "{first}");
    assert!(
        operational_state(&path).references[0]
            .citation
            .as_ref()
            .unwrap()
            .blake3
            .is_none()
    );
    let original = std::fs::read(&source).unwrap();
    edit_header(&source, "relazioni", |relations| {
        for edge in relations.as_array_mut().unwrap() {
            if edge["collegamento"] == "future-proof:: [[p:nota/b]]" {
                edge["confidenza"] = json!(1);
            }
        }
    });
    let checks = [storage(&path, "shared"), storage(&path, "op")];
    let before_state = operational_state(&path);
    let denied = probe(&path, &initial);
    assert!(!denied.status.success());
    let denied: Value = serde_json::from_slice(&denied.stdout).unwrap();
    assert_eq!(denied["conflitti"], 1);
    let actual = cli(
        &path,
        "import-conoscenza",
        "shared",
        &initial,
        &["--operativo", "op", "--formato", "testo"],
    );
    assert!(!actual.status.success());
    assert_eq!(before_state, operational_state(&path));
    assert_eq!(checks, [storage(&path, "shared"), storage(&path, "op")]);
    std::fs::write(source, original).unwrap();
    let arrival = dir.path().join("arrival");
    export(&path, &arrival, "source", "testo");
    keep_files(&arrival, &["p:documento/proof.md"]);
    let proof = arrival.join("conoscenza/testo/documento/proof.md.md");
    let original = std::fs::read(&proof).unwrap();
    edit_body(&proof, "one line");
    let preview = ok(probe(&path, &arrival));
    assert_eq!(preview["conflitti"], 0);
    let newer = apply(&path, &arrival);
    assert_eq!(
        newer["riferimenti_conservati"], 1,
        "wrong content is not the cited version"
    );
    assert!(
        operational_state(&path).references[0]
            .citation
            .as_ref()
            .unwrap()
            .blake3
            .is_none(),
        "an unbound legacy intent does not attach to a newly active body"
    );
    {
        let v = arco_core::Vault::open(dir.path().join("shared"), arco_core::PersistMode::Buffer)
            .unwrap();
        assert!(
            !v.snapshot()
                .unwrap()
                .native_snapshot()
                .unwrap()
                .edges
                .iter()
                .any(|e| e.predicate == "future-proof")
        );
    }
    std::fs::write(proof, original).unwrap();
    let bind = dir.path().join("bind");
    export(&path, &bind, "source", "testo");
    keep_files(&bind, &["p:nota/a", "p:documento/proof.md"]);
    let result = apply(&path, &bind);
    assert_eq!(result["riferimenti_conservati"], 0, "{result}");
    assert_eq!(result["archi"], 1);
    let v =
        arco_core::Vault::open(dir.path().join("shared"), arco_core::PersistMode::Buffer).unwrap();
    let s = v.snapshot().unwrap();
    let native = s.native_snapshot().unwrap();
    let edge = native
        .edges
        .iter()
        .find(|e| e.predicate == "future-proof")
        .unwrap();
    assert_eq!(
        edge.properties.status,
        arco_proto::EpistemicStatus::Approved
    );
    assert_eq!(edge.properties.confidence, 90);
    assert_eq!(
        edge.citation.as_ref().unwrap().document,
        s.corpus_document("proof.md").unwrap().unwrap().uid
    );
}

#[test]
fn pending_operational_overlay_does_not_export_hidden_sources_or_mutate_a_missing_operational_vault()
 {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    let mut cfg: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    cfg["vaults"]["source"]["main_branch_ring"] = json!("Operational");
    cfg["vaults"]["shared"]["main_branch_ring"] = json!("Operational");
    cfg["sessions"]["public"] = json!({"vaults":{"shared":{"manage":true,"write":true,"context":{"max_ring":"Public","allowed_scopes":[]}},"op":{"manage":true}}});
    std::fs::write(&path, cfg.to_string()).unwrap();
    call(
        &path,
        "s",
        "vault_set_project",
        json!({"vault":"source","project":"p"}),
    );
    call(
        &path,
        "s",
        "graph_put_batch",
        json!({"vault":"source","batch":{"nodes":[
        {"key":"p:nota/private","kind":"nota","original":b"hidden","access_ring":"Operational","scope_id":0},
        {"key":"other:nota/x","kind":"nota","original":b"foreign","access_ring":"Public","scope_id":0}],
        "edges":[{"source":{"New":0},"predicate":"external","target":{"New":1}}]}}),
    );
    let source = dir.path().join("source-repo");
    export(&path, &source, "source", "testo");
    apply(&path, &source);
    let before = storage(&path, "op");
    let public = dir.path().join("public");
    let result = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args([
            "cli",
            path.to_str().unwrap(),
            "public",
            "export-conoscenza",
            "shared",
        ])
        .arg(&public)
        .args(["--operativo", "op", "--formato", "testo"])
        .output()
        .unwrap();
    let report = ok(result);
    assert_eq!(report["nodi"], 0);
    assert_eq!(report["archi"], 0);
    let bytes = files(&public);
    assert!(
        !bytes
            .values()
            .any(|b| String::from_utf8_lossy(b).contains("private"))
    );
    assert_eq!(before, storage(&path, "op"));
    let missing = dir.path().join("missing-op");
    ok(cli(
        &path,
        "export-conoscenza",
        "shared",
        &missing,
        &["--operativo", "op2"],
    ));
    assert!(
        !dir.path().join("op2").exists(),
        "readonly export must not initialize a missing OP database"
    );
}

#[test]
fn prova_rejects_non_applicable_e1_and_e2_before_any_storage_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    call(
        &path,
        "s",
        "vault_set_project",
        json!({"vault":"source","project":"p"}),
    );
    call(
        &path,
        "s",
        "corpus_import",
        json!({"vault":"source","document":{
            "key":"nota.md","title":"Nota valida","original":b"una riga",
            "ring":"Public","scope":0,"segments":[],"claims":[]
        }}),
    );
    call(
        &path,
        "s",
        "graph_put_batch",
        json!({"vault":"source","batch":{
            "nodes":[
                {"key":"p:nota/a","kind":"nota","original":b"a","access_ring":"Public","scope_id":0},
                {"key":"p:nota/b","kind":"nota","original":b"b","access_ring":"Public","scope_id":0}
            ],"edges":[{"source":{"New":0},"predicate":"deriva_da","target":{"New":1}}]
        }}),
    );
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "arco");
    let text_repo = dir.path().join("text-repo");
    export(&path, &text_repo, "source", "testo");
    let folder = repo.join("conoscenza/arco");
    let baseline = files(&folder);
    let base_index: Value = serde_json::from_slice(&baseline["indice.json"]).unwrap();
    let find_file = |document: bool| {
        base_index["nodi"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|row| {
                let file = row["file"].as_str().unwrap();
                let entry: Value = serde_json::from_slice(&baseline[file]).unwrap();
                ((entry["tipo"] == "document") == document
                    && (document || !entry["archi"].as_array().unwrap().is_empty()))
                .then(|| file.to_owned())
            })
            .unwrap()
    };
    let document_file = find_file(true);
    let native_file = find_file(false);
    let document: Value = serde_json::from_slice(&baseline[&document_file]).unwrap();
    let document_key = document["chiave"].as_str().unwrap();

    // Both the missing-database reader and an existing empty project must preflight alike.
    for existing in [false, true] {
        let before = if existing {
            call(
                &path,
                "s",
                "vault_set_project",
                json!({"vault":"shared","project":"p"}),
            );
            Some(storage(&path, "shared"))
        } else {
            None
        };
        for case in [
            "title",
            "segment",
            "claim",
            "field",
            "alias",
            "reference",
            "confidence",
            "predicate",
            "citation",
            "scope",
            "ring",
            "sequence",
            "kind",
            "project",
            "classification",
        ] {
            let native = matches!(case, "confidence" | "predicate" | "citation" | "kind");
            let file = if native { &native_file } else { &document_file };
            let mut entry: Value = serde_json::from_slice(&baseline[file]).unwrap();
            let mut index = base_index.clone();
            let expected = match case {
                "title" => {
                    entry["titolo"] = json!(" ");
                    "key and title"
                }
                "segment" => {
                    entry["segmenti"] = json!([{"testo":"x","luogo":{"righe":[0,1]}}]);
                    "source location"
                }
                "claim" => {
                    entry["affermazioni"] = json!([{"soggetto":{"tipo":"nota","nome":"a"},"predicato":"p","oggetto":{"tipo":"nota","nome":"b"},"segmento":42}]);
                    "corpus claim"
                }
                "field" => {
                    entry["campi"] =
                        json!({"soggetto":{"tipo":"nota","nome":"a"},"valori":{"":true}});
                    "field"
                }
                "alias" => {
                    entry["riferimenti"] = json!({"alias":[""],"a":[]});
                    "empty document alias"
                }
                "reference" => {
                    entry["riferimenti"] = json!({"alias":[],"a":[{"alias":"p:nota/a","riga":99}]});
                    "line in the original"
                }
                "confidence" => {
                    entry["archi"][0]["confidenza"] = json!(101);
                    "confidence"
                }
                "predicate" => {
                    entry["archi"][0]["predicato"] = json!(" ");
                    "predicate"
                }
                "citation" => {
                    entry["archi"][0]["citazione"] =
                        json!({"documento":document_key,"righe":[1,99]});
                    "citation line range"
                }
                "scope" => {
                    entry["scope"] = json!("mai-registrato");
                    "not registered"
                }
                "ring" => {
                    entry["anello"] = json!("Secret");
                    "Public and Operational"
                }
                "sequence" => {
                    entry["sequenza"] = json!({"nome":"log","numero":2});
                    index["sequenze"] = json!([{"nome":"log","ultimo":1}]);
                    "outside its counter"
                }
                "kind" => {
                    entry["tipo"] = json!("");
                    "kind is empty"
                }
                "project" => {
                    index["progetto"] = json!("NON valido");
                    "project is lowercase"
                }
                "classification" => {
                    entry["anello"] = json!("Operational");
                    "classification exceeds"
                }
                _ => unreachable!(),
            };
            let bytes = serde_json::to_vec(&entry).unwrap();
            let row = index["nodi"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|row| row["file"] == file.as_str())
                .unwrap();
            row["blake3"] = json!(blake3::hash(&bytes).to_hex().to_string());
            std::fs::write(folder.join(file), bytes).unwrap();
            std::fs::write(folder.join("indice.json"), index.to_string()).unwrap();
            let unchanged = files(&repo);
            let output = cli(
                &path,
                "import-conoscenza",
                "shared",
                &repo,
                &["--prova", "--operativo", "op"],
            );
            assert!(
                !output.status.success(),
                "{case}: --prova accepted non-applicable input"
            );
            assert!(
                String::from_utf8_lossy(&output.stderr).contains(expected),
                "{case}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(files(&repo), unchanged, "{case}: probe changed repository");
            assert!(
                !dir.path().join("op").exists(),
                "{case}: operational vault created"
            );
            if !existing {
                assert!(
                    !dir.path().join("shared").exists(),
                    "{case}: shared vault created"
                );
            }
            std::fs::write(folder.join(file), &baseline[file]).unwrap();
            std::fs::write(folder.join("indice.json"), &baseline["indice.json"]).unwrap();
        }
        if let Some(before) = before {
            assert_eq!(before, storage(&path, "shared"));
        }
    }
    // Keep K3c's complete missing-scope diagnostic, not merely the first missing name.
    let mut index = base_index.clone();
    for (file, name) in [
        (&document_file, "uno-nonregistrato"),
        (&native_file, "due-nonregistrato"),
    ] {
        let mut entry: Value = serde_json::from_slice(&baseline[file]).unwrap();
        entry["scope"] = json!(name);
        let bytes = serde_json::to_vec(&entry).unwrap();
        index["nodi"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["file"] == file.as_str())
            .unwrap()["blake3"] = json!(blake3::hash(&bytes).to_hex().to_string());
        std::fs::write(folder.join(file), bytes).unwrap();
    }
    std::fs::write(folder.join("indice.json"), index.to_string()).unwrap();
    let before = storage(&path, "shared");
    let unchanged = files(&repo);
    let output = cli(&path, "import-conoscenza", "shared", &repo, &["--prova"]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("uno-nonregistrato") && error.contains("due-nonregistrato"),
        "{error}"
    );
    assert_eq!(files(&repo), unchanged);
    assert_eq!(before, storage(&path, "shared"));
    let text_folder = text_repo.join("conoscenza/testo");
    let text_baseline = files(&text_folder);
    let (name, bytes) = text_baseline
        .iter()
        .find(|(_, bytes)| String::from_utf8_lossy(bytes).contains("titolo: \"Nota valida\""))
        .unwrap();
    let markdown = String::from_utf8(bytes.clone()).unwrap();
    for (from, to, expected) in [
        ("titolo: \"Nota valida\"", "titolo: \" \"", "key and title"),
        (
            "anello: \"Public\"",
            "anello: \"Secret\"",
            "Public and Operational",
        ),
    ] {
        assert!(markdown.contains(from));
        std::fs::write(text_folder.join(name), markdown.replace(from, to)).unwrap();
        let before = storage(&path, "shared");
        let unchanged = files(&text_repo);
        let output = cli(
            &path,
            "import-conoscenza",
            "shared",
            &text_repo,
            &["--prova", "--formato", "testo"],
        );
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(files(&text_repo), unchanged);
        assert_eq!(before, storage(&path, "shared"));
    }
}

#[test]
fn prova_on_missing_vaults_creates_neither_shared_nor_operational_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    call(
        &path,
        "s",
        "vault_set_project",
        json!({"vault":"source","project":"p"}),
    );
    call(
        &path,
        "s",
        "graph_put_batch",
        json!({"vault":"source","batch":{"nodes":[
        {"key":"p:nota/a","kind":"nota","original":b"a","access_ring":"Public","scope_id":0}
    ],"edges":[]}}),
    );
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "testo");
    let report = ok(cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--prova", "--operativo", "op", "--formato", "testo"],
    ));
    assert_eq!(states(&report)["p:nota/a"], "nuovo");
    assert!(
        !dir.path().join("shared").exists(),
        "--prova created the shared database"
    );
    assert!(
        !dir.path().join("op").exists(),
        "--prova created the operational database"
    );
}

#[test]
fn comparison_does_not_backfill_a_new_field_index_or_replace_the_owner_note() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    call(
        &path,
        "s",
        "vault_set_project",
        json!({"vault":"shared","project":"p"}),
    );
    call(
        &path,
        "s",
        "corpus_import",
        json!({"vault":"shared","document":{
            "key":"nota.md","title":"nota","ring":"Public","scope":0,"original":b"colore rosso",
            "segments":[],"claims":[],"subject":{"kind":"nota","name":"a"},"fields":{"colore":"rosso"}
        }}),
    );
    let repo = dir.path().join("repo");
    export(&path, &repo, "shared", "testo");
    let bytes = files(&repo);
    let owner = dir.path().join("shared/arco-graphd-owner.json");
    let owner_before = std::fs::read(&owner).unwrap();
    let inspect = || {
        // Inspect through the core without the service's configured index backfill. The
        // input under test remains the real CLI command, not this measuring instrument.
        let v = arco_core::Vault::open_with_options(
            dir.path().join("shared"),
            arco_core::PersistMode::Buffer,
            arco_core::VaultOptions {
                shared_zone: true,
                ..arco_core::VaultOptions::default()
            },
        )
        .unwrap();
        let mut report = serde_json::to_value(v.verify_storage().unwrap()).unwrap();
        report.as_object_mut().unwrap().remove("millis");
        report
    };
    let before = inspect();
    let mut cfg: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    cfg["vaults"]["shared"]["field_indexes"] = json!(["colore"]);
    std::fs::write(&path, cfg.to_string()).unwrap();
    let report = ok(cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--prova", "--formato", "testo"],
    ));
    assert!(states(&report).values().all(|s| s == "uguale"));
    assert_eq!(
        before,
        inspect(),
        "--prova backfilled a configured field index"
    );
    assert_eq!(
        owner_before,
        std::fs::read(&owner).unwrap(),
        "--prova replaced the owner note"
    );
    assert_eq!(bytes, files(&repo));
}

#[test]
fn comparison_classifies_six_cases_and_prova_changes_neither_vault_nor_repository() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    call(
        &path,
        "s",
        "vault_set_project",
        json!({"vault":"source","project":"p"}),
    );
    let nodes: Vec<_> = ["a", "b", "c", "equal"]
        .iter()
        .map(|name| {
            json!({"key":format!("p:nota/{name}"),
        "kind":"nota","original":name.as_bytes(),"access_ring":"Public","scope_id":0})
        })
        .collect();
    call(
        &path,
        "s",
        "graph_put_batch",
        json!({"vault":"source","batch":{"nodes":nodes,"edges":[]}}),
    );
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "testo");
    let before_repo = files(&repo);
    let before_shared = call(&path, "s", "vault_status", json!({"vault":"shared"}));
    let before_op = call(&path, "s", "vault_status", json!({"vault":"op"}));
    let checks = [storage(&path, "shared"), storage(&path, "op")];
    let probe = ok(cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--prova", "--formato", "testo", "--operativo", "op"],
    ));
    assert!(states(&probe).values().all(|v| v == "nuovo"));
    assert_eq!(probe["digest_base"], blake3::hash(&[]).to_hex().to_string());
    assert_eq!(probe["digest_vault"], probe["digest_base"]);
    assert_eq!(
        before_shared,
        call(&path, "s", "vault_status", json!({"vault":"shared"}))
    );
    assert_eq!(
        before_op,
        call(&path, "s", "vault_status", json!({"vault":"op"}))
    );
    assert_eq!(
        checks,
        [storage(&path, "shared"), storage(&path, "op")],
        "no META or graph write in --prova"
    );
    assert_eq!(before_repo, files(&repo));
    // Applying into empty shared initializes only the operational base. Equal retry must not
    // create a staging branch or consume a graph revision.
    ok(cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--operativo", "op", "--formato", "testo"],
    ));
    let aligned = call(&path, "s", "vault_status", json!({"vault":"shared"}));
    ok(cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--operativo", "op", "--formato", "testo"],
    ));
    assert_eq!(
        aligned,
        call(&path, "s", "vault_status", json!({"vault":"shared"}))
    );
    let probe = ok(cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--prova", "--formato", "testo", "--operativo", "op"],
    ));
    assert!(states(&probe).values().all(|v| v == "uguale"));
    assert_eq!(probe["digest_vault"], probe["digest_base"]);
    let e1repo = dir.path().join("e1repo");
    export(&path, &e1repo, "source", "arco");
    let e1_probe = ok(cli(
        &path,
        "import-conoscenza",
        "shared",
        &e1repo,
        &["--prova", "--operativo", "op"],
    ));
    assert_eq!(e1_probe["nodi"], probe["nodi"]);
    assert_eq!(e1_probe["digest_base"], probe["digest_base"]);
    assert_eq!(e1_probe["digest_vault"], probe["digest_vault"]);
    // Publish a new node and its external edge in the source; foreign target is not exported.
    call(
        &path,
        "s",
        "graph_put_batch",
        json!({"vault":"source","batch":{"nodes":[
        {"key":"p:nota/new","kind":"nota","original":b"new","access_ring":"Public","scope_id":0},
        {"key":"other:nota/x","kind":"nota","original":b"elsewhere","access_ring":"Public","scope_id":0}
    ],"edges":[{"source":{"New":0},"predicate":"dipende_da","target":{"New":1}}]}}),
    );
    export(&path, &repo, "source", "testo");
    edit_body(&repo.join("conoscenza/testo/nota/a.md"), "file changed");
    edit_body(&repo.join("conoscenza/testo/nota/c.md"), "both changed");
    for name in ["b", "c"] {
        let node = call(
            &path,
            "s",
            "graph_get_node",
            json!({"vault":"shared","key":format!("p:nota/{name}")}),
        );
        call(
            &path,
            "s",
            "graph_update_node",
            json!({"vault":"shared","uid":node["uid"],"horizon":7}),
        );
    }
    let state_shared = call(&path, "s", "vault_status", json!({"vault":"shared"}));
    let state_op = call(&path, "s", "vault_status", json!({"vault":"op"}));
    let checks = [storage(&path, "shared"), storage(&path, "op")];
    let shared_export = dir.path().join("shared-snapshot");
    export(&path, &shared_export, "shared", "arco");
    let shared_bytes = files(&shared_export.join("conoscenza/arco"));
    let source_files = files(&repo);
    let conflicted = cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--prova", "--operativo", "op", "--formato", "testo"],
    );
    assert!(!conflicted.status.success());
    let report: Value = serde_json::from_slice(&conflicted.stdout).unwrap();
    assert_eq!(report["conflitti"], 1);
    assert_eq!(
        states(&report),
        BTreeMap::from([
            ("p:nota/a".into(), "cambiato_nel_file".into()),
            ("p:nota/b".into(), "cambiato_nel_vault".into()),
            ("p:nota/c".into(), "conflitto".into()),
            ("p:nota/equal".into(), "uguale".into()),
            ("p:nota/new".into(), "nuovo".into())
        ])
    );
    assert_eq!(
        report["riferimenti_esterni"],
        json!([{"da":"p:nota/new","predicato":"dipende_da","a":"other:nota/x"}])
    );
    assert_eq!(checks, [storage(&path, "shared"), storage(&path, "op")]);
    assert_eq!(
        state_shared,
        call(&path, "s", "vault_status", json!({"vault":"shared"}))
    );
    assert_eq!(
        state_op,
        call(&path, "s", "vault_status", json!({"vault":"op"}))
    );
    assert_eq!(source_files, files(&repo));
    export(&path, &shared_export, "shared", "arco");
    assert_eq!(
        shared_bytes,
        files(&shared_export.join("conoscenza/arco")),
        "visible content digest unchanged"
    );
    let second_probe = cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--prova", "--operativo", "op", "--formato", "testo"],
    );
    assert!(!second_probe.status.success());
    assert_eq!(
        report,
        serde_json::from_slice::<Value>(&second_probe.stdout).unwrap(),
        "input digests and complete comparison unchanged"
    );
    // Confirmation from a different operational vault has no base to invent: a differs from
    // existing shared content and must be a conflict, not a file-only edit.
    let no_base = cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--prova", "--operativo", "op2", "--formato", "testo"],
    );
    assert!(!no_base.status.success());
    assert_eq!(
        states(&serde_json::from_slice::<Value>(&no_base.stdout).unwrap())["p:nota/a"],
        "conflitto"
    );
    // The operational base is not a document/node and cannot appear in its own E1 export.
    call(
        &path,
        "s",
        "vault_set_project",
        json!({"vault":"op","project":"p"}),
    );
    let op_export = dir.path().join("op-export");
    export(&path, &op_export, "op", "arco");
    assert_eq!(files(&op_export.join("conoscenza/arco")).len(), 1);
    let denied = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args([
            "cli",
            path.to_str().unwrap(),
            "no-op",
            "import-conoscenza",
            "shared",
        ])
        .arg(&repo)
        .args(["--prova", "--operativo", "op", "--formato", "testo"])
        .output()
        .unwrap();
    assert!(!denied.status.success());
    assert!(
        String::from_utf8_lossy(&denied.stderr)
            .contains("management permission required on operational vault")
    );
}

fn seed_pending_foreign(path: &Path, repo: &Path) {
    seed_apply(path);
    let uid = call(
        path,
        "s",
        "graph_get_node",
        json!({"vault":"source","key":"p:nota/a"}),
    )["uid"]
        .clone();
    call(
        path,
        "s",
        "graph_put_batch",
        json!({"vault":"source","batch":{"nodes":[{
        "key":"other:nota/x","kind":"nota","original":b"foreign","access_ring":"Public","scope_id":0}],
        "edges":[{"source":{"Existing":uid},"predicate":"external","target":{"New":0},"confidence":63}]}}),
    );
    export(path, repo, "source", "testo");
    assert_eq!(apply(path, repo)["riferimenti_conservati"], 1);
}

#[test]
fn pending_doc_revision_keeps_materialized_approved_pin_when_source_file_is_absent() {
    use arco_core::{PersistMode, Vault};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    {
        let v = Vault::open(dir.path().join("source"), PersistMode::Buffer).unwrap();
        let s = v.snapshot().unwrap();
        let n = s.native_snapshot().unwrap();
        let e = n.edges.iter().find(|e| e.predicate == "citato").unwrap();
        let mut props = e.properties.clone();
        props.status = arco_proto::EpistemicStatus::Approved;
        let c = e.citation.as_ref().unwrap();
        v.graph_put_sourced_batch_on(
            0,
            arco_proto::SourcedBatch {
                document: c.document,
                nodes: vec![],
                edges: vec![arco_proto::SourcedEdge {
                    edge: arco_proto::NewEdge {
                        source: arco_proto::Endpoint::Existing(e.source),
                        target: arco_proto::Endpoint::Existing(e.target),
                        predicate: e.predicate.clone(),
                        properties: props,
                    },
                    lines: c.lines,
                }],
            },
        )
        .unwrap();
        v.flush().unwrap();
    }
    let initial = dir.path().join("initial");
    export(&path, &initial, "source", "testo");
    apply(&path, &initial);
    let (old, edge) = {
        let v = Vault::open(dir.path().join("shared"), PersistMode::Buffer).unwrap();
        let s = v.snapshot().unwrap();
        let n = s.native_snapshot().unwrap();
        (
            s.corpus_document("log/1").unwrap().unwrap().uid,
            format!(
                "{:?}",
                n.edges.iter().find(|e| e.predicate == "citato").unwrap()
            ),
        )
    };
    let change = dir.path().join("change");
    export(&path, &change, "shared", "testo");
    keep_files(&change, &["p:documento/log/1"]);
    edit_body(
        &change.join("conoscenza/testo/documento/log%2F1.md"),
        "new body",
    );
    let result = apply(&path, &change);
    assert_eq!(result["confronto"]["conflitti"], 0, "{result}");
    assert!(
        result["confronto"]["versioni_superate"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["da"] == "p:nota/a" && n["predicato"] == "citato")
    );
    let v = Vault::open(dir.path().join("shared"), PersistMode::Buffer).unwrap();
    let s = v.snapshot().unwrap();
    let n = s.native_snapshot().unwrap();
    assert_ne!(s.corpus_document("log/1").unwrap().unwrap().uid, old);
    assert_eq!(
        edge,
        format!(
            "{:?}",
            n.edges.iter().find(|e| e.predicate == "citato").unwrap()
        )
    );
}

#[test]
fn pending_citation_range_is_checked_when_the_exact_hashed_document_arrives() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let doc=call(&path,"s","corpus_import",json!({"vault":"source","document":{
        "key":"proof.md","title":"Proof","original":b"first\nsecond","ring":"Public","scope":0,"segments":[],"claims":[]}}))["document"].as_u64().unwrap();
    {
        let v = arco_core::Vault::open(dir.path().join("source"), arco_core::PersistMode::Buffer)
            .unwrap();
        let s = v.snapshot().unwrap();
        let a = s.node_by_key("p:nota/a").unwrap().unwrap();
        let b = s.node_by_key("p:nota/b").unwrap().unwrap();
        v.graph_put_sourced_batch_on(
            0,
            arco_proto::SourcedBatch {
                document: doc,
                nodes: vec![],
                edges: vec![arco_proto::SourcedEdge {
                    edge: arco_proto::NewEdge {
                        source: arco_proto::Endpoint::Existing(a),
                        target: arco_proto::Endpoint::Existing(b),
                        predicate: "future".into(),
                        properties: Default::default(),
                    },
                    lines: arco_proto::LineRange { first: 1, last: 2 },
                }],
            },
        )
        .unwrap();
        v.flush().unwrap();
    }
    let initial = dir.path().join("initial");
    export(&path, &initial, "source", "testo");
    keep_files(
        &initial,
        &[
            "p:nota/a",
            "p:nota/b",
            "p:nota/c",
            "p:nota/omitted",
            "p:nota/vault-only",
            "p:documento/log/1",
            "p:documento/log/2",
        ],
    );
    edit_header(
        &initial.join("conoscenza/testo/nota/a.md"),
        "relazioni",
        |relations| {
            for edge in relations.as_array_mut().unwrap() {
                if edge["collegamento"] == "future:: [[p:nota/b]]" {
                    edge["citazione"]["righe"] = json!([1, 99]);
                }
            }
        },
    );
    assert_eq!(apply(&path, &initial)["riferimenti_conservati"], 1);
    let arrival = dir.path().join("arrival");
    export(&path, &arrival, "source", "testo");
    keep_files(&arrival, &["p:documento/proof.md"]);
    let before = operational_state(&path);
    let shared = storage(&path, "shared");
    let out = probe(&path, &arrival);
    assert!(!out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["conflitti"], 1);
    assert_eq!(states(&report)["p:nota/a"], "conflitto");
    let out = cli(
        &path,
        "import-conoscenza",
        "shared",
        &arrival,
        &["--operativo", "op", "--formato", "testo"],
    );
    assert!(!out.status.success());
    assert_eq!(before, operational_state(&path));
    assert_eq!(shared, storage(&path, "shared"));
}

#[test]
fn pending_pin_keeps_known_v1_after_v2_and_remains_portable_when_history_is_missing() {
    use arco_core::{PersistMode, Vault};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let old_hash = blake3::hash(b"prima\nseconda").to_hex().to_string();
    {
        let v = Vault::open(dir.path().join("source"), PersistMode::Buffer).unwrap();
        let s = v.snapshot().unwrap();
        let a = s.node_by_key("p:nota/a").unwrap().unwrap();
        let proof = s.corpus_document("log/1").unwrap().unwrap().uid;
        let mut target = arco_proto::NewNode::public("nota", b"external");
        target.key = Some("other:nota/pin".into());
        let foreign = v
            .graph_put_batch(arco_proto::GraphBatch {
                nodes: vec![target],
                edges: vec![],
            })
            .unwrap()
            .nodes[0];
        v.graph_put_sourced_batch_on(
            0,
            arco_proto::SourcedBatch {
                document: proof,
                nodes: vec![],
                edges: vec![arco_proto::SourcedEdge {
                    edge: arco_proto::NewEdge {
                        source: arco_proto::Endpoint::Existing(a),
                        target: arco_proto::Endpoint::Existing(foreign),
                        predicate: "pin".into(),
                        properties: arco_proto::EdgeProperties {
                            status: arco_proto::EpistemicStatus::Approved,
                            confidence: 91,
                            ..Default::default()
                        },
                    },
                    lines: arco_proto::LineRange { first: 1, last: 2 },
                }],
            },
        )
        .unwrap();
        v.flush().unwrap();
    }
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "testo");
    assert_eq!(apply(&path, &repo)["riferimenti_conservati"], 1);
    let old = {
        let v = Vault::open(dir.path().join("shared"), PersistMode::Buffer).unwrap();
        v.snapshot()
            .unwrap()
            .corpus_document("log/1")
            .unwrap()
            .unwrap()
            .uid
    };
    let active=call(&path,"s","corpus_import",json!({"vault":"shared","document":{
        "key":"log/1","title":"new","original":b"new","ring":"Public","scope":0,"segments":[],"claims":[]}}))["document"].as_u64().unwrap();
    assert_ne!(old, active);
    call(
        &path,
        "s",
        "graph_put_batch",
        json!({"vault":"shared","batch":{"nodes":[{
        "key":"other:nota/pin","kind":"nota","original":b"arrived","access_ring":"Public","scope_id":0}],"edges":[]}}),
    );
    let before = operational_state(&path);
    let preview = ok(probe(&path, &repo));
    let note = preview["versioni_superate"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["predicato"] == "pin")
        .unwrap();
    assert_eq!(note["esito"], "versione_superata");
    assert_eq!(note["chiave_attiva"], "p:documento/log/1");
    assert_eq!(note["blake3_citato"], old_hash);
    assert_eq!(note["versione_citata_disponibile"], true);
    assert_eq!(before, operational_state(&path));
    let human = cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &[
            "--prova",
            "--operativo",
            "op",
            "--formato",
            "testo",
            "--umano",
        ],
    );
    assert!(human.status.success());
    let human = String::from_utf8(human.stdout).unwrap();
    assert!(human.contains("versione superata") && human.contains("p:documento/log/1"));
    let result = apply(&path, &repo);
    assert_eq!(result["riferimenti_conservati"], 0, "{result}");
    {
        let v = Vault::open(dir.path().join("shared"), PersistMode::Buffer).unwrap();
        let s = v.snapshot().unwrap();
        let native = s.native_snapshot().unwrap();
        let edge = native.edges.iter().find(|e| e.predicate == "pin").unwrap();
        assert_eq!(edge.citation.as_ref().unwrap().document, old);
        assert_eq!(edge.citation.as_ref().unwrap().lines.last, 2);
        assert_eq!(s.corpus_document("log/1").unwrap().unwrap().uid, active);
        let version = s
            .cited_document_version(edge.citation.as_ref().unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(version.blake3, *blake3::hash(b"prima\nseconda").as_bytes());
        assert_eq!(
            v.snapshot_for(version.branch, Some(version.revision), &Default::default())
                .unwrap()
                .original(version.uid)
                .unwrap()
                .unwrap(),
            b"prima\nseconda"
        );
    }
    let portable = dir.path().join("portable");
    let exported = ok(cli(
        &path,
        "export-conoscenza",
        "shared",
        &portable,
        &["--operativo", "op"],
    ));
    assert!(
        exported["versioni_superate"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["predicato"] == "pin")
    );
    let mut cfg: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    cfg["vaults"]["shared2"] =
        json!({"path":"shared2","create":true,"durability":"buffer","shared_zone":true});
    cfg["vaults"]["op3"] = json!({"path":"op3","create":true,"durability":"buffer"});
    for name in ["shared2", "op3"] {
        cfg["sessions"]["s"]["vaults"][name] = json!({"manage":true,"write":true});
    }
    std::fs::write(&path, cfg.to_string()).unwrap();
    let dry = ok(cli(
        &path,
        "import-conoscenza",
        "shared2",
        &portable,
        &["--prova", "--operativo", "op3"],
    ));
    assert!(
        dry["versioni_superate"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["predicato"] == "pin" && n["versione_citata_disponibile"] == false)
    );
    assert!(!dir.path().join("shared2").exists());
    assert!(!dir.path().join("op3").exists());
    let imported = ok(cli(
        &path,
        "import-conoscenza",
        "shared2",
        &portable,
        &["--operativo", "op3"],
    ));
    assert_eq!(imported["base_confermata"], true, "{imported}");
    assert_eq!(
        imported["riferimenti_conservati"], 2,
        "two citations keep v1, rather than silently using active v2"
    );
    assert!(
        imported["confronto"]["versioni_superate"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["predicato"] == "pin" && n["versione_citata_disponibile"] == false)
    );
    let copy = dir.path().join("copy");
    ok(cli(
        &path,
        "export-conoscenza",
        "shared2",
        &copy,
        &["--operativo", "op3"],
    ));
    assert_eq!(
        files(&portable.join("conoscenza/arco")),
        files(&copy.join("conoscenza/arco"))
    );
    let stable = call(&path, "s", "vault_status", json!({"vault":"shared2"}));
    let replay = ok(cli(
        &path,
        "import-conoscenza",
        "shared2",
        &portable,
        &["--operativo", "op3"],
    ));
    assert_eq!(replay["applicato"], false, "{replay}");
    assert_eq!(
        stable,
        call(&path, "s", "vault_status", json!({"vault":"shared2"}))
    );
    {
        let v = Vault::open(dir.path().join("shared2"), PersistMode::Buffer).unwrap();
        let s = v.snapshot().unwrap();
        assert!(
            s.corpus_document_version("log/1", blake3::hash(b"prima\nseconda").as_bytes())
                .unwrap()
                .is_none()
        );
        assert_eq!(
            s.original(s.corpus_document("log/1").unwrap().unwrap().uid)
                .unwrap()
                .unwrap(),
            b"new"
        );
        assert!(
            !s.native_snapshot()
                .unwrap()
                .edges
                .iter()
                .any(|e| e.predicate == "pin")
        );
    }
}

#[test]
fn pending_intents_can_change_or_be_removed_without_a_shared_graph_revision() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    let repo = dir.path().join("repo");
    seed_pending_foreign(&path, &repo);
    let stable = call(&path, "s", "vault_status", json!({"vault":"shared"}));
    let a = repo.join("conoscenza/testo/nota/a.md");
    edit_header(&a, "relazioni", |relations| {
        for edge in relations.as_array_mut().unwrap() {
            if edge["collegamento"] == "external:: [[other:nota/x]]" {
                edge["confidenza"] = json!(37);
            }
        }
    });
    let changed = apply(&path, &repo);
    assert_eq!(changed["riferimenti_conservati"], 1);
    assert_eq!(changed["applicato"], false, "{changed}");
    assert_eq!(
        states(&changed["confronto"])["p:nota/a"],
        "cambiato_nel_file"
    );
    assert_eq!(
        stable,
        call(&path, "s", "vault_status", json!({"vault":"shared"}))
    );
    {
        let op =
            arco_core::Vault::open(dir.path().join("op"), arco_core::PersistMode::Buffer).unwrap();
        assert_eq!(
            op.knowledge_state("p").unwrap().references[0]
                .properties
                .confidence,
            37
        );
    }
    edit_header(&a, "relazioni", |relations| {
        relations
            .as_array_mut()
            .unwrap()
            .retain(|e| e["collegamento"] != "external:: [[other:nota/x]]")
    });
    let removed = apply(&path, &repo);
    assert_eq!(removed["riferimenti_conservati"], 0);
    assert_eq!(removed["applicato"], false, "{removed}");
    assert_eq!(
        stable,
        call(&path, "s", "vault_status", json!({"vault":"shared"}))
    );
}

#[test]
fn pending_intent_diverging_from_a_new_physical_edge_is_reported_without_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    let repo = dir.path().join("repo");
    seed_pending_foreign(&path, &repo);
    let uid = call(
        &path,
        "s",
        "graph_get_node",
        json!({"vault":"shared","key":"p:nota/a"}),
    )["uid"]
        .clone();
    call(
        &path,
        "s",
        "graph_put_batch",
        json!({"vault":"shared","batch":{"nodes":[{
        "key":"other:nota/x","kind":"nota","original":b"arrived","access_ring":"Public","scope_id":0}],
        "edges":[{"source":{"Existing":uid},"predicate":"external","target":{"New":0},"confidence":10}]}}),
    );
    let checks = [storage(&path, "shared"), storage(&path, "op")];
    let files_before = files(&repo);
    let before_state = operational_state(&path);
    let out = probe(&path, &repo);
    assert!(!out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["conflitti"], 1, "{report}");
    let out = cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--operativo", "op", "--formato", "testo"],
    );
    assert!(!out.status.success());
    let out = cli(
        &path,
        "export-conoscenza",
        "shared",
        &repo,
        &["--operativo", "op", "--formato", "testo"],
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("pending reference conflicts"));
    assert_eq!(checks, [storage(&path, "shared"), storage(&path, "op")]);
    assert_eq!(files_before, files(&repo));
    assert_eq!(before_state, operational_state(&path));
}

#[test]
fn a_real_conflict_waits_on_its_branch_until_merge_takes_the_file_or_discard_keeps_the_vault() {
    for choice in ["merge", "discard"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        config(&path);
        seed_apply(&path);
        let repo = dir.path().join("repo");
        export(&path, &repo, "source", "testo");
        apply(&path, &repo);
        let node = |branch: Option<u64>| {
            let mut args = json!({"vault":"shared","key":"p:nota/a"});
            if let Some(branch) = branch {
                args["branch"] = json!(branch);
            }
            call(&path, "s", "graph_get_node", args)
        };
        call(
            &path,
            "s",
            "graph_update_node",
            json!({"vault":"shared","uid":node(None)["uid"],"horizon":7}),
        );
        edit_body(&repo.join("conoscenza/testo/nota/a.md"), "file divergence");
        let on_main = node(None);
        let run = || {
            let output = cli(
                &path,
                "import-conoscenza",
                "shared",
                &repo,
                &["--operativo", "op", "--formato", "testo"],
            );
            (
                output.status.success(),
                serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            )
        };

        let (success, report) = run();
        assert!(!success, "{report}");
        assert_eq!(report["rami_conflitto"][0]["chiave"], "p:nota/a");
        let branch = report["rami_conflitto"][0]["ramo"].as_u64().unwrap();
        assert_eq!(node(None), on_main, "main must not change");
        assert_ne!(node(Some(branch)), on_main);
        // The same import again reuses the waiting branch.
        assert_eq!(run().1["rami_conflitto"][0]["ramo"], branch);

        let mut args = json!({"vault":"shared","action":choice,"branch":branch});
        if choice == "discard" {
            args["outcome"] = json!("tengo la versione del vault");
        }
        call(&path, "s", "branch_control", args);
        assert_eq!(node(None) == on_main, choice == "discard", "{choice}");

        let (success, report) = run();
        assert!(success, "{choice}: {report}");
        assert_eq!(report["base_confermata"], true, "{choice}: {report}");
        assert_eq!(report["rami_conflitto"], json!([]), "{choice}");
        assert_eq!(
            states(&report["confronto"])["p:nota/a"],
            if choice == "merge" {
                "uguale"
            } else {
                "cambiato_nel_vault"
            },
            "{report}"
        );
        // A newer file after the choice is a change of the file or a new conflict, never ignored.
        edit_body(&repo.join("conoscenza/testo/nota/a.md"), "file again");
        let (success, report) = run();
        assert_eq!(success, choice == "merge", "{choice}: {report}");
        assert_eq!(
            states(&report["confronto"])["p:nota/a"],
            if choice == "merge" {
                "cambiato_nel_file"
            } else {
                "conflitto"
            },
            "{report}"
        );
    }
}

fn retirement(path: &Path, mode: &str, vault: &str, key: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["cli", path.to_str().unwrap(), "s", mode, vault, key])
        .output()
        .unwrap()
}

/// K7: two machines (`source` retires, `shared` imports), with the five conditions of the go.
#[test]
fn a_retirement_reaches_only_an_unchanged_node_and_can_be_undone() {
    for format in ["testo", "arco"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        config(&path);
        seed_apply(&path);
        let repo = dir.path().join("repo");
        let run = || {
            let output = cli(
                &path,
                "import-conoscenza",
                "shared",
                &repo,
                &["--operativo", "op", "--formato", format],
            );
            (
                output.status.success(),
                serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            )
        };
        let present = |vault: &str, key: &str| {
            let args = json!({"vault":vault,"key":key}).to_string();
            let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
                .args([
                    "cli",
                    path.to_str().unwrap(),
                    "s",
                    "call",
                    "graph_get_node",
                    &args,
                ])
                .output()
                .unwrap();
            output.status.success()
                && serde_json::from_slice::<Value>(&output.stdout)
                    .is_ok_and(|node| !node["uid"].is_null())
        };
        export(&path, &repo, "source", format);
        assert!(run().0);
        assert!(present("shared", "p:nota/b"));
        let changed = call(
            &path,
            "s",
            "graph_get_node",
            json!({"vault":"shared","key":"p:nota/c"}),
        );
        call(
            &path,
            "s",
            "graph_update_node",
            json!({"vault":"shared","uid":changed["uid"],"horizon":7}),
        );

        // b is untouched here, c was changed here, d is a key this vault never saw.
        call(
            &path,
            "s",
            "graph_put_batch",
            json!({"vault":"source","batch":{"nodes":[{"key":"p:nota/d","kind":"nota",
                "original":b"d","access_ring":"Public","scope_id":0}],"edges":[]}}),
        );
        for key in ["p:nota/b", "p:nota/c", "p:nota/d"] {
            ok(retirement(&path, "retire-knowledge", "source", key));
        }
        assert!(
            !retirement(&path, "retire-knowledge", "source", "p:nota/b")
                .status
                .success()
        );
        assert!(
            !retirement(&path, "retire-knowledge", "source", "p:nota/zzz")
                .status
                .success()
        );
        export(&path, &repo, "source", format);

        // Conflict on c: nothing is applied to main, a branch waits.
        let (success, report) = run();
        assert!(!success, "{format}: {report}");
        assert!(present("shared", "p:nota/b") && present("shared", "p:nota/c"));
        assert_eq!(
            states(&report["confronto"])["p:nota/c"],
            "conflitto",
            "{report}"
        );
        assert_eq!(
            states(&report["confronto"])["p:nota/b"],
            "cambiato_nel_file",
            "{report}"
        );
        assert_eq!(
            report["rami_conflitto"][0]["chiave"], "p:nota/c",
            "{report}"
        );
        assert!(!report["backup"]["shared"].is_null(), "{report}");
        let branch = report["rami_conflitto"][0]["ramo"].as_u64().unwrap();
        call(
            &path,
            "s",
            "branch_control",
            json!({"vault":"shared","action":"discard","branch":branch,"outcome":"tengo c"}),
        );

        // With c kept, the retirement of b is applied; d is not reserved.
        let (success, report) = run();
        assert!(success, "{format}: {report}");
        assert!(!present("shared", "p:nota/b"), "{report}");
        assert!(present("shared", "p:nota/c") && present("shared", "p:nota/omitted"));
        assert!(
            run().0,
            "a second import of the same folder changes nothing"
        );
        call(
            &path,
            "s",
            "graph_put_batch",
            json!({"vault":"shared","batch":{"nodes":[{"key":"p:nota/d","kind":"nota",
                "original":b"d","access_ring":"Public","scope_id":0}],"edges":[]}}),
        );

        // The edge a -> b of the alignment comes back with the node.
        let a_names_b = |name: &str| {
            let folder = dir.path().join(name);
            export(&path, &folder, "shared", format);
            files(&folder.join("conoscenza"))
                .iter()
                .any(|(file, bytes)| {
                    file.contains("nota/a.") && String::from_utf8_lossy(bytes).contains("p:nota/b")
                })
        };
        assert!(!a_names_b("without"));
        ok(retirement(&path, "restore-retired", "shared", "p:nota/b"));
        assert!(present("shared", "p:nota/b"));
        assert!(a_names_b("restored"));
        assert!(
            !retirement(&path, "restore-retired", "shared", "p:nota/b")
                .status
                .success()
        );
    }
}

/// K7: the retired node stays readable in history, and an edge made here towards it since the
/// last alignment keeps it from being retired.
#[test]
fn a_retired_node_is_read_in_history_and_a_local_edge_blocks_the_retirement() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "testo");
    apply(&path, &repo);
    let node = |vault: &str, key: &str| {
        call(
            &path,
            "s",
            "graph_get_node",
            json!({"vault":vault,"key":key}),
        )
    };
    let omitted = node("shared", "p:nota/omitted")["uid"].clone();
    let target = node("shared", "p:nota/vault-only")["uid"].clone();
    call(
        &path,
        "s",
        "graph_put_batch",
        json!({"vault":"shared","batch":{"nodes":[],"edges":[{"source":{"Existing":omitted},
            "predicate":"usa","target":{"Existing":target}}]}}),
    );
    let before = node("source", "p:nota/vault-only");
    let retired = ok(retirement(
        &path,
        "retire-knowledge",
        "source",
        "p:nota/vault-only",
    ));
    let old = call(
        &path,
        "s",
        "graph_get_node",
        json!({"vault":"source","uid":before["uid"],
            "revision":retired["revision"].as_u64().unwrap() - 1}),
    );
    assert_eq!(old["node"]["key"], "p:nota/vault-only", "{old}");
    export(&path, &repo, "source", "testo");
    let output = cli(
        &path,
        "import-conoscenza",
        "shared",
        &repo,
        &["--operativo", "op", "--formato", "testo"],
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!output.status.success(), "{report}");
    assert_eq!(
        states(&report["confronto"])["p:nota/vault-only"],
        "conflitto",
        "{report}"
    );
    assert_eq!(node("shared", "p:nota/vault-only")["uid"], target);
}

/// K7: a node restored after a retirement is not retired again by the folder
/// the other vault sends back, whether or not that vault has seen the restore.
#[test]
fn a_restored_node_survives_the_round_trip_between_two_vaults() {
    for format in ["testo", "arco"] {
        for b_sees_the_restore in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("config.json");
            config(&path);
            seed_apply(&path);
            let (ab, ba) = (dir.path().join("ab"), dir.path().join("ba"));
            let import = |vault: &str, op: &str, repo: &Path| {
                let output = cli(
                    &path,
                    "import-conoscenza",
                    vault,
                    repo,
                    &["--operativo", op, "--formato", format],
                );
                (
                    output.status.success(),
                    serde_json::from_slice::<Value>(&output.stdout).unwrap(),
                )
            };
            let present = |vault: &str| {
                let args = json!({"vault":vault,"key":"p:nota/b"}).to_string();
                let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
                    .args([
                        "cli",
                        path.to_str().unwrap(),
                        "s",
                        "call",
                        "graph_get_node",
                        &args,
                    ])
                    .output()
                    .unwrap();
                output.status.success()
                    && serde_json::from_slice::<Value>(&output.stdout)
                        .is_ok_and(|node| !node["uid"].is_null())
            };
            export(&path, &ab, "source", format);
            assert!(import("source", "op2", &ab).0);
            assert!(import("shared", "op", &ab).0);

            ok(retirement(&path, "retire-knowledge", "source", "p:nota/b"));
            export(&path, &ab, "source", format);
            assert!(import("shared", "op", &ab).0);
            assert!(!present("shared"));

            ok(retirement(&path, "restore-retired", "source", "p:nota/b"));
            if b_sees_the_restore {
                export(&path, &ab, "source", format);
                let (success, report) = import("shared", "op", &ab);
                assert!(success, "{report}");
                assert!(present("shared"), "{report}");
            }
            export(&path, &ba, "shared", format);
            let (success, report) = import("source", "op2", &ba);
            assert!(present("source"), "{format} {b_sees_the_restore}: {report}");
            assert_eq!(success, b_sees_the_restore, "{format}: {report}");
            if !success {
                assert_eq!(
                    states(&report["confronto"])["p:nota/b"],
                    "conflitto",
                    "{report}"
                );
            }
        }
    }
}

/// K7: a node restored where the retirement had been imported stays, though the folder that
/// retired it has not changed.
#[test]
fn a_restore_after_an_imported_retirement_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "testo");
    apply(&path, &repo);
    ok(retirement(&path, "retire-knowledge", "source", "p:nota/b"));
    export(&path, &repo, "source", "testo");
    apply(&path, &repo);
    ok(retirement(&path, "restore-retired", "shared", "p:nota/b"));
    let report = apply(&path, &repo);
    assert_eq!(
        states(&report["confronto"])["p:nota/b"],
        "cambiato_nel_vault",
        "{report}"
    );
    let node = call(
        &path,
        "s",
        "graph_get_node",
        json!({"vault":"shared","key":"p:nota/b"}),
    );
    assert!(!node["uid"].is_null(), "{node}");
}

/// K7, A -> B -> A: the restore made on the other machine reaches the one that retired, by
/// itself when the retirement is its base, otherwise through a conflict it can answer.
#[test]
fn a_restore_made_on_the_other_side_is_never_dropped_in_silence() {
    for format in ["testo", "arco"] {
        for case in ["aligned", "merge", "discard", "theirs", "ours"] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("config.json");
            config(&path);
            seed_apply(&path);
            let (ab, ba) = (dir.path().join("ab"), dir.path().join("ba"));
            let run = |vault: &str, op: &str, repo: &Path| {
                let output = cli(
                    &path,
                    "import-conoscenza",
                    vault,
                    repo,
                    &["--operativo", op, "--formato", format],
                );
                (
                    output.status.success(),
                    serde_json::from_slice::<Value>(&output.stdout).unwrap(),
                )
            };
            let present = |vault: &str| {
                let args = json!({"vault":vault,"key":"p:nota/b"}).to_string();
                let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
                    .args([
                        "cli",
                        path.to_str().unwrap(),
                        "s",
                        "call",
                        "graph_get_node",
                        &args,
                    ])
                    .output()
                    .unwrap();
                output.status.success()
                    && serde_json::from_slice::<Value>(&output.stdout)
                        .is_ok_and(|node| !node["uid"].is_null())
            };
            let declared = |repo: &Path| {
                let folder = if format == "testo" { "testo" } else { "arco" };
                let index = repo.join("conoscenza").join(folder).join("indice.json");
                serde_json::from_slice::<Value>(&std::fs::read(index).unwrap()).unwrap()["formato"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            };
            export(&path, &ab, "source", format);
            assert!(declared(&ab).ends_with("/1"));
            assert!(run("source", "op2", &ab).0);
            assert!(run("shared", "op", &ab).0);

            ok(retirement(&path, "retire-knowledge", "source", "p:nota/b"));
            export(&path, &ab, "source", format);
            assert!(declared(&ab).ends_with("/2"));
            if case == "aligned" {
                assert!(run("source", "op2", &ab).0);
            }
            assert!(run("shared", "op", &ab).0);
            ok(retirement(&path, "restore-retired", "shared", "p:nota/b"));
            export(&path, &ba, "shared", format);
            assert!(declared(&ba).ends_with("/2"));

            let (success, report) = run("source", "op2", &ba);
            if case == "aligned" {
                assert!(success && present("source"), "{format}: {report}");
                continue;
            }
            assert!(!success && !present("source"), "{format} {case}: {report}");
            assert_eq!(
                states(&report["confronto"])["p:nota/b"],
                "conflitto",
                "{report}"
            );
            assert_eq!(
                report["rami_conflitto"][0]["chiave"], "p:nota/b",
                "{report}"
            );
            if case == "theirs" || case == "ours" {
                let options = ["--operativo", "op2", "--formato", format, "--mode", case];
                ok(cli(&path, "import-conoscenza", "source", &ba, &options));
                assert_eq!(present("source"), case == "theirs", "{format} {case}");
                continue;
            }
            let mut answer = json!({"vault":"source","action":case,
                "branch":report["rami_conflitto"][0]["ramo"]});
            if case == "discard" {
                answer["outcome"] = json!("resta ritirato");
            }
            call(&path, "s", "branch_control", answer);
            let (success, report) = run("source", "op2", &ba);
            assert!(success, "{format} {case}: {report}");
            assert_eq!(
                present("source"),
                case == "merge",
                "{format} {case}: {report}"
            );
        }
    }
}

/// E-8a9a: the modes on a real conflict between two vaults; without a mode nothing is written.
#[test]
fn every_import_mode_does_what_it_says_on_a_real_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    config(&path);
    seed_apply(&path);
    let repo = dir.path().join("repo");
    export(&path, &repo, "source", "testo");
    apply(&path, &repo);
    let node = |key: &str, branch: Option<u64>| {
        let mut args = json!({"vault":"shared","key":key});
        if let Some(branch) = branch {
            args["branch"] = json!(branch);
        }
        call(&path, "s", "graph_get_node", args)
    };
    // a and b diverge on both sides.
    for name in ["a", "b"] {
        let uid = node(&format!("p:nota/{name}"), None)["uid"].clone();
        call(
            &path,
            "s",
            "graph_update_node",
            json!({"vault":"shared","uid":uid,"horizon":7}),
        );
        edit_body(
            &repo.join(format!("conoscenza/testo/nota/{name}.md")),
            "folder side",
        );
    }
    let (a, b) = (node("p:nota/a", None), node("p:nota/b", None));
    let run = |options: &[&str]| {
        let mut all = vec!["--operativo", "op", "--formato", "testo"];
        all.extend_from_slice(options);
        let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .args([
                "cli",
                path.to_str().unwrap(),
                "s",
                "import-conoscenza",
                "shared",
            ])
            .arg(&repo)
            .args(all)
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
        (
            output.status.success(),
            report,
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };
    let unchanged = || {
        assert_eq!(node("p:nota/a", None), a);
        assert_eq!(node("p:nota/b", None), b);
    };

    // Default and preview: the two versions of each conflict, nothing written.
    for options in [&[][..], &["--mode", "preview"]] {
        let (success, report, _) = run(options);
        assert!(!success, "{report}");
        assert_eq!(report["prova"], true, "{report}");
        assert_eq!(
            report["conflict_versions"].as_array().unwrap().len(),
            2,
            "{report}"
        );
        unchanged();
    }
    // Merge with one choice missing, or one naming no conflict: main is not written.
    let (success, report, _) = run(&["--mode", "merge", "--take", "p:nota/a=theirs"]);
    assert!(!success && report["applicato"] == false, "{report}");
    unchanged();
    let (success, report, _) = run(&[
        "--mode",
        "merge",
        "--take",
        "p:nota/a=theirs",
        "--take",
        "p:nota/b=ours",
        "--take",
        "p:nota/c=ours",
    ]);
    assert!(!success && report["applicato"] == false, "{report}");
    unchanged();
    assert!(run(&["--take", "p:nota/a=ours"]).2.contains("--take needs"));
    assert!(run(&["--mode", "ours", "--prova"]).2.contains("--prova"));

    // Branch: a waiting branch with the folder's version, main untouched, reused if repeated.
    let (success, report, error) = run(&["--mode", "branch"]);
    assert!(success, "{report} {error}");
    assert_eq!(report["applicato"], false, "{report}");
    let branch = report["ramo_attesa"].as_u64().unwrap();
    assert_eq!(report["receipt"]["mode"], "branch", "{report}");
    assert_ne!(node("p:nota/a", Some(branch)), a);
    unchanged();
    assert_eq!(run(&["--mode", "branch"]).1["ramo_attesa"], branch);
    call(
        &path,
        "s",
        "branch_control",
        json!({"vault":"shared","action":"discard",
        "branch":branch,"outcome":"reviewed"}),
    );

    // Merge with every choice: a takes the folder, b keeps the vault; the choice is remembered.
    let (success, report, error) = run(&[
        "--mode",
        "merge",
        "--take",
        "p:nota/a=theirs",
        "--take",
        "p:nota/b=ours",
    ]);
    assert!(success, "{report} {error}");
    assert_ne!(node("p:nota/a", None), a);
    assert_eq!(node("p:nota/b", None), b);
    assert_eq!(report["receipt"]["choices"]["p:nota/b"], "ours", "{report}");
    let receipts: Vec<_> = std::fs::read_dir(dir.path().join("receipts/shared"))
        .unwrap()
        .collect();
    assert!(receipts.len() >= 2);
    let (success, report, _) = run(&[]);
    assert!(success, "{report}");
    assert_eq!(
        states(&report)["p:nota/b"],
        "cambiato_nel_vault",
        "{report}"
    );

    // Ours applies the rest and keeps mine; theirs takes the folder.
    for (mode, taken) in [("ours", false), ("theirs", true)] {
        let uid = node("p:nota/c", None)["uid"].clone();
        let horizon = if taken { 5 } else { 6 };
        call(
            &path,
            "s",
            "graph_update_node",
            json!({"vault":"shared","uid":uid,"horizon":horizon}),
        );
        edit_body(
            &repo.join("conoscenza/testo/nota/c.md"),
            &format!("folder {mode}"),
        );
        let before = node("p:nota/c", None);
        let (success, report, error) = run(&["--mode", mode]);
        assert!(success, "{mode}: {report} {error}");
        assert_eq!(node("p:nota/c", None) != before, taken, "{mode}: {report}");
    }
}

/// E-8a9a with K7: a retirement of a node changed here is a conflict that the modes answer.
#[test]
fn the_modes_answer_a_retirement_that_conflicts() {
    for (mode, kept) in [("ours", true), ("theirs", false)] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        config(&path);
        seed_apply(&path);
        let repo = dir.path().join("repo");
        export(&path, &repo, "source", "testo");
        apply(&path, &repo);
        let node = || {
            call(
                &path,
                "s",
                "graph_get_node",
                json!({"vault":"shared","key":"p:nota/c"}),
            )
        };
        let uid = node()["uid"].clone();
        call(
            &path,
            "s",
            "graph_update_node",
            json!({"vault":"shared","uid":uid,"horizon":7}),
        );
        ok(retirement(&path, "retire-knowledge", "source", "p:nota/c"));
        export(&path, &repo, "source", "testo");
        let options = ["--operativo", "op", "--formato", "testo", "--mode", mode];
        let report = ok(cli(&path, "import-conoscenza", "shared", &repo, &options));
        let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .args(["cli", path.to_str().unwrap(), "s", "call", "graph_get_node"])
            .arg(json!({"vault":"shared","key":"p:nota/c"}).to_string())
            .output()
            .unwrap();
        let present = serde_json::from_slice::<Value>(&output.stdout)
            .is_ok_and(|node| !node["uid"].is_null());
        assert_eq!(present, kept, "{mode}: {report}");
        // The answer is remembered: the same folder asks nothing again.
        ok(cli(
            &path,
            "import-conoscenza",
            "shared",
            &repo,
            &options[..4],
        ));
    }
}

/// Two machines on one config: `source` is A (aligned on `op2`), `shared` is B (on `op`).
struct Pair {
    dir: tempfile::TempDir,
    path: std::path::PathBuf,
    format: &'static str,
    step: std::cell::Cell<u32>,
}

impl Pair {
    /// Both aligned on the same folder; `b -next-> c` besides the seeded `a -old-> b`.
    fn new(format: &'static str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        config(&path);
        seed_apply(&path);
        let pair = Pair {
            dir,
            path,
            format,
            step: Default::default(),
        };
        let uid = |key: &str| {
            call(
                &pair.path,
                "s",
                "graph_get_node",
                json!({"vault":"source","key":key}),
            )["uid"]
                .clone()
        };
        let (b, c) = (uid("p:nota/b"), uid("p:nota/c"));
        call(
            &pair.path,
            "s",
            "graph_put_batch",
            json!({"vault":"source","batch":{"nodes":[],"edges":[{"source":{"Existing":b},
                "predicate":"next","target":{"Existing":c}}]}}),
        );
        let first = pair.folder("source");
        assert!(pair.import("source", &first).0);
        assert!(pair.import("shared", &first).0);
        pair
    }

    fn folder(&self, vault: &str) -> std::path::PathBuf {
        self.step.set(self.step.get() + 1);
        let repo = self.dir.path().join(format!("f{}", self.step.get()));
        export(&self.path, &repo, vault, self.format);
        repo
    }

    fn import(&self, vault: &str, repo: &Path) -> (bool, Value) {
        let op = if vault == "source" { "op2" } else { "op" };
        let options = ["--operativo", op, "--formato", self.format];
        let output = cli(&self.path, "import-conoscenza", vault, repo, &options);
        let report = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)));
        (output.status.success(), report)
    }

    fn branches(&self, vault: &str, report: &Value, action: &str) {
        for waiting in report["rami_conflitto"].as_array().unwrap() {
            let mut args = json!({"vault":vault,"action":action,"branch":waiting["ramo"]});
            if action == "discard" {
                args["outcome"] = json!("no");
            }
            call(&self.path, "s", "branch_control", args);
        }
    }

    /// Merges every conflict until the folder imports; returns how many times it asked.
    fn settle(&self, vault: &str, repo: &Path) -> u32 {
        for asked in 0..4 {
            let (success, report) = self.import(vault, repo);
            if success {
                return asked;
            }
            assert!(
                !report["rami_conflitto"].as_array().unwrap().is_empty(),
                "{report}"
            );
            self.branches(vault, &report, "merge");
        }
        panic!("the folder never imports");
    }

    /// Whether `from` names `to` in the edges of a fresh export of the vault.
    fn edge(&self, vault: &str, from: &str, to: &str) -> bool {
        self.step.set(self.step.get() + 1);
        let repo = self.dir.path().join(format!("f{}", self.step.get()));
        export(&self.path, &repo, vault, "arco");
        files(&repo.join("conoscenza/arco"))
            .iter()
            .filter(|(file, _)| file.contains(&format!("nota/{from}.")))
            .any(|(_, bytes)| {
                let entry: Value = serde_json::from_slice(bytes).unwrap();
                entry["archi"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|e| e["a"] == format!("p:nota/{to}"))
            })
    }

    fn gesture(&self, mode: &str, vault: &str, name: &str) {
        ok(retirement(
            &self.path,
            mode,
            vault,
            &format!("p:nota/{name}"),
        ));
    }

    fn touch(&self, vault: &str, name: &str) {
        let key = format!("p:nota/{name}");
        let node = call(
            &self.path,
            "s",
            "graph_get_node",
            json!({"vault":vault,"key":key}),
        );
        call(
            &self.path,
            "s",
            "graph_update_node",
            json!({"vault":vault,"uid":node["uid"],"horizon":7}),
        );
    }

    fn horizon(&self, vault: &str, name: &str) -> u64 {
        let key = format!("p:nota/{name}");
        let node = call(
            &self.path,
            "s",
            "graph_get_node",
            json!({"vault":vault,"key":key}),
        );
        node["node"]["horizon"]
            .as_u64()
            .unwrap_or_else(|| panic!("{node}"))
    }

    /// A retires `names`, B takes it, B restores them.
    fn restored_on_b(&self, names: &[&str]) {
        for name in names {
            self.gesture("retire-knowledge", "source", name);
        }
        let ab = self.folder("source");
        assert!(self.import("shared", &ab).0);
        for name in names {
            self.gesture("restore-retired", "shared", name);
        }
    }
}

/// K7: the edges come back with the node, or it is asked.
#[test]
fn edges_toward_a_restored_node_are_never_lost_in_silence() {
    for format in ["testo", "arco"] {
        // Merge: node and both edges together; a second round leaves no difference.
        let pair = Pair::new(format);
        pair.restored_on_b(&["b"]);
        let ba = pair.folder("shared");
        assert_eq!(pair.settle("source", &ba), 1, "{format}");
        assert!(
            pair.edge("source", "a", "b") && pair.edge("source", "b", "c"),
            "{format}"
        );
        let ab = pair.folder("source");
        assert_eq!(pair.settle("shared", &ab), 0, "{format}");
        assert!(
            pair.edge("shared", "a", "b") && pair.edge("shared", "b", "c"),
            "{format}"
        );

        // Discard: neither, and it is not asked again.
        let pair = Pair::new(format);
        pair.restored_on_b(&["b"]);
        let ba = pair.folder("shared");
        let (success, report) = pair.import("source", &ba);
        assert!(!success, "{report}");
        pair.branches("source", &report, "discard");
        assert_eq!(pair.settle("source", &ba), 0, "{format}");
        assert!(!pair.edge("source", "a", "b"), "{format}");

        // The retirement is the common base: node and edge come back by themselves.
        let pair = Pair::new(format);
        pair.gesture("retire-knowledge", "source", "b");
        let ab = pair.folder("source");
        assert!(pair.import("source", &ab).0);
        assert!(pair.import("shared", &ab).0);
        pair.gesture("restore-retired", "shared", "b");
        let ba = pair.folder("shared");
        assert_eq!(pair.settle("source", &ba), 0, "{format}");
        assert!(
            pair.edge("source", "a", "b") && pair.edge("source", "b", "c"),
            "{format}"
        );

        // a changed on A too: asked about a, and the edge is there once it is answered.
        let pair = Pair::new(format);
        pair.restored_on_b(&["b"]);
        pair.touch("source", "a");
        let ba = pair.folder("shared");
        let (success, report) = pair.import("source", &ba);
        assert!(!success, "{report}");
        assert_eq!(
            states(&report["confronto"])["p:nota/a"],
            "conflitto",
            "{report}"
        );
        pair.branches("source", &report, "merge");
        pair.settle("source", &ba);
        assert!(pair.edge("source", "a", "b"), "{format}");

        // Both ends retired and restored: the edge comes back, always by being asked.
        let pair = Pair::new(format);
        pair.restored_on_b(&["a", "b"]);
        let ba = pair.folder("shared");
        assert!(pair.settle("source", &ba) >= 1, "{format}");
        assert!(
            pair.edge("source", "a", "b") && pair.edge("source", "b", "c"),
            "{format}"
        );
        assert_eq!(pair.settle("source", &ba), 0, "{format}");

        // The restore made on A reaches B with the edges.
        let pair = Pair::new(format);
        pair.gesture("retire-knowledge", "source", "b");
        let ab = pair.folder("source");
        assert!(pair.import("shared", &ab).0);
        pair.gesture("restore-retired", "source", "b");
        let ab = pair.folder("source");
        assert_eq!(pair.settle("shared", &ab), 0, "{format}");
        assert!(
            pair.edge("shared", "a", "b") && pair.edge("shared", "b", "c"),
            "{format}"
        );
    }
}

/// K7, N7: a restore made by hand stands against the retirement already taken, not a new one.
#[test]
fn a_new_retirement_asks_again_after_a_restore_by_hand() {
    for format in ["testo", "arco"] {
        let pair = Pair::new(format);
        pair.gesture("retire-knowledge", "source", "b");
        let first = pair.folder("source");
        assert!(pair.import("shared", &first).0);
        pair.gesture("restore-retired", "shared", "b");
        assert_eq!(pair.settle("shared", &first), 0, "{format}");
        assert!(pair.edge("shared", "a", "b"), "{format}");
        pair.gesture("restore-retired", "source", "b");
        pair.gesture("retire-knowledge", "source", "b");
        let again = pair.folder("source");
        let (success, report) = pair.import("shared", &again);
        assert!(!success, "{format}: {report}");
        assert_eq!(
            states(&report["confronto"])["p:nota/b"],
            "conflitto",
            "{report}"
        );
    }
}

/// K7: discard keeps the node and the edges toward it, also
/// on the next import of the same folder.
#[test]
fn a_discarded_retirement_keeps_the_edges_toward_the_node() {
    for format in ["testo", "arco"] {
        for (a, b) in [("source", "shared"), ("shared", "source")] {
            let p = Pair::new(format);
            p.touch(b, "b");
            p.gesture("retire-knowledge", a, "b");
            let repo = p.folder(a);
            let (ok, r) = p.import(b, &repo);
            assert!(!ok, "{format} {a}>{b}: {r}");
            p.branches(b, &r, "discard");
            for turn in 0..2 {
                let (ok, r) = p.import(b, &repo);
                assert!(ok, "{format} {a}>{b} turn {turn}: {r}");
                assert!(p.edge(b, "a", "b"), "{format} {a}>{b} turn {turn}: {r}");
            }
        }
    }
}

/// K7 with the modes (A11): the conflict raised on the source of an edge is answered too.
#[test]
fn a_mode_answers_the_conflict_on_the_source_of_an_edge() {
    for (mode, theirs) in [("theirs", true), ("ours", false)] {
        let pair = Pair::new("testo");
        pair.restored_on_b(&["b"]);
        pair.touch("source", "a");
        let ba = pair.folder("shared");
        let options = ["--operativo", "op2", "--formato", "testo", "--mode", mode];
        for turn in 0..2 {
            let output = cli(&pair.path, "import-conoscenza", "source", &ba, &options);
            assert!(
                output.status.success(),
                "{mode} turn {turn}: {}",
                String::from_utf8_lossy(&output.stdout)
            );
            assert_eq!(pair.edge("source", "a", "b"), theirs, "{mode} turn {turn}");
        }
    }
}

/// 0.15.1: the conflict is on an edge only, so taking theirs adds
/// the edge and keeps what was changed only in the vault, on every road that answers it.
#[test]
fn taking_theirs_on_an_edge_conflict_keeps_the_change_made_only_in_the_vault() {
    // (format, source changed only here, restored target, road): a>b as it was found,
    // then b>c. Each case takes about a minute, so this is not the whole grid.
    for (format, source, target, road) in [
        ("testo", "a", "b", "theirs"),
        ("testo", "a", "b", "take"),
        ("testo", "a", "b", "branch"),
        ("testo", "b", "c", "theirs"),
        ("testo", "b", "c", "branch"),
        ("arco", "a", "b", "theirs"),
    ] {
        let case = format!("{format} {source}>{target} {road}");
        let pair = Pair::new(format);
        pair.restored_on_b(&[target]);
        pair.touch("source", source);
        let ba = pair.folder("shared");
        let take = format!("p:nota/{source}=theirs");
        let extra: &[&str] = match road {
            "theirs" => &["--mode", "theirs"],
            "take" => &["--mode", "merge", "--take", &take],
            _ => &[],
        };
        let mut options = vec!["--operativo", "op2", "--formato", format];
        options.extend_from_slice(extra);
        let mut output = cli(&pair.path, "import-conoscenza", "source", &ba, &options);
        // By branches: taking the source alone leaves the target asked, and the edge
        // waits with it; with no choice the source can be asked again once the
        // target is back.
        if road != "theirs" {
            assert!(!output.status.success(), "{case}");
            assert_eq!(pair.horizon("source", source), 7, "{case} waiting");
            options.truncate(4);
            pair.settle("source", &ba);
            output = cli(&pair.path, "import-conoscenza", "source", &ba, &options);
        }
        for turn in 0..2 {
            assert!(
                output.status.success(),
                "{case} turn {turn}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(pair.horizon("source", source), 7, "{case} turn {turn}");
            assert!(pair.edge("source", source, target), "{case} turn {turn}");
            output = cli(&pair.path, "import-conoscenza", "source", &ba, &options);
        }
    }
}

/// E-a79e: a document with fields is retired like a note: gone from reads, search and fields on
/// both copies, not brought back by the other copy, and restored whole.
#[test]
fn a_retired_document_leaves_every_copy_and_comes_back_on_restore() {
    for format in ["testo", "arco"] {
        let pair = Pair::new(format);
        let (path, local) = (pair.path.clone(), "scoperta/x");
        call(
            &path,
            "s",
            "corpus_import",
            json!({"vault":"source","document":{"key":local,"title":"Scoperta",
                "original":b"misura zeta","ring":"Public","scope":0,
                "segments":[{"text":"misura zeta","location":{"Lines":{"first":1,"last":1}}}],
                "claims":[],
                "subject":{"kind":"modello","name":"m1"},"fields":{"banda":60}}}),
        );
        // The first use of a new scope or subject: both copies agree before the retirement.
        let first = pair.folder("source");
        assert_eq!(pair.settle("shared", &first), 0, "{format}");

        let seen = |vault: &str| {
            let read = call(
                &path,
                "s",
                "corpus_document",
                json!({"vault":vault,"key":local}),
            );
            let found = call(
                &path,
                "s",
                "corpus_search",
                json!({"vault":vault,"query":"zeta"}),
            );
            let selected = call(
                &path,
                "s",
                "corpus_select",
                json!({"vault":vault,"kind":"modello"}),
            );
            (read.to_string(), found.to_string(), selected.to_string())
        };
        let present = |vault: &str, expected: bool, step: &str| {
            let (read, found, selected) = seen(vault);
            assert_eq!(
                read.contains("Scoperta"),
                expected,
                "{format} {step} read {read}"
            );
            assert_eq!(
                found.contains(local),
                expected,
                "{format} {step} search {found}"
            );
            assert_eq!(
                selected.contains(local),
                expected,
                "{format} {step} select {selected}"
            );
        };
        present("source", true, "start");
        present("shared", true, "start");

        // By the key of the folder here, by the key of the vault for the restore.
        ok(retirement(
            &path,
            "retire-knowledge",
            "source",
            "p:documento/scoperta/x",
        ));
        present("source", false, "retired");
        let retired = pair.folder("source");
        assert_eq!(pair.settle("shared", &retired), 0, "{format}");
        present("shared", false, "travelled");
        // Back and forth again: the other copy does not bring it back.
        let back = pair.folder("shared");
        assert_eq!(pair.settle("source", &back), 0, "{format}");
        present("source", false, "round trip");

        ok(retirement(&path, "restore-retired", "source", local));
        present("source", true, "restored");
        let restored = pair.folder("source");
        assert_eq!(pair.settle("shared", &restored), 0, "{format}");
        present("shared", true, "restore travelled");
    }
}

/// E-a79e: a copy that changed the document since the last exchange is asked, and the answer
/// is applied both ways.
#[test]
fn a_document_retired_on_one_side_and_changed_on_the_other_is_asked() {
    for action in ["merge", "discard"] {
        let pair = Pair::new("testo");
        let path = pair.path.clone();
        let write = |vault: &str, text: &str| {
            call(
                &path,
                "s",
                "corpus_import",
                json!({"vault":vault,"document":{"key":"d.md","title":"D","original":text.as_bytes(),
                    "ring":"Public","scope":0,"claims":[],
                    "segments":[{"text":text,"location":{"Lines":{"first":1,"last":1}}}]}}),
            );
        };
        write("source", "uno");
        let first = pair.folder("source");
        assert_eq!(pair.settle("shared", &first), 0);
        write("shared", "due");
        ok(retirement(&path, "retire-knowledge", "source", "d.md"));
        let retired = pair.folder("source");
        let (success, report) = pair.import("shared", &retired);
        assert!(!success, "{report}");
        pair.branches("shared", &report, action);
        assert_eq!(pair.settle("shared", &retired), 0, "{action}");
        let found = call(
            &path,
            "s",
            "corpus_search",
            json!({"vault":"shared","query":"due"}),
        );
        assert_eq!(
            found.to_string().contains("d.md"),
            action == "discard",
            "{action} {found}"
        );
    }
}

/// E-a79e: the claims go with the retired document, and an edge citing it keeps exporting.
#[test]
fn a_retired_document_takes_its_claims_and_keeps_the_edges_that_cite_it() {
    let pair = Pair::new("arco");
    let path = pair.path.clone();
    let doc = call(
        &path,
        "s",
        "corpus_import",
        json!({"vault":"source","document":{"key":"fonte.md","title":"Fonte","original":b"uno",
            "ring":"Public","scope":0,
            "segments":[{"text":"uno","location":{"Lines":{"first":1,"last":1}}}],
            "claims":[{"subject":{"kind":"modello","name":"m1"},"predicate":"usa",
                "object":{"kind":"driver","name":"dx"},"segment":0}]}}),
    )["document"]
        .as_u64()
        .unwrap();
    {
        let v = arco_core::Vault::open(
            pair.dir.path().join("source"),
            arco_core::PersistMode::Buffer,
        )
        .unwrap();
        let s = v.snapshot().unwrap();
        let a = s.node_by_key("p:nota/a").unwrap().unwrap();
        let c = s.node_by_key("p:nota/c").unwrap().unwrap();
        v.graph_put_sourced_batch_on(
            0,
            arco_proto::SourcedBatch {
                document: doc,
                nodes: vec![],
                edges: vec![arco_proto::SourcedEdge {
                    edge: arco_proto::NewEdge {
                        source: arco_proto::Endpoint::Existing(a),
                        target: arco_proto::Endpoint::Existing(c),
                        predicate: "cites".into(),
                        properties: Default::default(),
                    },
                    lines: arco_proto::LineRange { first: 1, last: 1 },
                }],
            },
        )
        .unwrap();
        v.flush().unwrap();
    }
    let first = pair.folder("source");
    assert_eq!(pair.settle("shared", &first), 0);
    let claims = |vault: &str| {
        call(
            &path,
            "s",
            "corpus_relations",
            json!({"vault":vault,"limit":50}),
        )
        .to_string()
    };
    assert!(claims("shared").contains("usa"), "{}", claims("shared"));
    ok(retirement(&path, "retire-knowledge", "source", "fonte.md"));
    assert!(!claims("source").contains("usa"), "{}", claims("source"));
    assert!(
        !retirement(&path, "retire-knowledge", "source", "fonte.md")
            .status
            .success()
    );
    let retired = pair.folder("source");
    assert_eq!(pair.settle("shared", &retired), 0);
    assert!(!claims("shared").contains("usa"), "{}", claims("shared"));
    assert!(pair.edge("source", "a", "c") && pair.edge("shared", "a", "c"));
    ok(retirement(
        &path,
        "restore-retired",
        "source",
        "p:documento/fonte.md",
    ));
    let restored = pair.folder("source");
    assert_eq!(pair.settle("shared", &restored), 0);
    assert!(claims("shared").contains("usa"), "{}", claims("shared"));
}
