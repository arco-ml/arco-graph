//! Block G5 of the distributed layers: `layer-sync`, from the command line. Cases L4, L5, L17
//! and L25 of chapter 14 of the contract. Publishing is G6: here the publisher exports its
//! copy and stamps the folder.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

use super::call;

fn run(config: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["cli", config.to_str().unwrap(), "agente"])
        .args(args)
        .output()
        .unwrap()
}

fn ok(config: &Path, args: &[&str]) -> Value {
    let output = run(config, args);
    assert!(
        output.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

/// A computer with the copy `s` and the notebook `q`.
fn computer(folder: &Path) -> PathBuf {
    std::fs::create_dir_all(folder).unwrap();
    let config = folder.join("config.json");
    let vault = |path: &str, shared: bool| json!({"path":path,"durability":"buffer","create":true,"shared_zone":shared});
    let grant = json!({"write":true,"manage":true});
    std::fs::write(
        &config,
        json!({"vaults":{"s":vault("s", true),"q":vault("q", false)},
            "sessions":{"agente":{"vaults":{"s":grant,"q":grant}}}})
        .to_string(),
    )
    .unwrap();
    config
}

struct Bench {
    folder: tempfile::TempDir,
    a: PathBuf,
    deposit: PathBuf,
}

impl Bench {
    /// A publisher of the layer `hw`, with nothing published yet.
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let a = computer(&folder.path().join("a"));
        let deposit = folder.path().join("deposit");
        std::fs::create_dir(&deposit).unwrap();
        let bench = Self { folder, a, deposit };
        let init = [
            "layer-init",
            "hw",
            bench.root(),
            "--vault",
            "s",
            "--notebook",
            "q",
            "--computer",
            "pca",
        ];
        ok(&bench.a, &init);
        call(
            &bench.a,
            "agente",
            "vault_set_project",
            json!({"vault":"s","project":"hw"}),
        );
        bench
    }

    fn root(&self) -> &str {
        self.deposit.to_str().unwrap()
    }

    fn join(&self, name: &str) -> PathBuf {
        let config = computer(&self.folder.path().join(name));
        let subscribe = [
            "layer-subscribe",
            "hw",
            self.root(),
            "--right",
            "read",
            "--vault",
            "s",
            "--notebook",
            "q",
            "--computer",
            name,
        ];
        ok(&config, &subscribe);
        config
    }

    /// The publisher writes the note `key` with `text`.
    fn note(&self, key: &str, text: &str) {
        call(
            &self.a,
            "agente",
            "graph_put_batch",
            json!({"vault":"s","batch":{"nodes":[{"key":key,"kind":"nota","original":text.as_bytes(),
                "access_ring":"Public","scope_id":0}],"edges":[]}}),
        );
    }

    fn document(&self, key: &str, text: &str) {
        call(
            &self.a,
            "agente",
            "corpus_transaction",
            json!({"vault":"s","operations":[{"document":{"key":key,"title":text,
                "ring":"Public","scope":0,"original":text.as_bytes(),"segments":[],"claims":[]}}]}),
        );
    }

    fn publish(&self) {
        ok(&self.a, &["export-conoscenza", "s", self.root()]);
        ok(&self.a, &["layer-stamp", self.root(), "hw", "pca"]);
    }

    /// A folder of the bench that does not exist yet.
    fn join_path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// The whole deposit as it is now, to give it back later.
    fn snapshot(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files = Vec::new();
        let mut pending = vec![self.deposit.clone()];
        while let Some(path) = pending.pop() {
            for entry in std::fs::read_dir(path).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    files.push((path.clone(), std::fs::read(path).unwrap()));
                }
            }
        }
        files
    }

    fn give(&self, snapshot: &[(PathBuf, Vec<u8>)]) {
        std::fs::remove_dir_all(&self.deposit).unwrap();
        for (path, bytes) in snapshot {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
    }
}

fn keys(answer: &Value, list: &str) -> Vec<String> {
    answer[list]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["key"].as_str().unwrap().to_owned())
        .collect()
}

/// A refused alignment: exit 1, the answer on stdout with its code, the state untouched.
fn refused(config: &Path, args: &[&str], code: &str) -> Value {
    let state = config.parent().unwrap().join("layers/hw.json");
    let before = std::fs::read(&state).ok();
    let output = run(config, args);
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|_| {
        panic!("{args:?}: {}", String::from_utf8_lossy(&output.stderr));
    });
    assert!(!output.status.success(), "{answer}");
    assert_eq!(answer["outcome"], "refused", "{answer}");
    assert_eq!(answer["code"], code, "{answer}");
    assert_eq!(std::fs::read(&state).ok(), before);
    answer
}

