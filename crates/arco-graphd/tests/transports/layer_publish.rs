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
