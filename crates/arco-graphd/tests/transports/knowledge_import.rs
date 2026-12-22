//! K3c (coord-01, 14b052ed): `cli … import-conoscenza VAULT REPO` writes an E1 folder into an
//! empty vault. The titolare's test: export, import into an empty vault, export again: the same
//! bytes. An import reads and checks the whole folder first and writes nothing when it refuses;
//! edges to another project's nodes are not written and are listed.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

use super::call;

const VAULTS: [&str; 6] = ["m", "n", "o", "p", "q", "r"];

pub(super) fn config(path: &Path) {
    let mut vaults = serde_json::Map::new();
    let mut rights = serde_json::Map::new();
    for name in VAULTS {
        vaults.insert(
            name.into(),
            json!({"path":name,"durability":"buffer","create":true,"main_branch_ring":"Operational"}),
        );
        rights.insert(
            name.into(),
            json!({"write":true,"manage":true,"context":{"max_ring":"Operational","allowed_scopes":[1]}}),
        );
    }
    // Two narrower sessions on `p`: without the scope, and with the scope but only Public.
    let narrow = |ring: &str, scopes: Value| json!({"vaults":{"p":{"write":true,"manage":true,"context":{"max_ring":ring,"allowed_scopes":scopes}}}});
    let config = json!({"vaults":vaults,"sessions":{"agente":{"vaults":rights},
        "senza-scope":narrow("Operational",json!([])),"solo-public":narrow("Public",json!([1]))}});
    std::fs::write(path, config.to_string()).unwrap();
}

fn cli(path: &Path, mode: &str, vault: &str, repo: &Path) -> Output {
    cli_as(path, "agente", mode, vault, repo)
}

fn cli_as(path: &Path, session: &str, mode: &str, vault: &str, repo: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["cli", path.to_str().unwrap(), session, mode, vault])
        .arg(repo)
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