const SYNC: [&str; 2] = ["layer-sync", "hw"];

/// The files of an export, without the moment of a retirement.
fn files(export: &Path) -> std::collections::BTreeMap<String, Value> {
    let folder = export.join("conoscenza").join("arco");
    let index: Value =
        serde_json::from_slice(&std::fs::read(folder.join("indice.json")).unwrap()).unwrap();
    index["nodi"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| {
            let name = node["file"].as_str().unwrap().to_owned();
            let mut value: Value =
                serde_json::from_slice(&std::fs::read(folder.join(&name)).unwrap()).unwrap();
            value.as_object_mut().unwrap().remove("quando");
            (name, value)
        })
        .collect()
}

/// The keys of the live notes of the copy, as its own export lists them.
fn live(config: &Path, into: &Path) -> Vec<String> {
    ok(config, &["export-conoscenza", "s", into.to_str().unwrap()]);
    let into = into.join("conoscenza").join("arco");
    let index: Value =
        serde_json::from_slice(&std::fs::read(into.join("indice.json")).unwrap()).unwrap();
    let mut keys: Vec<String> = index["nodi"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| {
            let file = into.join(node["file"].as_str().unwrap());
            let entry: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            entry["stato"] != "ritirata"
        })
        .map(|node| node["chiave"].as_str().unwrap().to_owned())
        .collect();
    keys.sort();
    keys
}

#[test]
fn l4_three_generations_are_aligned_in_one_step_and_then_up_to_date() {
    let bench = Bench::new();
    bench.document("hw:nota/a", "one");
    bench.document("hw:nota/doc", "paper");
    bench.publish();
    let c = bench.join("pcc");
    let first = ok(&c, &SYNC);
    assert_eq!(first["outcome"], "applied");
    assert_eq!(first["firstSync"], true);
    assert_eq!(first["toGeneration"], 1);
    assert_eq!(keys(&first, "added"), ["hw:nota/a", "hw:nota/doc"]);

    bench.document("hw:nota/a", "two");
    bench.publish();
    bench.note("hw:nota/b", "b");
    bench.publish();
    ok(&bench.a, &["retire-knowledge", "s", "hw:nota/doc"]);
    bench.publish();
    let step = ok(&c, &SYNC);
    assert_eq!(step["fromGeneration"], 1, "{step}");
    assert_eq!(step["toGeneration"], 4);
    assert_eq!(step["firstSync"], false);
    assert_eq!(keys(&step, "added"), ["hw:nota/b"], "{step}");
    assert_eq!(keys(&step, "changed"), ["hw:nota/a"], "{step}");
    assert_eq!(keys(&step, "retired"), ["hw:nota/doc"], "{step}");
    assert_eq!(step["receipt"]["layer"], "hw");

    let receipts = c.parent().unwrap().join("receipts/s");
    let count = || std::fs::read_dir(&receipts).unwrap().count();
    let held = count();
    let again = ok(&c, &SYNC);
    assert_eq!(again["outcome"], "up_to_date");
    assert_eq!(count(), held);

    ok(&bench.a, &["restore-retired", "s", "hw:nota/doc"]);
    bench.publish();
    let back = ok(&c, &SYNC);
    assert_eq!(keys(&back, "restored"), ["hw:nota/doc"], "{back}");
}

