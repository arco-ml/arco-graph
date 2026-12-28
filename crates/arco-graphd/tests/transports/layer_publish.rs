//! Block G6 of the distributed layers: `layer-publish`, from the command line. Cases L3, L8
//! and L27 of chapter 14 of the contract, without `layer-stamp`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

use super::call;

fn command(config: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_arco-graphd"));
    command
        .args(["cli", config.to_str().unwrap(), "agente"])
        .args(args);
    command
}

fn run(config: &Path, args: &[&str]) -> Output {
    command(config, args).output().unwrap()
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

fn refused(config: &Path, args: &[&str], code: &str) {
    let output = run(config, args);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && error.contains(&format!("{code}:")),
        "{args:?}: {error}{}",
        String::from_utf8_lossy(&output.stdout)
    );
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

/// Every file under `folder`, with its bytes.
fn files(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(path) = pending.pop() {
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                found.push((
                    path.strip_prefix(folder).unwrap().to_path_buf(),
                    std::fs::read(&path).unwrap(),
                ));
            }
        }
    }
    found.sort();
    found
}

fn put_back(folder: &Path, saved: &[(PathBuf, Vec<u8>)]) {
    std::fs::remove_dir_all(folder).unwrap();
    for (path, bytes) in saved {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

struct Bench {
    folder: tempfile::TempDir,
    a: PathBuf,
    deposit: PathBuf,
}

impl Bench {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let a = computer(&folder.path().join("a"));
        let deposit = folder.path().join("deposit");
        std::fs::create_dir(&deposit).unwrap();
        let bench = Self { folder, a, deposit };
        ok(
            &bench.a,
            &[
                "layer-init",
                "hw",
                bench.root(),
                "--vault",
                "s",
                "--notebook",
                "q",
                "--computer",
                "pca",
            ],
        );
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

    fn join(&self, name: &str, right: &str) -> PathBuf {
        let config = computer(&self.folder.path().join(name));
        ok(
            &config,
            &[
                "layer-subscribe",
                "hw",
                self.root(),
                "--right",
                right,
                "--vault",
                "s",
                "--notebook",
                "q",
                "--computer",
                name,
            ],
        );
        config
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

    fn publish(&self) -> Value {
        ok(&self.a, &["layer-publish", "hw"])
    }

    /// The deposit is whole, at the generation the answer says.
    fn whole(&self) -> u64 {
        ok(&self.a, &["layer-check", self.root(), "hw"])["generation"]
            .as_u64()
            .unwrap()
    }
}

#[test]
fn l3_only_the_publisher_publishes_and_the_others_change_no_byte() {
    let bench = Bench::new();
    bench.document("hw:nota/a", "one");
    let b = bench.join("pcb", "publish");
    let c = bench.join("pcc", "read");
    // Before the first generation and after it.
    refused(&b, &["layer-publish", "hw"], "not_publisher");
    let notice = bench.publish();
    assert_eq!(notice["notice"], "layer_published");
    assert_eq!(notice["generation"], 1);
    assert_eq!(ok(&bench.a, &["layer-show", "hw"])["base"]["generation"], 1);
    assert_eq!(ok(&bench.a, &["layer-sync", "hw"])["outcome"], "up_to_date");
    let before = files(&bench.deposit);
    ok(&b, &["layer-sync", "hw"]);
    for other in [&b, &c] {
        refused(other, &["layer-publish", "hw"], "not_publisher");
    }
    assert_eq!(files(&bench.deposit), before);
}

#[test]
fn l8_an_old_backup_cannot_publish_until_it_is_aligned() {
    let bench = Bench::new();
    bench.document("hw:nota/a", "one");
    bench.publish();
    let computer = bench.a.parent().unwrap();
    let whole = files(computer);
    let vault = files(&computer.join("s"));
    bench.document("hw:nota/b", "two");
    ok(&bench.a, &["retire-knowledge", "s", "hw:nota/a"]);
    bench.publish();
    let deposit = files(&bench.deposit);

    // The whole computer goes back: its base is older than the folder.
    put_back(computer, &whole);
    refused(&bench.a, &["layer-publish", "hw"], "publish_behind");
    assert_eq!(files(&bench.deposit), deposit);
    let step = ok(&bench.a, &["layer-sync", "hw"]);
    assert_eq!(step["toGeneration"], 2, "{step}");
    assert_eq!(bench.publish()["generation"], 3);

    // Only the copy goes back (restore-backup): the state still says generation 3.
    put_back(&computer.join("s"), &vault);
    let deposit = files(&bench.deposit);
    refused(&bench.a, &["layer-publish", "hw"], "publish_behind");
    assert_eq!(files(&bench.deposit), deposit);
    assert_eq!(ok(&bench.a, &["layer-sync", "hw"])["outcome"], "applied");
    assert_eq!(bench.publish()["generation"], 4);
}

#[test]
fn l27_a_publication_or_an_alignment_that_is_killed_leaves_a_whole_state() {
    let bench = Bench::new();
    for number in 0..60 {
        bench.document(&format!("hw:nota/n{number:02}"), "text");
    }
    bench.publish();
    let b = bench.join("pcb", "read");
    ok(&b, &["layer-sync", "hw"]);
    let mut generation = 1;
    // Killed at growing moments, from the start of the process to past its end.
    for round in 0..12 {
        bench.document(&format!("hw:nota/r{round:02}"), "more");
        let mut child = command(&bench.a, &["layer-publish", "hw"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(60 * round));
        let _ = child.kill();
        child.wait().unwrap();
        // A reader finds the old generation or the new one, whole.
        let found = bench.whole();
        assert!(
            found == generation || found == generation + 1,
            "{round}: {found}"
        );
        generation = found;
        let next = bench.publish()["generation"].as_u64().unwrap();
        assert!(next > generation, "{round}: {next}");
        generation = next;
        assert_eq!(bench.whole(), generation);
        assert!(!bench.deposit.join(".layer-publish").exists());
        assert!(!bench.deposit.join(".layer-replaced").exists());

        let mut child = command(&b, &["layer-sync", "hw"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(60 * round));
        let _ = child.kill();
        child.wait().unwrap();
        let answer = ok(&b, &["layer-sync", "hw"]);
        assert_ne!(answer["outcome"], "refused", "{answer}");
        assert_eq!(
            ok(&b, &["layer-show", "hw"])["base"]["generation"].as_u64(),
            Some(generation)
        );
    }
    // What a stop between the two renames leaves, made by hand.
    std::fs::create_dir(bench.deposit.join(".layer-replaced")).unwrap();
    std::fs::rename(
        bench.deposit.join("conoscenza"),
        bench.deposit.join(".layer-replaced/conoscenza"),
    )
    .unwrap();
    assert_eq!(bench.publish()["generation"].as_u64(), Some(generation + 1));
}

/// The publisher is killed after the old folder has left and before the new one is in place.
// The stop between the two renames exists only in debug builds.
#[cfg(debug_assertions)]
#[test]
fn l27_killed_between_the_two_renames_the_layer_is_still_read_whole() {
    let bench = Bench::new();
    bench.document("hw:nota/a", "one");
    bench.publish();
    let b = bench.join("pcb", "read");
    ok(&b, &["layer-sync", "hw"]);
    bench.document("hw:nota/b", "two");
    let stopped = command(&bench.a, &["layer-publish", "hw"])
        .env("ARCO_TEST_STOP_PUBLISH", "1")
        .output()
        .unwrap();
    assert!(!stopped.status.success());
    assert!(!bench.deposit.join("conoscenza").exists());
    let deposit = files(&bench.deposit);

    // A copy that was there, a new one and the check read generation 1, and write nothing.
    assert_eq!(bench.whole(), 1);
    assert_eq!(ok(&b, &["layer-sync", "hw"])["outcome"], "up_to_date");
    let c = bench.join("pcc", "read");
    let first = ok(&c, &["layer-sync", "hw"]);
    assert_eq!(first["toGeneration"], 1, "{first}");
    assert_eq!(first["added"][0]["key"], "hw:nota/a", "{first}");
    assert_eq!(files(&bench.deposit), deposit);

    assert_eq!(bench.publish()["generation"], 2);
    assert_eq!(bench.whole(), 2);
    assert!(!bench.deposit.join(".layer-replaced").exists());
    assert!(!bench.deposit.join(".layer-publish").exists());
    assert_eq!(ok(&c, &["layer-sync", "hw"])["toGeneration"], 2);
}

#[test]
fn a_manifest_put_back_by_hand_does_not_stop_the_publisher() {
    let bench = Bench::new();
    bench.document("hw:nota/a", "one");
    bench.publish();
    let manifest = bench.deposit.join("conoscenza/layer.json");
    let first = std::fs::read(&manifest).unwrap();
    bench.document("hw:nota/b", "two");
    bench.publish();
    let chain = bench.deposit.join("conoscenza/layer-chain.json");
    let two = std::fs::read(&chain).unwrap();
    let index = bench.deposit.join("conoscenza/arco/indice.json");
    let whole = std::fs::read(&index).unwrap();

    // A manifest that is not a step of this chain, or a changed index: still refused.
    let mut other: Value = serde_json::from_slice(&first).unwrap();
    other["chain"] = json!("0".repeat(64));
    std::fs::write(&manifest, other.to_string()).unwrap();
    refused(&bench.a, &["layer-publish", "hw"], "manifest_mismatch");
    std::fs::write(&manifest, &first).unwrap();
    std::fs::write(&index, b"{}").unwrap();
    refused(&bench.a, &["layer-publish", "hw"], "manifest_mismatch");
    std::fs::write(&index, &whole).unwrap();
    assert_eq!(std::fs::read(&chain).unwrap(), two);

    assert_eq!(bench.publish()["generation"], 3);
    assert_eq!(bench.whole(), 3);
    let b = bench.join("pcb", "read");
    assert_eq!(ok(&b, &["layer-show", "hw"])["generation"].as_u64(), None);
    assert_eq!(ok(&b, &["layer-sync", "hw"])["toGeneration"], 3);
}

#[test]
fn a_new_copy_keeps_the_retirement_of_a_note_it_never_had() {
    let bench = Bench::new();
    bench.document("hw:nota/a", "one");
    bench.document("hw:nota/b", "two");
    bench.publish();
    ok(&bench.a, &["retire-knowledge", "s", "hw:nota/a"]);
    bench.publish();
    let b = bench.join("pcb", "read");
    assert_eq!(ok(&b, &["layer-sync", "hw"])["outcome"], "applied");
    // Nothing changed: nothing is applied again, and no backup is taken.
    assert_eq!(ok(&b, &["layer-sync", "hw"])["outcome"], "up_to_date");
    // The file of the retired note in an export, `Null` when the export has none.
    let export = |config: &Path, name: &str| {
        let out = bench.folder.path().join(name);
        std::fs::create_dir(&out).unwrap();
        ok(config, &["export-conoscenza", "s", out.to_str().unwrap()]);
        match std::fs::read(out.join("conoscenza/arco/nota/a.json")) {
            Ok(bytes) => serde_json::from_slice::<Value>(&bytes).unwrap(),
            Err(_) => Value::Null,
        }
    };
    let published = export(&bench.a, "from-a");
    assert_eq!(published["stato"], "ritirata", "{published}");
    assert_eq!(export(&b, "from-b"), published);

    // The publisher brings it back: the copy takes it and forgets the retirement.
    ok(&bench.a, &["restore-retired", "s", "hw:nota/a"]);
    bench.publish();
    let step = ok(&b, &["layer-sync", "hw"]);
    assert_eq!(step["restored"][0]["key"], "hw:nota/a", "{step}");
    assert_ne!(export(&b, "back")["stato"], "ritirata");
    assert_eq!(ok(&b, &["layer-sync", "hw"])["outcome"], "up_to_date");
}

/// A layer of findings, before its first generation: the publisher `pca` and its notebook `q`.
fn findings() -> Bench {
    let folder = tempfile::tempdir().unwrap();
    let a = computer(&folder.path().join("a"));
    let deposit = folder.path().join("deposit");
    std::fs::create_dir(&deposit).unwrap();
    let bench = Bench { folder, a, deposit };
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
    for wrong in ["card,card", "card,", "Card", ""] {
        let mut args = init.to_vec();
        args.extend(["--conditions", wrong]);
        refused(&bench.a, &args, "layer_config");
        refused(&bench.a, &["layer-show", "hw"], "not_subscribed");
    }
    let mut args = init.to_vec();
    args.extend(["--conditions", "card,model", "--names", "model,engine"]);
    ok(&bench.a, &args);
    *args.last_mut().unwrap() = "model";
    refused(&bench.a, &args, "already_subscribed");
    call(
        &bench.a,
        "agente",
        "vault_set_project",
        json!({"vault":"s","project":"hw"}),
    );
    bench
}

fn finding(vault: &str, key: &str, text: &str, fields: Value) -> String {
    json!({"vault":vault,"operations":[{"document":{"key":key,"title":"measure",
        "ring":"Public","scope":0,"original":text.as_bytes(),
        "segments":[{"text":text,"location":{"Lines":{"first":1,"last":1}}}],"claims":[],
        "subject":{"kind":"finding","name":key},"fields":fields}}]})
    .to_string()
}

#[test]
fn l9_a_finding_out_of_its_key_rule_is_refused_when_it_is_written() {
    let bench = findings();
    let key = "finding/b60--qwen2.5-by-pca";
    let fields = json!({"card":"B60","model":"Qwen2.5","machine":"pca"});
    let write = |key: &str, fields: Value| finding("s", key, "20 tokens", fields);
    for (key, fields) in [
        ("finding/B60--qwen2.5-by-pca", fields.clone()),
        (key, json!({"card":"B60","machine":"pca"})),
        (
            key,
            json!({"card":"B580","model":"Qwen2.5","machine":"pca"}),
        ),
    ] {
        refused(
            &bench.a,
            &["call", "corpus_transaction", &write(key, fields)],
            "key_rule",
        );
    }
    ok(
        &bench.a,
        &["call", "corpus_transaction", &write(key, fields.clone())],
    );
    // The notebook follows the same rules.
    let wrong = finding("q", key, "x", json!({"card":"B60"}));
    refused(
        &bench.a,
        &["call", "corpus_transaction", &wrong],
        "key_rule",
    );
    bench.document("hw:nota/a", "one");
    let twin = json!({"vault":"s","operations":[{"document":{"key":"hw:Nota/a","title":"t",
        "ring":"Public","scope":0,"original":b"x","segments":[],"claims":[]}}]})
    .to_string();
    refused(&bench.a, &["call", "corpus_transaction", &twin], "key_rule");
}

#[test]
fn l10_proper_names_pass_and_secrets_and_absolute_paths_do_not() {
    let bench = findings();
    let key = "finding/b60--qwen2.5-by-pca";
    // A name that the entropy rule takes for a secret.
    let name = "xQ7vLp9ZkR2mNt4BwE8sYc3HdA6fGj1U";
    let secret = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";
    let write = |extra: (&str, &str)| {
        let mut fields = json!({"card":"B60","model":"Qwen2.5","machine":"pca"});
        fields[extra.0] = json!(extra.1);
        finding("s", key, "20 tokens", fields)
    };
    for extra in [
        ("claim", name),
        ("engine", secret),
        ("engine", "/home/someone/models/a.gguf"),
        ("engine", "/var/log/arco/run.log"),
        ("engine", "/etc/.env"),
    ] {
        refused(
            &bench.a,
            &["call", "corpus_transaction", &write(extra)],
            "forbidden_text",
        );
    }
    ok(
        &bench.a,
        &["call", "corpus_transaction", &write(("engine", name))],
    );
    // The exception holds at publication too, and the manifest says the rules.
    bench.publish();
    let manifest = std::fs::read(bench.deposit.join("conoscenza/layer.json")).unwrap();
    let manifest: Value = serde_json::from_slice(&manifest).unwrap();
    assert_eq!(manifest["finding"]["conditions"], json!(["card", "model"]));
    assert_eq!(manifest["finding"]["names"], json!(["model", "engine"]));
    bench.publish();
    let b = bench.join("pcb", "read");
    assert_eq!(ok(&b, &["layer-sync", "hw"])["outcome"], "applied");
}

#[test]
fn l21_two_computers_propose_and_the_publication_keeps_the_proposals() {
    let bench = findings();
    bench.document("hw:nota/a", "one");
    bench.publish();
    let project = |config: &Path| {
        call(
            config,
            "agente",
            "vault_set_project",
            json!({"vault":"q","project":"hw"}),
        );
    };
    let (b, c) = (bench.join("pcb", "propose"), bench.join("pcc", "propose"));
    let d = bench.join("pcd", "read");
    let mut proposals = Vec::new();
    for (config, computer) in [(&b, "pcb"), (&c, "pcc")] {
        refused(config, &["layer-propose", "hw", "x"], "layer_config");
        ok(config, &["layer-sync", "hw"]);
        project(config);
        let key = format!("finding/b60--qwen2.5-by-{computer}");
        let fields = json!({"card":"B60","model":"Qwen2.5","machine":computer});
        let note = finding("q", &key, "20 tokens", fields);
        ok(config, &["call", "corpus_transaction", &note]);
        // Another note of the notebook stays where it is.
        ok(
            config,
            &[
                "call",
                "corpus_transaction",
                &finding("q", "private", "x", json!({})),
            ],
        );
        let before = files(&bench.deposit);
        let answer = ok(config, &["layer-propose", "hw", &key]);
        assert_eq!(answer["notice"], "layer_proposed", "{answer}");
        assert_eq!(answer["notes"][0]["action"], "add", "{answer}");
        let id = answer["proposalId"].as_str().unwrap().to_owned();
        let own = Path::new("proposals").join(computer).join(&id);
        let after = files(&bench.deposit);
        // Only new files, all under the name of who proposes; the chosen note only.
        for file in &after {
            assert!(
                before.contains(file) || file.0.starts_with(&own),
                "{:?}",
                file.0
            );
        }
        assert!(before.iter().all(|file| after.contains(file)));
        assert_eq!(after.len() - before.len(), 3, "note, index, proposal.json");
        let text = std::fs::read(bench.deposit.join(&own).join("proposal.json")).unwrap();
        let proposal: Value = serde_json::from_slice(&text).unwrap();
        assert_eq!(proposal["proposer"], computer);
        assert_eq!(proposal["basedOn"], 1);
        let again = ok(config, &["layer-propose", "hw", &key]);
        assert_eq!(again["notice"], "layer_already_proposed", "{again}");
        assert_eq!(files(&bench.deposit), after);
        proposals.push(own);
    }
    // A note of the layer rewritten in the notebook is a change, one retired there a retirement.
    let note = |text: &str| {
        json!({"vault":"q","operations":[{"document":{"key":"hw:nota/a","title":"hw:nota/a",
            "ring":"Public","scope":0,"original":text.as_bytes(),"segments":[],"claims":[]}}]})
        .to_string()
    };
    ok(&b, &["call", "corpus_transaction", &note("another")]);
    let answer = ok(&b, &["layer-propose", "hw", "hw:nota/a"]);
    assert_eq!(answer["notes"][0]["action"], "change", "{answer}");
    ok(&b, &["retire-knowledge", "q", "hw:nota/a"]);
    let answer = ok(&b, &["layer-propose", "hw", "hw:nota/a"]);
    assert_eq!(answer["notes"][0]["action"], "retire", "{answer}");
    ok(&d, &["layer-sync", "hw"]);
    refused(&d, &["layer-propose", "hw", "x"], "layer_config");
    refused(
        &b,
        &["layer-propose", "hw", "hw:nota/missing"],
        "layer_config",
    );
    let kept: Vec<_> = files(&bench.deposit)
        .into_iter()
        .filter(|file| file.0.starts_with("proposals"))
        .collect();
    bench.document("hw:nota/b", "two");
    assert_eq!(bench.publish()["generation"], 2);
    let after: Vec<_> = files(&bench.deposit)
        .into_iter()
        .filter(|file| file.0.starts_with("proposals"))
        .collect();
    assert_eq!(after, kept);
    assert_eq!(proposals.len(), 2);
}

#[test]
fn a_layer_without_conditions_writes_findings_as_before() {
    let bench = Bench::new();
    call(
        &bench.a,
        "agente",
        "vault_set_project",
        json!({"vault":"q","project":"hw"}),
    );
    for published in [false, true] {
        if published {
            bench.publish();
        }
        for (vault, key) in [("s", "finding/b60-qwen"), ("q", "finding/A770 llama")] {
            let note = finding(vault, key, "20 tokens", json!({"card":"B60"}));
            ok(&bench.a, &["call", "corpus_transaction", &note]);
        }
    }
}

#[test]
fn two_different_conditions_never_give_the_same_key() {
    let bench = findings();
    let write = |key: &str, card: &str, model: &str| {
        finding(
            "s",
            key,
            "x",
            json!({"card":card,"model":model,"machine":"pca"}),
        )
    };
    let key = "finding/a-b--c-by-pca";
    ok(
        &bench.a,
        &["call", "corpus_transaction", &write(key, "a-b", "c")],
    );
    // The same key cannot say other values, and a value with no form in a key is refused.
    for (key, card, model) in [
        (key, "a", "b-c"),
        ("finding/llama-3--c-by-pca", "llama 3", "c"),
        ("finding/a--b--c-by-pca", "a--b", "c"),
        ("finding/a--by--c-by-pca", "a", "by-c"),
    ] {
        refused(
            &bench.a,
            &["call", "corpus_transaction", &write(key, card, model)],
            "key_rule",
        );
    }
    ok(
        &bench.a,
        &[
            "call",
            "corpus_transaction",
            &write("finding/a--b-c-by-pca", "a", "b-c"),
        ],
    );
}

/// A computer that may propose, aligned, with a notebook of the project.
fn proposer(bench: &Bench, name: &str) -> PathBuf {
    let config = bench.join(name, "propose");
    ok(&config, &["layer-sync", "hw"]);
    call(
        &config,
        "agente",
        "vault_set_project",
        json!({"vault":"q","project":"hw"}),
    );
    config
}

/// Writes a measure of `card` in the notebook of `config` and proposes it.
fn measure(config: &Path, card: &str, machine: &str, proved: bool) -> Value {
    let key = format!("finding/{card}--qwen-by-{machine}");
    let mut fields = json!({"card":card,"model":"qwen","machine":machine,"command":"bench",
        "log_digest":"blake3:00","measured_at":"2026-12-27T10:00:00Z"});
    if !proved {
        fields.as_object_mut().unwrap().remove("log_digest");
    }
    let note = finding("q", &key, "20 tokens", fields);
    ok(config, &["call", "corpus_transaction", &note]);
    ok(config, &["layer-propose", "hw", &key])
}

fn outcome_of(bench: &Bench, computer: &str, proposal: &Value) -> Value {
    let id = proposal["proposalId"].as_str().unwrap();
    let file = bench.deposit.join(format!("outcomes/{computer}/{id}.json"));
    match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes).unwrap()["notes"].clone(),
        Err(_) => Value::Null,
    }
}

#[test]
fn l11_l12_l14_l28_each_proposal_takes_its_road() {
    let bench = findings();
    bench.publish();
    let b = proposer(&bench, "pcb");
    let x = proposer(&bench, "pcx");
    refused(&b, &["layer-review", "hw"], "not_publisher");
    ok(&bench.a, &["layer-allow", "hw", "pcb"]);

    let good = measure(&b, "b60", "pcb", true);
    let unproved = measure(&b, "a770", "pcb", false);
    let others = measure(&b, "a750", "pcz", true);
    let stranger = measure(&x, "b580", "pcx", true);
    // The publisher reads them when it aligns.
    let review = ok(&bench.a, &["layer-sync", "hw"])["review"].clone();
    assert_eq!(review["accepted"].as_array().unwrap().len(), 1, "{review}");
    assert_eq!(review["accepted"][0]["proposalId"], good["proposalId"]);
    assert_eq!(
        review["ignored"][0]["code"], "proposer_not_allowed",
        "{review}"
    );
    assert_eq!(review["broken"], json!([]), "{review}");
    assert_eq!(
        outcome_of(&bench, "pcb", &unproved)[0]["code"],
        "evidence_missing"
    );
    assert_eq!(outcome_of(&bench, "pcb", &others)[0]["code"], "review");
    assert_eq!(outcome_of(&bench, "pcx", &stranger), Value::Null);
    let shown = ok(&bench.a, &["layer-show", "hw"]);
    assert_eq!(shown["ignored"], json!(["pcx"]), "{shown}");
    assert_eq!(shown["allowed"], json!(["pcb"]), "{shown}");
    // Accepted is said with the generation, so only once it is out.
    assert_eq!(outcome_of(&bench, "pcb", &good), Value::Null);
    assert_eq!(bench.publish()["generation"], 2);
    assert_eq!(outcome_of(&bench, "pcb", &good)[0]["outcome"], "accepted");
    assert_eq!(outcome_of(&bench, "pcb", &good)[0]["generation"], 2);
    let step = ok(&b, &["layer-sync", "hw"]);
    assert_eq!(
        step["added"][0]["key"], "hw:documento/finding/b60--qwen-by-pcb",
        "{step}"
    );
    // The copy says it was not approved, and whose word it is.
    let key = "finding/b60--qwen-by-pcb";
    let read = ok(
        &b,
        &[
            "call",
            "corpus_document",
            &json!({"vault":"s","key":key}).to_string(),
        ],
    );
    assert_eq!(read["approval"], "automatic", "{read}");
    assert_eq!(read["fields"]["approval"], "automatic", "{read}");
    assert_eq!(read["approval_declared_by"], "pca", "{read}");
    let found = ok(
        &b,
        &[
            "call",
            "corpus_search",
            &json!({"vault":"s","query":"tokens"}).to_string(),
        ],
    );
    assert_eq!(found["approvals"][key]["approval"], "automatic", "{found}");
    // Proposed again unchanged, the mark is not a change; the author cannot write it.
    refused(&b, &["layer-propose", "hw", key], "layer_config");
    let own = finding(
        "q",
        key,
        "20 tokens",
        json!({"card":"b60","model":"qwen",
        "machine":"pcb","approval":"approved"}),
    );
    refused(
        &b,
        &["call", "corpus_transaction", &own],
        "approval_reserved",
    );

    // Again, a correction and a retirement: one outcome each, the layer does not change.
    let again = ok(&bench.a, &["layer-review", "hw"]);
    assert_eq!(again["accepted"], json!([]), "{again}");
    assert_eq!(again["waiting"], json!([]), "{again}");
    let key = "finding/b60--qwen-by-pcb";
    let fields = json!({"card":"b60","model":"qwen","machine":"pcb","command":"bench",
        "log_digest":"blake3:01","measured_at":"2026-12-27T11:00:00Z"});
    let note = finding("q", key, "30 tokens", fields);
    ok(&b, &["call", "corpus_transaction", &note]);
    let change = ok(&b, &["layer-propose", "hw", key]);
    assert_eq!(change["notes"][0]["action"], "change", "{change}");
    let review = ok(&bench.a, &["layer-review", "hw"]);
    assert_eq!(review["waiting"][0]["code"], "review", "{review}");
    ok(
        &b,
        &[
            "retire-knowledge",
            "q",
            "hw:documento/finding/b60--qwen-by-pcb",
        ],
    );
    let retire = ok(&b, &["layer-propose", "hw", key]);
    let review = ok(&bench.a, &["layer-review", "hw"]);
    assert_eq!(review["waiting"][0]["code"], "review", "{review}");
    assert_eq!(review["waiting"][0]["proposalId"], retire["proposalId"]);
    assert_eq!(
        ok(&bench.a, &["layer-sync", "hw"])["review"]["accepted"],
        json!([])
    );
    // The person sees what the correction replaces, then takes it, and then the retirement.
    let pending = ok(&bench.a, &["layer-review", "hw"])["pending"].clone();
    let waits = |action: &str| {
        let list = pending.as_array().unwrap();
        list.iter()
            .find(|note| note["action"] == action)
            .unwrap_or_else(|| panic!("{action}: {pending}"))
            .clone()
    };
    assert_eq!(waits("change")["before"]["text"], "20 tokens", "{pending}");
    assert_eq!(waits("change")["note"]["text"], "30 tokens", "{pending}");
    let step = |action: &str| {
        let note = waits(action);
        let id = note["proposalId"].as_str().unwrap();
        let key = note["key"].as_str().unwrap();
        let accept = ["layer-review", "hw", "--accept", id, key, "--by", "Ada"];
        ok(&bench.a, &accept);
        bench.publish();
        ok(&b, &["layer-sync", "hw"])
    };
    let changed = step("change");
    assert_eq!(
        changed["changed"][0]["key"], "hw:documento/finding/b60--qwen-by-pcb",
        "{changed}"
    );
    let retired = step("retire");
    assert_eq!(
        retired["retired"][0]["key"], "hw:documento/finding/b60--qwen-by-pcb",
        "{retired}"
    );
}

#[test]
fn l13_each_note_of_a_proposal_is_decided_on_its_content() {
    let bench = findings();
    bench.publish();
    let b = proposer(&bench, "pcb");
    ok(&bench.a, &["layer-allow", "hw", "pcb"]);
    let (first, second) = ("finding/a770--qwen-by-pcb", "finding/b580--qwen-by-pcb");
    for (key, card) in [(first, "a770"), (second, "b580")] {
        let fields = json!({"card":card,"model":"qwen","machine":"pcb"});
        let note = finding("q", key, "9 tokens", fields);
        ok(&b, &["call", "corpus_transaction", &note]);
    }
    let proposal = ok(&b, &["layer-propose", "hw", first, second]);
    let id = proposal["proposalId"].as_str().unwrap().to_owned();
    let status = ok(&b, &["layer-status", "hw"]);
    assert_eq!(
        status["proposals"][0]["notes"][0]["outcome"], "sent",
        "{status}"
    );

    let review = ok(&bench.a, &["layer-review", "hw"]);
    let pending = review["pending"].as_array().unwrap();
    assert_eq!(pending.len(), 2, "{review}");
    assert_eq!(pending[0]["note"]["text"], "9 tokens", "{review}");
    assert_eq!(pending[0]["note"]["fields"]["card"], "a770", "{review}");
    let key = |at: usize| pending[at]["key"].as_str().unwrap().to_owned();
    let (first_key, second_key) = (key(0), key(1));

    let accept = [
        "layer-review",
        "hw",
        "--accept",
        &id,
        &first_key,
        "--by",
        "Ada",
    ];
    ok(&bench.a, &accept);
    refused(&bench.a, &accept, "layer_config");
    refused(
        &b,
        &[
            "layer-review",
            "hw",
            "--accept",
            &id,
            &second_key,
            "--by",
            "Bo",
        ],
        "not_publisher",
    );
    let reject = [
        "layer-review",
        "hw",
        "--reject",
        &id,
        &second_key,
        "--reason",
        "no log in GET /v1/models > /dev/null, @/lib/utils, **/bin/Release, $(pwd)/tmp/out",
        "--by",
        "Ada",
    ];
    let before = files(&bench.deposit);
    for (at, option) in [(6, "--reason"), (8, "--by")] {
        let mut said = reject;
        said[at] = "vedi /var/.cache/x";
        let output = run(&bench.a, &said);
        assert!(!output.status.success(), "{option}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains(&format!("{option} holds forbidden content")),
            "{error}"
        );
    }
    assert!(before == files(&bench.deposit), "something was written");
    ok(&bench.a, &reject);
    assert_eq!(ok(&bench.a, &["layer-review", "hw"])["pending"], json!([]));
    assert_eq!(bench.publish()["generation"], 2);

    ok(&b, &["layer-sync", "hw"]);
    let status = ok(&b, &["layer-status", "hw"]);
    let notes = status["proposals"][0]["notes"].as_array().unwrap();
    assert_eq!(notes[0]["outcome"], "accepted", "{status}");
    assert_eq!(notes[0]["generation"], 2, "{status}");
    assert_eq!(notes[1]["outcome"], "rejected", "{status}");
    assert_eq!(
        notes[1]["reason"],
        "no log in GET /v1/models > /dev/null, @/lib/utils, **/bin/Release, $(pwd)/tmp/out",
        "{status}"
    );
    assert_eq!(notes[1]["by"], "Ada", "{status}");
    let read = |key: &str| {
        let call = json!({"vault":"s","key":key}).to_string();
        ok(&b, &["call", "corpus_document", &call])
    };
    let copy = read(first);
    assert_eq!(copy["approval"], "approved", "{copy}");
    assert_eq!(copy["approved_by"], "Ada", "{copy}");

    // A note that entered by itself becomes approved with the gesture of a person.
    let good = measure(&b, "b60", "pcb", true);
    ok(&bench.a, &["layer-review", "hw"]);
    let entered = "finding/b60--qwen-by-pcb";
    ok(
        &bench.a,
        &["layer-review", "hw", "--approve", entered, "--by", "Ada"],
    );
    assert_eq!(bench.publish()["generation"], 3);
    assert_eq!(outcome_of(&bench, "pcb", &good)[0]["outcome"], "accepted");
    ok(&b, &["layer-sync", "hw"]);
    let after = read(entered);
    assert_eq!(after["approval"], "approved", "{after}");
}

#[test]
fn nobody_who_writes_in_a_layer_says_that_something_was_approved() {
    let bench = findings();
    let fields = json!({"card":"B60","model":"Qwen2.5","machine":"pca"});
    let approved = json!({"card":"B60","model":"Qwen2.5","machine":"pca",
        "approval":"approved","approved_by":"x","approved_at":"2026-12-27T10:00:00Z"});
    let name = "b60--qwen2.5-by-pca";
    let drawn = [
        format!("documento/hw:finding/{name}"),
        format!("fin\u{fe0f}ding/{name}"),
        format!("fin\u{202e}ding/{name}"),
        format!("fin\u{2066}ding/{name}"),
        format!("fin\u{e0041}ding/{name}"),
        format!("fin\u{3164}ding/{name}"),
        format!("fin\u{180e}ding/{name}"),
        format!("hw:finding/{name}"),
        format!("ken:finding/{name}"),
        format!("hw:documento/finding/{name}"),
        format!("Finding/{name}"),
        format!("finding /{name}"),
        format!("finding//{name}"),
        format!("finding%2F{name}"),
        format!("f\u{456}nding/{name}"),
        format!("finding\u{2215}{name}"),
    ];
    // Under any key, on the vault and on the notebook.
    for key in drawn
        .iter()
        .map(String::as_str)
        .chain(["finding/b60--qwen2.5-by-pca", "nota/a"])
    {
        for vault in ["s", "q"] {
            let write = finding(vault, key, "x", approved.clone());
            refused(
                &bench.a,
                &["call", "corpus_transaction", &write],
                "approval_reserved",
            );
        }
    }
    // And a key drawn like a finding is refused even without the field.
    for key in &drawn {
        let write = finding("s", key, "x", fields.clone());
        refused(
            &bench.a,
            &["call", "corpus_transaction", &write],
            "key_rule",
        );
    }
}

#[test]
fn what_was_written_before_the_layer_does_not_reach_a_subscriber_as_approved() {
    for (key, field, code) in [
        ("finding/x", Some("approval"), "approval_reserved"),
        ("nota/a", Some("approved_by"), "approval_reserved"),
        ("hw:finding/x", None, "key_rule"),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let a = computer(&folder.path().join("a"));
        let deposit = folder.path().join("deposit");
        std::fs::create_dir(&deposit).unwrap();
        call(
            &a,
            "agente",
            "vault_set_project",
            json!({"vault":"s","project":"hw"}),
        );
        let fields = field.map_or(json!({"card":"B60"}), |field| json!({field:"approved"}));
        let write = finding("s", key, "x", fields);
        ok(&a, &["call", "corpus_transaction", &write]);
        ok(
            &a,
            &[
                "layer-init",
                "hw",
                deposit.to_str().unwrap(),
                "--vault",
                "s",
                "--notebook",
                "q",
                "--computer",
                "pca",
            ],
        );
        refused(&a, &["layer-publish", "hw"], code);
        assert!(!deposit.join("conoscenza/layer.json").exists());
    }
}

#[test]
fn a_proposal_that_carries_an_approval_of_its_own_cannot_be_accepted() {
    let bench = findings();
    bench.publish();
    let b = computer(&bench.folder.path().join("pcb"));
    call(
        &b,
        "agente",
        "vault_set_project",
        json!({"vault":"q","project":"hw"}),
    );
    let key = "finding/b60--qwen2.5-by-pcb";
    let fields = json!({"card":"B60","model":"Qwen2.5","machine":"pcb","command":"c",
        "log_digest":"d","measured_at":"2026-12-27T10:00:00Z","approval":"approved"});
    ok(
        &b,
        &[
            "call",
            "corpus_transaction",
            &finding("q", key, "x", fields),
        ],
    );
    let b = bench.join("pcb", "propose");
    ok(&b, &["layer-sync", "hw"]);
    let sent = ok(&b, &["layer-propose", "hw", key]);
    let id = sent["proposalId"].as_str().unwrap();
    ok(&bench.a, &["layer-allow", "hw", "pcb"]);
    let review = ok(&bench.a, &["layer-review", "hw"]);
    assert_eq!(
        review["waiting"][0]["code"], "approval_reserved",
        "{review}"
    );
    let waiting = review["waiting"][0]["key"].as_str().unwrap();
    refused(
        &bench.a,
        &["layer-review", "hw", "--accept", id, waiting, "--by", "Ada"],
        "approval_reserved",
    );
    bench.publish();
}

#[test]
fn the_rules_of_a_published_layer_change_only_when_the_publisher_confirms() {
    let bench = findings();
    let key = "finding/b60--qwen2.5-by-pca";
    let fields = json!({"card":"B60","model":"Qwen2.5","machine":"pca"});
    let write = finding("s", key, "20 tokens", fields.clone());
    let rules = |config: &Path, extra: &[&str]| {
        let mut args = vec!["layer-rules", "hw"];
        args.extend(extra);
        ok(config, &args)
    };
    let manifest = || -> Value {
        let file = bench.deposit.join("conoscenza/layer.json");
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
    };
    for by in [
        "/home/ada/notes",
        "password = segretissima1",
        "Zk9qX2vR7mNpQ4tY8wLs3HdJ6bVc1AeG5uIo0KyTr9",
    ] {
        let output = run(
            &bench.a,
            &["layer-rules", "hw", "--conditions", "card", "--by", by],
        );
        assert!(!output.status.success(), "{by}");
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(
            said.contains("--by holds forbidden content") && !said.contains(by),
            "{said}"
        );
    }
    let card = ["--conditions", "card", "--by", "Ada"];
    refused(
        &bench.a,
        &["layer-rules", "hw", "--conditions", "card", "--by", "Ada"],
        "layer_config",
    );
    ok(&bench.a, &["call", "corpus_transaction", &write]);
    bench.publish();
    let b = bench.join("pcb", "propose");
    ok(&b, &["layer-sync", "hw"]);

    // Who does not publish, and rules that are not valid: nothing changes.
    let before = files(&bench.deposit);
    refused(
        &b,
        &["layer-rules", "hw", "--conditions", "card", "--by", "Bo"],
        "not_publisher",
    );
    for wrong in [
        vec!["--conditions", "Card", "--by", "Ada"],
        vec!["--conditions", "card", "--names", "a,a", "--by", "Ada"],
        vec!["--conditions", "card"],
        vec!["--by", "Ada"],
        vec!["--conditions", "card", "--by", "Ada", "--confirm"],
    ] {
        let mut args = vec!["layer-rules", "hw"];
        args.extend(wrong);
        refused(&bench.a, &args, "layer_config");
    }

    // Shown first: the difference and the notes it puts out of rule, and nothing changes.
    let shown = rules(&bench.a, &card);
    assert_eq!(shown["outcome"], "not_applied", "{shown}");
    assert_eq!(shown["before"]["conditions"], json!(["card", "model"]));
    assert_eq!(shown["after"]["conditions"], json!(["card"]));
    assert_eq!(shown["after"]["names"], json!(["model", "engine"]));
    assert_eq!(shown["outOfRule"][0]["key"], key, "{shown}");
    let other = rules(&bench.a, &["--names", "-", "--by", "Bo"]);
    assert!(
        ok(&bench.a, &["layer-show", "hw"])["rules"].is_null(),
        "{other}"
    );
    assert_eq!(files(&bench.deposit), before);

    // Of the two changes prepared together one enters and the other is told.
    let mark = shown["confirm"].as_str().unwrap();
    let done = rules(&bench.a, &[&card[..], &["--confirm", mark]].concat());
    assert_eq!(done["outcome"], "applied_at_next_publication", "{done}");
    refused(
        &bench.a,
        &[
            "layer-rules",
            "hw",
            "--names",
            "-",
            "--by",
            "Bo",
            "--confirm",
            other["confirm"].as_str().unwrap(),
        ],
        "rules_changed",
    );
    assert_eq!(files(&bench.deposit), before);
    let short = json!({"card":"B60","machine":"pca"});
    let next = finding("s", "finding/b60-by-pca", "21 tokens", short);
    refused(&bench.a, &["call", "corpus_transaction", &next], "key_rule");

    bench.publish();
    let written = manifest();
    assert_eq!(written["finding"]["conditions"], json!(["card"]));
    assert_eq!(written["finding"]["names"], json!(["model", "engine"]));
    assert_eq!(written["findingChanged"]["by"], "Ada", "{written}");
    assert!(written["findingChanged"]["at"].is_string(), "{written}");
    // From this generation on, and the note written before stays as it was.
    ok(&bench.a, &["call", "corpus_transaction", &next]);
    bench.publish();
    assert_eq!(manifest()["findingChanged"], written["findingChanged"]);
    ok(&b, &["layer-sync", "hw"]);
    call(
        &b,
        "agente",
        "vault_set_project",
        json!({"vault":"q","project":"hw"}),
    );
    let mine = finding(
        "q",
        "finding/b60-by-pcb",
        "x",
        json!({"card":"B60","machine":"pcb"}),
    );
    ok(&b, &["call", "corpus_transaction", &mine]);
    let kept = ok(
        &b,
        &[
            "call",
            "corpus_document",
            &json!({"vault":"s","key":key}).to_string(),
        ],
    );
    assert_eq!(kept["fields"]["model"], "Qwen2.5", "{kept}");
}

fn found(config: &Path, word: &str) -> usize {
    let output = run(
        config,
        &[
            "call",
            "corpus_search",
            &json!({"vault":"s","query":word}).to_string(),
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["hits"]
        .as_array()
        .unwrap()
        .len()
}

#[test]
fn unsubscribe_shows_first_then_removes_the_copy_and_nothing_else() {
    let bench = Bench::new();
    call(
        &bench.a,
        "agente",
        "corpus_transaction",
        json!({"vault":"s","operations":[{"document":{"key":"hw:nota/a","title":"A","ring":"Public",
            "scope":0,"original":b"zebra","claims":[],
            "segments":[{"text":"zebra","location":{"Lines":{"first":1,"last":1}}}]}}]}),
    );
    bench.publish();
    let b = bench.join("pcb", "read");
    ok(&b, &["layer-sync", "hw"]);
    ok(
        &b,
        &[
            "call",
            "corpus_transaction",
            &json!({"vault":"q","operations":[{"document":{"key":"mia",
            "title":"mia","ring":"Public","scope":0,"original":b"mia","segments":[],"claims":[]}}]})
            .to_string(),
        ],
    );
    assert_eq!(found(&b, "zebra"), 1);
    let deposit = files(&bench.deposit);
    let notebook = files(&b.parent().unwrap().join("q"));

    // Who publishes is refused; without the mark nothing changes.
    refused(&bench.a, &["layer-unsubscribe", "hw"], "layer_publisher");
    let preview = ok(&b, &["layer-unsubscribe", "hw"]);
    assert_eq!(preview["outcome"], "preview", "{preview}");
    assert_eq!(preview["removes"]["notes"].as_array().unwrap().len(), 1);
    assert_eq!(preview["keeps"]["notebook"], "q");
    refused(
        &b,
        &["layer-unsubscribe", "hw", "--confirm", "0000000000000000"],
        "layer_changed",
    );
    assert_eq!(found(&b, "zebra"), 1);

    let mark = preview["confirm"].as_str().unwrap();
    let done = ok(&b, &["layer-unsubscribe", "hw", "--confirm", mark]);
    assert_eq!(done["outcome"], "unsubscribed", "{done}");
    assert_eq!(found(&b, "zebra"), 0);
    refused(&b, &["layer-show", "hw"], "not_subscribed");
    assert_eq!(files(&bench.deposit), deposit);
    assert_eq!(files(&b.parent().unwrap().join("q")), notebook);
    let backups = b.parent().unwrap().join("backups/s");
    assert_eq!(
        std::fs::read_dir(backups).map(|d| d.count()).unwrap_or(0),
        0
    );
    // Again is harmless, and the same vault takes the layer again.
    assert_eq!(
        ok(&b, &["layer-unsubscribe", "hw"])["outcome"],
        "not_subscribed"
    );
    ok(
        &b,
        &[
            "layer-subscribe",
            "hw",
            bench.root(),
            "--right",
            "read",
            "--vault",
            "s",
            "--notebook",
            "q",
            "--computer",
            "pcb",
        ],
    );
    ok(&b, &["layer-sync", "hw"]);
    assert_eq!(found(&b, "zebra"), 1);
}

#[test]
fn an_interrupted_unsubscribe_finishes_when_run_again() {
    let bench = Bench::new();
    bench.document("hw:nota/a", "one");
    bench.publish();
    let b = bench.join("pcb", "read");
    ok(&b, &["layer-sync", "hw"]);
    let mark = ok(&b, &["layer-unsubscribe", "hw"])["confirm"]
        .as_str()
        .unwrap()
        .to_owned();
    // As a run stopped after the copy was set aside leaves it.
    let folder = b.parent().unwrap();
    let state = folder.join("layers/hw.json");
    let mut written: Value = serde_json::from_slice(&std::fs::read(&state).unwrap()).unwrap();
    written["leaving"] = json!(true);
    std::fs::write(&state, written.to_string()).unwrap();
    std::fs::rename(folder.join("s"), folder.join("s.layer-leaving")).unwrap();

    let refusal = run(&b, &["layer-sync", "hw"]);
    assert!(!refusal.status.success());
    let preview = ok(&b, &["layer-unsubscribe", "hw"]);
    assert_eq!(preview["interrupted"], true, "{preview}");
    assert_eq!(preview["confirm"], json!(mark));
    let done = ok(&b, &["layer-unsubscribe", "hw", "--confirm", &mark]);
    assert_eq!(done["outcome"], "unsubscribed", "{done}");
    assert!(!folder.join("s.layer-leaving").exists() && !state.exists());
    assert!(folder.join("s/version").is_file());
}

#[test]
fn unsubscribing_one_layer_leaves_the_other_and_needs_management() {
    let bench = Bench::new();
    bench.document("hw:nota/a", "one");
    bench.publish();
    let other = bench.folder.path().join("other");
    std::fs::create_dir(&other).unwrap();
    let c = bench.folder.path().join("pcc");
    std::fs::create_dir_all(&c).unwrap();
    let config = c.join("config.json");
    let vault = |path: &str, shared: bool| json!({"path":path,"durability":"buffer","create":true,"shared_zone":shared});
    let grant = json!({"write":true,"manage":true});
    let vaults = json!({"s":vault("s", true),"q":vault("q", false),"s2":vault("s2", true),"q2":vault("q2", false)});
    std::fs::write(
        &config,
        json!({"vaults":vaults,"sessions":{
            "agente":{"vaults":{"s":grant,"q":grant,"s2":grant,"q2":grant}},
            "lettore":{"vaults":{"s":{},"q":{}}}}})
        .to_string(),
    )
    .unwrap();
    let publisher = computer(&bench.folder.path().join("two"));
    ok(
        &publisher,
        &[
            "layer-init",
            "due",
            other.to_str().unwrap(),
            "--vault",
            "s",
            "--notebook",
            "q",
            "--computer",
            "two",
        ],
    );
    call(
        &publisher,
        "agente",
        "vault_set_project",
        json!({"vault":"s","project":"due"}),
    );
    call(
        &publisher,
        "agente",
        "corpus_transaction",
        json!({"vault":"s","operations":[{"document":{"key":"due:nota/b",
        "title":"B","ring":"Public","scope":0,"original":b"b","segments":[],"claims":[]}}]}),
    );
    ok(&publisher, &["layer-publish", "due"]);
    for (layer, root, n) in [
        ("hw", bench.root(), ""),
        ("due", other.to_str().unwrap(), "2"),
    ] {
        let (s, q) = (format!("s{n}"), format!("q{n}"));
        ok(
            &config,
            &[
                "layer-subscribe",
                layer,
                root,
                "--right",
                "read",
                "--vault",
                &s,
                "--notebook",
                &q,
                "--computer",
                "pcc",
            ],
        );
        ok(&config, &["layer-sync", layer]);
    }
    // A session without management is refused and nothing changes.
    let kept = files(&c.join("s2"));
    let state = std::fs::read(c.join("layers/due.json")).unwrap();
    let copy = files(&c.join("s"));
    let refusal = command(&config, &["layer-unsubscribe", "hw"]);
    let mut args: Vec<_> = refusal.get_args().map(ToOwned::to_owned).collect();
    let session = args.iter().position(|a| a == "agente").unwrap();
    args[session] = "lettore".into();
    let denied = std::process::Command::new(refusal.get_program())
        .args(args)
        .output()
        .unwrap();
    assert!(
        !denied.status.success() && String::from_utf8_lossy(&denied.stderr).contains("management"),
        "{}",
        String::from_utf8_lossy(&denied.stderr)
    );
    assert_eq!(files(&c.join("s")), copy);

    let mark = ok(&config, &["layer-unsubscribe", "hw"])["confirm"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(&config, &["layer-unsubscribe", "hw", "--confirm", &mark]);
    assert_eq!(files(&c.join("s2")), kept);
    assert_eq!(std::fs::read(c.join("layers/due.json")).unwrap(), state);
    assert_eq!(ok(&config, &["layer-sync", "due"])["outcome"], "up_to_date");
}
