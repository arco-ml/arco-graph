//! Block G3 of the distributed layers: manifest, chain and index format, from the command
//! line. Cases L6 (without `layer_fork`), L7 and L25 of chapter 14 of the contract.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

use super::call;

struct Bench {
    _folder: tempfile::TempDir,
    config: PathBuf,
    repo: PathBuf,
}

impl Bench {
    /// A vault with one note, exported into `repo`.
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("config.json");
        let vault = |path: &str| json!({"path":path,"durability":"buffer","create":true});
        let grant = json!({"write":true,"manage":true});
        std::fs::write(
            &config,
            json!({"vaults":{"m":vault("m"),"n":vault("n")},
                "sessions":{"agente":{"vaults":{"m":grant,"n":grant}}}})
            .to_string(),
        )
        .unwrap();
        let repo = folder.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        call(
            &config,
            "agente",
            "vault_set_project",
            json!({"vault":"m","project":"hw"}),
        );
        call(
            &config,
            "agente",
            "corpus_transaction",
            json!({"vault":"m","operations":[{"document":{"key":"nota/a","title":"a",
                "ring":"Public","scope":0,"original":b"a","segments":[],"claims":[]}}]}),
        );
        let bench = Self {
            _folder: folder,
            config,
            repo,
        };
        bench.ok(&["export-conoscenza", "m", bench.repo()]);
        bench
    }

    fn repo(&self) -> &str {
        self.repo.to_str().unwrap()
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .args(["cli", self.config.to_str().unwrap(), "agente"])
            .args(args)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> Value {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn refused(&self, args: &[&str], code: &str) {
        let output = self.run(args);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && error.contains(code),
            "{args:?} expected {code}: {error}"
        );
    }

    fn stamp(&self, publisher: &str) -> Value {
        self.ok(&["layer-stamp", self.repo(), "hw", publisher])
    }

    fn file(&self, name: &str) -> PathBuf {
        self.repo.join("conoscenza").join(name)
    }

    fn check(&self, code: &str) {
        self.refused(&["layer-check", self.repo()], code);
    }

    /// Rewrites the chain and keeps the manifest's digest of it right, so that only the
    /// content of the chain is judged.
    fn rewrite_chain(&self, change: impl FnOnce(&mut Value)) {
        let mut chain = read(&self.file("layer-chain.json"));
        change(&mut chain);
        let bytes = chain.to_string().into_bytes();
        std::fs::write(self.file("layer-chain.json"), &bytes).unwrap();
        let mut manifest = read(&self.file("layer.json"));
        manifest["chain"] = json!(format!("blake3:{}", blake3::hash(&bytes).to_hex()));
        std::fs::write(self.file("layer.json"), manifest.to_string()).unwrap();
    }
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn saved(paths: &[&PathBuf]) -> Vec<Vec<u8>> {
    paths
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect()
}

fn restore(paths: &[&PathBuf], bytes: &[Vec<u8>]) {
    for (path, bytes) in paths.iter().zip(bytes) {
        std::fs::write(path, bytes).unwrap();
    }
}

#[test]
fn a_stamped_folder_checks_and_grows_by_one_generation() {
    let bench = Bench::new();
    bench.check("manifest_missing");
    let first = bench.stamp("pca");
    assert_eq!(first["generation"], 1);
    assert_eq!(first["project"], "hw");
    assert_eq!(first["identity"], "unverified");
    assert_eq!(bench.ok(&["layer-check", bench.repo(), "hw"]), first);
    assert_eq!(
        read(&bench.file("arco/indice.json"))["formato"],
        "arco-conoscenza/3"
    );
    // An export rewrites the index: the folder is refused until it is published again.
    bench.ok(&["export-conoscenza", "m", bench.repo()]);
    bench.check("manifest_mismatch");
    assert_eq!(bench.stamp("pca")["generation"], 2);
    assert_eq!(bench.ok(&["layer-check", bench.repo()])["generation"], 2);
}

#[test]
fn l6_a_folder_that_is_not_what_its_manifest_says_is_refused() {
    let bench = Bench::new();
    bench.stamp("pca");
    bench.refused(&["layer-check", bench.repo(), "llm"], "layer_mismatch");
    let index = bench.file("arco/indice.json");
    let note = read(&index)["nodi"][0]["file"].as_str().unwrap().to_owned();
    let note = bench.file("arco").join(note);
    let manifest = bench.file("layer.json");
    let paths = [&index, &note, &manifest];
    let before = saved(&paths);

    std::fs::write(&index, [&before[0][..], b" "].concat()).unwrap();
    bench.check("manifest_mismatch");
    restore(&paths, &before);
    std::fs::write(&note, b"{}").unwrap();
    bench.check("manifest_mismatch");
    std::fs::remove_file(&note).unwrap();
    bench.check("manifest_mismatch");
    restore(&paths, &before);
    std::fs::remove_file(&manifest).unwrap();
    bench.check("manifest_missing");
    restore(&paths, &before);
    let mut later = read(&manifest);
    later["layerFormat"] = json!(2);
    std::fs::write(&manifest, later.to_string()).unwrap();
    bench.check("format_unsupported");
    restore(&paths, &before);
    bench.ok(&["layer-check", bench.repo()]);
}

#[test]
fn l7_a_plain_import_refuses_the_folder_and_names_the_format() {
    let bench = Bench::new();
    bench.stamp("pca");
    bench.refused(
        &["import-conoscenza", "n", bench.repo(), "--mode", "ours"],
        "arco-conoscenza/3",
    );
    // Nothing was written: the vault is still empty, so a plain export enters it.
    bench.ok(&["export-conoscenza", "m", bench.repo()]);
    bench.ok(&["import-conoscenza", "n", bench.repo(), "--mode", "ours"]);
}

#[test]
fn l25_a_publisher_that_changes_without_reason_is_refused() {
    let bench = Bench::new();
    bench.stamp("pca");
    bench.stamp("pca");
    let chain = bench.file("layer-chain.json");
    let manifest = bench.file("layer.json");
    let index = bench.file("arco/indice.json");
    let paths = [&chain, &manifest, &index];
    let before = saved(&paths);

    // Another publisher, without `takeover` and with one that nothing justifies.
    bench.refused(
        &["layer-stamp", bench.repo(), "hw", "pcc"],
        "publisher_changed",
    );
    assert_eq!(saved(&paths), before);
    for takeover in [None, Some("transfer"), Some("adopt")] {
        bench.rewrite_chain(|chain| {
            chain["generations"][1]["publisher"] = json!("pcc");
            if let Some(takeover) = takeover {
                chain["generations"][1]["takeover"] = json!(takeover);
            }
        });
        let mut changed = read(&manifest);
        changed["publisher"] = json!("pcc");
        std::fs::write(&manifest, changed.to_string()).unwrap();
        bench.check("publisher_changed");
        restore(&paths, &before);
    }
    // The chain is not the one of the manifest; its last entry is not the manifest.
    std::fs::write(&chain, [&before[0][..], b" "].concat()).unwrap();
    bench.check("manifest_mismatch");
    restore(&paths, &before);
    bench.rewrite_chain(|chain| chain["generations"][1]["generation"] = json!(3));
    bench.check("manifest_mismatch");
    restore(&paths, &before);

    // After a declared successor the old publisher publishes no more; the successor does.
    bench.ok(&["layer-stamp", bench.repo(), "hw", "pca", "pcc"]);
    let declared = saved(&paths);
    bench.refused(
        &["layer-stamp", bench.repo(), "hw", "pca"],
        "publisher_changed",
    );
    assert_eq!(saved(&paths), declared);
    assert_eq!(bench.stamp("pcc")["generation"], 4);
    assert_eq!(read(&chain)["generations"][3]["takeover"], "transfer");
    bench.ok(&["layer-check", bench.repo()]);
}