#[test]
fn l5_and_l17_an_old_folder_is_refused_and_taken_only_by_choice() {
    let bench = Bench::new();
    bench.document("hw:nota/a", "one");
    bench.publish();
    let old = bench.snapshot();
    let b = bench.join("pcb");
    ok(&b, &SYNC);
    ok(&bench.a, &["retire-knowledge", "s", "hw:nota/a"]);
    bench.publish();
    bench.note("hw:nota/b", "b");
    bench.document("hw:nota/d", "due d");
    bench.publish();
    assert_eq!(keys(&ok(&b, &SYNC), "retired"), ["hw:nota/a"]);
    // Written on the copy by hand: the folder never held it. Since G7 such a write is
    // refused; a copy written by 0.16.0 still holds one, so it is made without the subscription.
    let state = b.parent().unwrap().join("layers/hw.json");
    let aside = state.with_extension("aside");
    std::fs::rename(&state, &aside).unwrap();
    // A version that old does not know the mark in the data either.
    arco_core::Vault::open(
        b.parent().unwrap().join("s"),
        arco_core::PersistMode::SyncAll,
    )
    .unwrap()
    .mark_layer_copy(None)
    .unwrap();
    call(
        &b,
        "agente",
        "corpus_transaction",
        json!({"vault":"s","operations":[{"document":{"key":"hw:nota/mano","title":"a mano",
            "ring":"Public","scope":0,"original":b"a mano".as_slice(),"segments":[],"claims":[]}}]}),
    );
    std::fs::rename(&aside, &state).unwrap();
    let now = bench.snapshot();

    bench.give(&old);
    let stale = refused(&b, &SYNC, "layer_stale");
    let message = stale["message"].as_str().unwrap();
    assert!(message.contains('1') && message.contains('3'), "{message}");
    // A number that the folder does not carry is not a choice of it.
    refused(&b, &["layer-sync", "hw", "--rollback", "2"], "layer_stale");

    let chosen = ok(&b, &["layer-sync", "hw", "--rollback", "1"]);
    assert_eq!(chosen["outcome"], "applied", "{chosen}");
    assert_eq!(keys(&chosen, "lostRetirements"), ["hw:nota/a"], "{chosen}");
    assert_eq!(keys(&chosen, "restored"), ["hw:nota/a"], "{chosen}");
    let out = ["hw:nota/b", "hw:nota/d", "hw:nota/mano"];
    assert_eq!(keys(&chosen, "droppedNotes"), out, "{chosen}");
    assert_eq!(keys(&chosen, "retired"), [""; 0], "{chosen}");
    assert_eq!(chosen["receipt"]["rollback"], 1);
    // The copy is the state of generation 1, not only the answer.
    assert_eq!(live(&b, &bench.join_path("after-rollback")), ["hw:nota/a"]);
    let found = call(
        &b,
        "agente",
        "corpus_search",
        json!({"vault":"s","query":"due d"}),
    );
    assert!(!found.to_string().contains("hw:nota/d"), "{found}");

    bench.give(&now);
    let forward = ok(&b, &SYNC);
    assert_eq!(keys(&forward, "retired"), ["hw:nota/a"], "{forward}");
    assert_eq!(
        keys(&forward, "added"),
        ["hw:nota/b", "hw:nota/d"],
        "{forward}"
    );
    assert_eq!(keys(&forward, "restored"), [""; 0], "{forward}");
    assert_eq!(keys(&forward, "lostRetirements"), [""; 0], "{forward}");
    assert_eq!(
        live(&b, &bench.join_path("after-forward")),
        ["hw:nota/b", "hw:nota/d"]
    );
    // And it is the folder of the publisher, file by file, with no trace of the way there.
    live(&bench.a, &bench.join_path("publisher"));
    assert_eq!(
        files(&bench.join_path("after-forward")),
        files(&bench.join_path("publisher"))
    );
    assert!(
        !files(&bench.join_path("after-rollback"))
            .keys()
            .any(|name| name.contains("mano"))
    );
}

#[test]
fn the_publisher_keeps_what_it_has_not_published_yet() {
    let bench = Bench::new();
    bench.note("hw:nota/a", "a");
    bench.publish();
    bench.document("hw:nota/bozza", "not published");
    let aligned = ok(&bench.a, &SYNC);
    assert_eq!(keys(&aligned, "droppedNotes"), [""; 0], "{aligned}");
    assert_eq!(
        live(&bench.a, &bench.join_path("publisher")),
        ["hw:nota/a", "hw:nota/bozza"]
    );
}