fn refused(output: Output) -> String {
    assert!(
        !output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    String::from_utf8(output.stderr).unwrap()
}

pub(super) fn files(folder: &Path) -> BTreeMap<String, Vec<u8>> {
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

fn copy(from: &Path, to: &Path) {
    for (name, bytes) in files(from) {
        let path = to.join(&name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

fn node(kind: &str, text: &str, ring: &str, scope: u64, key: &str) -> Value {
    json!({"kind":kind,"original":text.as_bytes(),"access_ring":ring,"scope_id":scope,"key":key})
}

pub(super) fn scope(path: &Path, vault: &str) {
    let registered = call(
        path,
        "agente",
        "scope_register",
        json!({"vault":vault,"name":"squadra"}),
    );
    assert_eq!(registered["scope"], 1, "{registered}");
}

/// The vault `m` with what E1 carries: documents with segments, claims, fields, references and
/// a sequence; a document with its own state and horizon; keyed nodes in a scope and in the
/// Operational ring; edges with state, confidence, cost and attributes, to a document, an
/// entity and a node.
pub(super) fn source(path: &Path) {
    call(
        path,
        "agente",
        "vault_set_project",
        json!({"vault":"m","project":"arco-graph"}),
    );
    scope(path, "m");
    let text = "# ESP32\nVedi la [scheda](scheda.md) e [[Wi-Fi]].\n";
    let note = call(
        path,
        "agente",
        "corpus_import",
        json!({"vault":"m","document_format":"markdown","document":{"key":"note/esp32.md",
        "title":"ESP32","ring":"Public","scope":0,"original":text.as_bytes(),
        "segments":[{"text":"Vedi la scheda.","location":{"Lines":{"first":2,"last":2}}}],
        "claims":[{"subject":{"kind":"Componente","name":"ESP32"},"predicate":"usa",
            "object":{"kind":"protocollo","name":"Wi  Fi"},"segment":0}],
        "subject":{"kind":"Componente","name":"ESP32"},
        "fields":{"stato":"scelto","pin":38,"wifi":true,"nota":null}}}),
    )["document"]
        .as_u64()
        .unwrap();
    call(
        path,
        "agente",
        "corpus_import",
        json!({"vault":"m","document":{"key":"note/scheda.md","title":"Scheda","ring":"Operational",
        "scope":1,"original":b"scheda","segments":[{"text":"scheda","location":{"Page":3}}],"claims":[]}}),
    );
    for line in ["prima riga", "seconda riga"] {
        call(
            path,
            "agente",
            "corpus_transaction",
            json!({"vault":"m","operations":[{"document":{"key":"registro/{n}","title":"riga {n}",
            "ring":"Public","scope":0,"original":line.as_bytes(),"segments":[],"claims":[]},
            "sequence":"registro/prove"}]}),
        );
    }
    call(
        path,
        "agente",
        "graph_update_node",
        json!({"vault":"m","uid":note,"status":"Approved","horizon":2}),
    );
    let relations = call(
        path,
        "agente",
        "corpus_relations",
        json!({"vault":"m","limit":10}),
    );
    let uses = relations["relations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|relation| relation["predicate"] == "usa")
        .unwrap();
    let esp32 = uses["subject_uid"].as_u64().unwrap();
    // Named only by a claim, not by fields.
    let wifi = uses["object_uid"].as_u64().unwrap();
    call(
        path,
        "agente",
        "graph_put_batch",
        json!({"vault":"m","batch":{
        "nodes":[
            node("decisione","si usa ESP32","Operational",1,"arco-graph:decisione/usa-esp32"),
            node("regola","una regola","Public",0,"arco-graph:regola/a/b:c%"),
        ],
        "edges":[
            {"source":{"New":0},"target":{"Existing":note},"predicate":"documenta",
             "status":"Approved","confidence":90,"weight_cost":0.3,"attrs_json":r#"{"perché":"prova"}"#.as_bytes()},
            {"source":{"New":0},"target":{"Existing":esp32},"predicate":"sceglie"},
            {"source":{"New":0},"target":{"Existing":wifi},"predicate":"si collega"},
            {"source":{"New":0},"target":{"New":1},"predicate":"applica","attrs_json":br#"{"b":[1,2],"a":{"z":null}}"#},
        ]}}),
    );
}

#[test]
fn export_import_into_an_empty_vault_and_export_again_give_the_same_bytes() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    source(&path);
    let first = folder.path().join("primo");
    let second = folder.path().join("secondo");
    let exported = ok(cli(&path, "export-conoscenza", "m", &first));
    assert_eq!(
        (
            exported["documenti"].clone(),
            exported["nodi"].clone(),
            exported["archi"].clone()
        ),
        (json!(4), json!(2), json!(4)),
        "{exported}"
    );

    // `n` has the same project, so it holds the project and its register line: still empty.
    // (A vault without a project takes the folder's: `p` in the next test.)
    call(
        &path,
        "agente",
        "vault_set_project",
        json!({"vault":"n","project":"arco-graph"}),
    );
    scope(&path, "n");
    let mut imported = ok(cli(&path, "import-conoscenza", "n", &first));
    // K8: the vault was backed up before being written.
    let backup = imported.as_object_mut().unwrap().remove("backup").unwrap();
    assert!(backup["n"].is_string(), "{backup}");
    // E-8a9a: the receipt says how and from where.
    let receipt = imported.as_object_mut().unwrap().remove("receipt").unwrap();
    assert_eq!(receipt["mode"], "merge", "{receipt}");
    assert!(receipt["source"]["index_blake3"].is_string(), "{receipt}");
    assert_eq!(
        imported,
        json!({"progetto":"arco-graph","cartella":"conoscenza/arco","documenti":4,"nodi":2,
        "archi":4,"sequenze":1,"archi_esterni":[]})
    );
    let again = ok(cli(&path, "export-conoscenza", "n", &second));
    assert_eq!(again["progetto"], "arco-graph", "{again}");
    let a = files(&first.join("conoscenza").join("arco"));
    let b = files(&second.join("conoscenza").join("arco"));
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    for (name, bytes) in &a {
        assert_eq!(
            String::from_utf8_lossy(bytes),
            String::from_utf8_lossy(&b[name]),
            "{name}"
        );
    }
    assert_eq!(a, b);

    // A failure while writing, after the documents went into the staging branch: the branch
    // is discarded and `r` stays empty, so the same folder goes in afterwards.
    let broken = folder.path().join("rotto");
    copy(
        &first.join("conoscenza").join("arco"),
        &broken.join("conoscenza").join("arco"),
    );
    let index = broken.join("conoscenza").join("arco").join("indice.json");
    let text = std::fs::read_to_string(&index).unwrap();
    std::fs::write(&index, text.replace("\"ultimo\":2", "\"ultimo\":1")).unwrap();
    scope(&path, "r");
    let error = refused(cli(&path, "import-conoscenza", "r", &broken));
    assert!(
        error.contains("a sequence number is outside its counter"),
        "{error}"
    );
    ok(cli(&path, "import-conoscenza", "r", &first));

    // The sequence goes on from its last number, and the references resolve again.
    let next = call(
        &path,
        "agente",
        "corpus_transaction",
        json!({"vault":"n","operations":[{"document":{"key":"registro/{n}","title":"riga {n}",
        "ring":"Public","scope":0,"original":b"terza riga","segments":[],"claims":[]},
        "sequence":"registro/prove"}]}),
    );
    assert!(next.to_string().contains("registro/3"), "{next}");
}

/// A refusal writes nothing: after every refusal the same vault still takes the import.
#[test]
fn an_import_refuses_what_it_cannot_take_whole_and_lists_edges_to_other_projects() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    call(
        &path,
        "agente",
        "vault_set_project",
        json!({"vault":"q","project":"arco-graph"}),
    );
    scope(&path, "q");
    let task = call(
        &path,
        "agente",
        "corpus_import",
        json!({"vault":"q","document":{"key":"plan/task/T-1","title":"T-1","ring":"Public","scope":0,
        "original":b"T-1","segments":[],"claims":[]}}),
    )["document"]
        .as_u64()
        .unwrap();
    call(
        &path,
        "agente",
        "graph_put_batch",
        json!({"vault":"q","batch":{
        "nodes":[node("decisione","in squadra","Public",1,"arco-graph:decisione/x")],
        "edges":[{"source":{"New":0},"target":{"Existing":task},"predicate":"per"}]}}),
    );
    let repo = folder.path().join("q");
    ok(cli(&path, "export-conoscenza", "q", &repo));
    let folder_of = |repo: &Path| repo.join("conoscenza").join("arco");

    // Not empty: `q` itself.
    let error = refused(cli(&path, "import-conoscenza", "q", &repo));
    assert!(error.contains("the vault is not empty"), "{error}");
    // Another project.
    call(
        &path,
        "agente",
        "vault_set_project",
        json!({"vault":"o","project":"arco-ken"}),
    );
    let error = refused(cli(&path, "import-conoscenza", "o", &repo));
    assert!(
        error.contains("the vault has the project \"arco-ken\", the folder \"arco-graph\""),
        "{error}"
    );
    // A scope the vault does not have.
    let error = refused(cli(&path, "import-conoscenza", "p", &repo));
    assert!(
        error.contains("scopes not registered in the vault: \"squadra\""),
        "{error}"
    );
    scope(&path, "p");
    // A file changed after the export, a file the index does not name, a file missing.
    let changed = folder.path().join("cambiato");
    copy(&folder_of(&repo), &folder_of(&changed));
    let file = folder_of(&changed).join("decisione").join("x.json");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("\"Public\"", "\"Operational\"")).unwrap();
    let error = refused(cli(&path, "import-conoscenza", "p", &changed));
    assert!(
        error.contains("the file decisione/x.json does not match its blake3"),
        "{error}"
    );
    // An original changed with its file and index made to agree: its own blake3 catches it.
    let changed_text = text.replace("\"in squadra\"", "\"in un'altra\"");
    std::fs::write(&file, &changed_text).unwrap();
    let index = folder_of(&changed).join("indice.json");
    let listed = std::fs::read_to_string(&index).unwrap().replace(
        &blake3::hash(text.as_bytes()).to_hex().to_string(),
        blake3::hash(changed_text.as_bytes()).to_hex().as_str(),
    );
    std::fs::write(&index, listed).unwrap();
    let error = refused(cli(&path, "import-conoscenza", "p", &changed));
    assert!(
        error.contains("\"arco-graph:decisione/x\": the original does not match its blake3"),
        "{error}"
    );
    let extra = folder.path().join("in-piu");
    copy(&folder_of(&repo), &folder_of(&extra));
    std::fs::write(folder_of(&extra).join("decisione").join("y.json"), "{}\n").unwrap();
    let error = refused(cli(&path, "import-conoscenza", "p", &extra));
    assert!(
        error.contains("files that indice.json does not name: \"decisione/y.json\""),
        "{error}"
    );
    std::fs::remove_file(folder_of(&extra).join("decisione").join("x.json")).unwrap();
    let error = refused(cli(&path, "import-conoscenza", "p", &extra));
    assert!(
        error.contains("the file decisione/x.json is missing"),
        "{error}"
    );
    // `p` still has no project after the refusals.
    let error = refused(cli(
        &path,
        "export-conoscenza",
        "p",
        &folder.path().join("vuoto"),
    ));
    assert!(error.contains("the vault has no project"), "{error}");

    // The edge to arco-plan has no node in `p`: not written, and listed.
    let imported = ok(cli(&path, "import-conoscenza", "p", &repo));
    assert_eq!(
        imported["archi_esterni"],
        json!([{"da":"arco-graph:decisione/x","predicato":"per","a":"arco-plan:task/T-1"}]),
        "{imported}"
    );
    assert_eq!(
        (imported["nodi"].clone(), imported["archi"].clone()),
        (json!(1), json!(0))
    );
    let again = folder.path().join("di-nuovo");
    let exported = ok(cli(&path, "export-conoscenza", "p", &again));
    assert_eq!(exported["archi"], 0, "{exported}");
}

/// E-23a74e01f325 (vault-01, c80a6853 and c51c7a25): the refusals no test named before. Each
/// folder is the good export changed in one point, with its index made to agree, so only the
/// check under test can stop it; the same vault takes the good folder afterwards.
#[test]
fn an_import_refuses_a_folder_that_does_not_agree_with_itself_or_with_the_session() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    call(
        &path,
        "agente",
        "vault_set_project",
        json!({"vault":"q","project":"arco-graph"}),
    );
    scope(&path, "q");
    call(
        &path,
        "agente",
        "graph_put_batch",
        json!({"vault":"q","batch":{"nodes":[node("decisione","in squadra","Public",1,"arco-graph:decisione/x")],"edges":[]}}),
    );
    let repo = folder.path().join("q");
    ok(cli(&path, "export-conoscenza", "q", &repo));
    scope(&path, "p");
    let folder_of = |repo: &Path| repo.join("conoscenza").join("arco");
    let read =
        |path: &Path| -> Value { serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap() };
    let write = |path: &Path, value: &Value| {
        std::fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap()
    };
    // A copy of the export where `change` edits the node's file and `index` the index; the
    // node's blake3 in the index follows the file.
    let variant = |name: &str, change: &dyn Fn(&mut Value), index: &dyn Fn(&mut Value)| {
        let repo_copy = folder.path().join(name);
        copy(&folder_of(&repo), &folder_of(&repo_copy));
        let file = folder_of(&repo_copy).join("decisione").join("x.json");
        let mut entry = read(&file);
        change(&mut entry);
        write(&file, &entry);
        let index_path = folder_of(&repo_copy).join("indice.json");
        let mut listed = read(&index_path);
        let digest = blake3::hash(&std::fs::read(&file).unwrap())
            .to_hex()
            .to_string();
        for item in listed["nodi"].as_array_mut().unwrap() {
            if item["chiave"] == "arco-graph:decisione/x" {
                item["blake3"] = json!(digest);
            }
        }
        index(&mut listed);
        write(&index_path, &listed);
        repo_copy
    };
    let same = |_: &mut Value| {};

    // The index names the node with a file that is not its own.
    let other_file = variant("altro-file", &same, &|index| {
        index["nodi"][0]["file"] = json!("decisione/z.json");
    });
    let error = refused(cli(&path, "import-conoscenza", "p", &other_file));
    assert!(
        error.contains("\"arco-graph:decisione/x\": its file is not decisione/z.json"),
        "{error}"
    );
    // The file holds another key than the index says.
    let other_key = variant(
        "altra-chiave",
        &|entry| entry["chiave"] = json!("arco-graph:decisione/w"),
        &|_| {},
    );
    let error = refused(cli(&path, "import-conoscenza", "p", &other_key));
    assert!(
        error.contains("the file decisione/x.json holds another key"),
        "{error}"
    );
    // The same key twice in the index.
    let twice = variant("due-volte", &same, &|index| {
        let first = index["nodi"][0].clone();
        index["nodi"].as_array_mut().unwrap().push(first);
    });
    let error = refused(cli(&path, "import-conoscenza", "p", &twice));
    assert!(
        error.contains("\"arco-graph:decisione/x\" is twice in indice.json"),
        "{error}"
    );
    // A session that does not have the node's scope.
    let error = refused(cli_as(
        &path,
        "senza-scope",
        "import-conoscenza",
        "p",
        &repo,
    ));
    assert!(
        error.contains("the scope \"squadra\" is outside the session"),
        "{error}"
    );
    // A node above the session's ring.
    let operational = variant(
        "operational",
        &|entry| entry["anello"] = json!("Operational"),
        &|_| {},
    );
    let error = refused(cli_as(
        &path,
        "solo-public",
        "import-conoscenza",
        "p",
        &operational,
    ));
    assert!(
        error.contains("classification exceeds the operator context"),
        "{error}"
    );

    // Nothing was written: `p` still has no project and takes the good folder.
    let error = refused(cli(
        &path,
        "export-conoscenza",
        "p",
        &folder.path().join("vuoto"),
    ));
    assert!(error.contains("the vault has no project"), "{error}");
    let imported = ok(cli(&path, "import-conoscenza", "p", &repo));
    assert_eq!(imported["nodi"], 1, "{imported}");
}

/// R-015: an import stopped halfway left its waiting branch active; its nodes made the vault
/// look not empty, and the refusal did not say why. Now the import names that branch first.
/// The test makes the branch the way a crash leaves it: forked from main, active.
#[test]
fn an_import_after_one_stopped_halfway_names_the_branch_to_discard() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    source(&path);
    let repo = folder.path().join("primo");
    ok(cli(&path, "export-conoscenza", "m", &repo));
    scope(&path, "o");
    let stopped = call(
        &path,
        "agente",
        "branch_control",
        json!({"vault":"o","action":"fork","branch":0,"name":"arco-conoscenza",
            "premise":"Importazione della conoscenza E1"}),
    )["branch_id"]
        .as_u64()
        .unwrap();
    let error = refused(cli(&path, "import-conoscenza", "o", &repo));
    assert!(
        error.contains(&format!(
            "an earlier import stopped halfway: branch {stopped}, discard it with branch_control discard"
        )),
        "{error}"
    );
    call(
        &path,
        "agente",
        "branch_control",
        json!({"vault":"o","action":"discard","branch":stopped,"outcome":"interrotto"}),
    );
    let imported = ok(cli(&path, "import-conoscenza", "o", &repo));
    assert_eq!(imported["nodi"], 2, "{imported}");
}

#[test]
fn a_second_import_keeps_the_copy_of_the_first_and_a_refused_one_copies_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    source(&path);
    let repo = folder.path().join("repo");
    ok(cli(&path, "export-conoscenza", "m", &repo));
    call(
        &path,
        "agente",
        "vault_set_project",
        json!({"vault":"n","project":"arco-graph"}),
    );
    scope(&path, "n");
    let list = || {
        let mut names: Vec<String> = std::fs::read_dir(folder.path().join("backups").join("n"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    ok(cli(&path, "import-conoscenza", "n", &repo));
    let before = list();
    assert_eq!(before.len(), 1);
    // Refused: no new copy, the earlier one stays.
    assert!(!cli(&path, "import-conoscenza", "n", &repo).status.success());
    assert_eq!(list(), before);
    // A later backup of the same day does not push out the pre-import copy.
    call(&path, "agente", "vault_backup", json!({"vault":"n"}));
    call(&path, "agente", "vault_backup", json!({"vault":"n"}));
    let after = list();
    assert!(after.contains(&before[0]), "{after:?}");
    assert_eq!(after.len(), 2, "{after:?}");
}