#[test]
fn l25_a_publisher_or_chain_that_does_not_hold_leaves_the_copy_as_it_is() {
    let bench = Bench::new();
    bench.document("hw:nota/a", "one");
    bench.publish();
    let b = bench.join("pcb");
    ok(&b, &SYNC);
    bench.document("hw:nota/a", "two");
    bench.publish();
    let good = bench.snapshot();
    let folder = bench.deposit.join("conoscenza");
    let edit = |change: &dyn Fn(&mut Value, &mut Value)| {
        bench.give(&good);
        let read = |name: &str| -> Value {
            serde_json::from_slice(&std::fs::read(folder.join(name)).unwrap()).unwrap()
        };
        let (mut manifest, mut chain) = (read("layer.json"), read("layer-chain.json"));
        change(&mut manifest, &mut chain);
        let bytes = serde_json::to_vec(&chain).unwrap();
        if manifest["chain"] != "keep" {
            manifest["chain"] = json!(format!("blake3:{}", blake3::hash(&bytes).to_hex()));
        }
        std::fs::write(folder.join("layer-chain.json"), bytes).unwrap();
        std::fs::write(folder.join("layer.json"), manifest.to_string()).unwrap();
    };
    edit(&|manifest, chain| {
        manifest["publisher"] = json!("pcz");
        chain["generations"][1]["publisher"] = json!("pcz");
    });
    refused(&b, &SYNC, "publisher_changed");
    edit(&|manifest, chain| {
        manifest["publisher"] = json!("pcz");
        chain["generations"][1]["publisher"] = json!("pcz");
        chain["generations"][1]["takeover"] = json!("transfer");
    });
    refused(&b, &SYNC, "publisher_changed");
    edit(&|manifest, _| manifest["chain"] = json!("keep"));
    std::fs::write(folder.join("layer-chain.json"), "{}").unwrap();
    refused(&b, &SYNC, "manifest_mismatch");
    edit(&|manifest, _| manifest["generation"] = json!(7));
    refused(&b, &SYNC, "manifest_mismatch");
    // A declared successor whose transfer the deposit does not prove.
    edit(&|manifest, chain| {
        manifest["publisher"] = json!("pcz");
        chain["generations"][0]["successor"] = json!("pcz");
        chain["generations"][1]["publisher"] = json!("pcz");
        chain["generations"][1]["takeover"] = json!("transfer");
    });
    // The base of the copy does not name the successor, the entry is the same otherwise.
    refused(&b, &SYNC, "publisher_changed");
    edit(&|_, chain| chain["generations"][0]["successor"] = json!("pcz"));
    refused(&b, &SYNC, "publisher_changed");

    // Another state with the number of the base: a fork.
    bench.give(&good);
    ok(&b, &SYNC);
    edit(&|manifest, chain| {
        manifest["index"] = chain["generations"][0]["index"].clone();
        chain["generations"][1]["index"] = manifest["index"].clone();
    });
    let output = run(&b, &SYNC);
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        ["layer_fork", "manifest_mismatch"].contains(&answer["code"].as_str().unwrap()),
        "{answer}"
    );
    let shown = ok(&b, &["layer-show", "hw"]);
    assert_eq!(shown["base"]["generation"], 2);
    assert_eq!(shown["publisher"], "pca");
}

/// Runs a CLI command that must be refused as a write on the copy.
fn read_only(config: &Path, args: &[&str]) {
    let output = run(config, args);
    let said = String::from_utf8_lossy(&output.stderr).into_owned()
        + &String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success(), "{args:?} was accepted: {said}");
    assert!(said.contains("layer_read_only"), "{args:?}: {said}");
}

fn writes(vault: &str) -> Vec<(&'static str, Value)> {
    let node = json!({"key":"hw:nota/mia","kind":"nota","original":b"mia","access_ring":"Public","scope_id":0});
    vec![
        (
            "graph_put_batch",
            json!({"vault":vault,"batch":{"nodes":[node],"edges":[]}}),
        ),
        (
            "corpus_transaction",
            json!({"vault":vault,"operations":[{"document":{"key":"hw:doc/mio","title":"mio",
                "ring":"Public","scope":0,"original":b"mio","segments":[],"claims":[]}}]}),
        ),
        ("corpus_purge", json!({"vault":vault,"key":"hw:nota/uno"})),
        (
            "branch_control",
            json!({"vault":vault,"action":"fork","branch":7,"name":"mio","premise":"prova"}),
        ),
    ]
}

// G7, case L2 of chapter 14.
#[test]
fn l2_a_direct_write_in_the_copy_is_refused_and_writes_nothing() {
    let bench = Bench::new();
    bench.note("hw:nota/uno", "uno");
    bench.publish();
    let b = bench.join("pcb");
    ok(&b, &["layer-sync", "hw"]);
    let export = |name: &str| {
        let into = bench.join_path(name);
        ok(&b, &["export-conoscenza", "s", into.to_str().unwrap()]);
        files(&into)
    };
    let before = export("before");

    for (method, parameters) in writes("s") {
        read_only(&b, &["call", method, &parameters.to_string()]);
    }
    read_only(&b, &["retire-knowledge", "s", "hw:nota/uno"]);
    read_only(
        &b,
        &["import-conoscenza", "s", bench.root(), "--mode", "theirs"],
    );
    assert_eq!(before, export("after"));

    // The notebook, and reading the copy, go on as before; so does the next alignment.
    let (method, parameters) = writes("q").swap_remove(0);
    ok(&b, &["call", method, &parameters.to_string()]);
    ok(
        &b,
        &[
            "call",
            "graph_get_node",
            &json!({"vault":"s","key":"hw:nota/uno"}).to_string(),
        ],
    );
    bench.note("hw:nota/due", "due");
    bench.publish();
    ok(&b, &["layer-sync", "hw"]);
    assert!(
        live(&b, &bench.join_path("aligned"))
            .iter()
            .any(|key| key.ends_with("due"))
    );
}

#[test]
fn l2_the_copy_is_known_by_its_folder_under_any_name() {
    let bench = Bench::new();
    bench.note("hw:nota/uno", "uno");
    bench.publish();
    let b = bench.join("b");
    ok(&b, &["layer-sync", "hw"]);
    let original = std::fs::read_to_string(&b).unwrap();
    let grant = json!({"write":true,"manage":true});
    let vault = |path: &str, shared: bool| json!({"path":path,"durability":"buffer","create":true,"shared_zone":shared});
    let other = |name: &str, vaults: Value| {
        let config = b.with_file_name(name);
        let grants: serde_json::Map<String, Value> = vaults
            .as_object()
            .unwrap()
            .keys()
            .map(|key| (key.clone(), grant.clone()))
            .collect();
        std::fs::write(
            &config,
            json!({"vaults":vaults,"sessions":{"agente":{"vaults":grants}}}).to_string(),
        )
        .unwrap();
        config
    };
    let second = other("second.json", json!({"altro":vault("s", true)}));
    let renamed = other(
        "renamed.json",
        json!({"copia":vault("s", true),"q":vault("q", false)}),
    );
    let moved = other(
        "moved.json",
        json!({"s":vault("s2", true),"q":vault("q", false)}),
    );
    let refused = |config: &Path, name: &str| {
        for (method, body) in writes(name) {
            read_only(config, &["call", method, &body.to_string()]);
        }
    };
    let state = b.with_file_name("layers").join("hw.json");
    let recorded = std::fs::read_to_string(&state).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&recorded).unwrap()["directory"],
        "s"
    );
    refused(&second, "altro");
    refused(&renamed, "copia");
    // The name moved to another folder: layer-sync would write there.
    refused(&moved, "s");
    call(
        &renamed,
        "agente",
        "graph_put_batch",
        writes("q")[0].1.clone(),
    );

    // A state written by 0.16.0 does not say the folder.
    let mut old: Value = serde_json::from_str(&recorded).unwrap();
    old.as_object_mut().unwrap().remove("directory");
    std::fs::write(&state, old.to_string()).unwrap();
    refused(&second, "altro");
    refused(&renamed, "copia");
    call(
        &renamed,
        "agente",
        "graph_put_batch",
        json!({"vault":"q","batch":{"nodes":[{"key":"hw:nota/altra","kind":"nota","original":b"altra",
            "access_ring":"Public","scope_id":0}],"edges":[]}}),
    );
    // The next alignment records it.
    assert_eq!(std::fs::read_to_string(&b).unwrap(), original);
    bench.note("hw:nota/due", "due");
    bench.publish();
    ok(&b, &["layer-sync", "hw"]);
    let now: Value = serde_json::from_slice(&std::fs::read(&state).unwrap()).unwrap();
    assert_eq!(now["directory"], "s");
}

/// G7: the mark is in the data, so the copy stays read-only when the state of this computer
/// no longer says anything about it.
#[test]
fn g7_the_copy_stays_read_only_without_its_state() {
    let bench = Bench::new();
    bench.note("hw:nota/a", "one");
    bench.publish();
    let b = bench.join("pcb");
    ok(&b, &SYNC);
    std::fs::remove_file(b.parent().unwrap().join("layers/hw.json")).unwrap();
    let output = run(&b, &["retire-knowledge", "s", "hw:nota/a"]);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("layer_read_only"), "{error}");
}
