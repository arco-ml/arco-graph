//! Block G4 of the distributed layers: the local state of a subscription, from the command
//! line. Of case L1 of the contract: `layer-init`, `layer-subscribe`, `layer-show` and
//! `not_subscribed`; publishing and alignment come with G5 and G6.

use std::path::Path;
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
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn refused(config: &Path, args: &[&str], expected: &str) {
    let output = run(config, args);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && error.contains(expected),
        "{args:?}: {error}"
    );
}

/// One computer: a configuration, a copy `s`, a second shared vault `t`, a notebook `q`.
fn computer(folder: &Path) -> std::path::PathBuf {
    std::fs::create_dir_all(folder).unwrap();
    let config = folder.join("config.json");
    let vault = |path: &str, shared: bool| json!({"path":path,"durability":"buffer","create":true,"shared_zone":shared});
    let grant = json!({"write":true,"manage":true});
    std::fs::write(
        &config,
        json!({"vaults":{"s":vault("s", true),"t":vault("t", true),"q":vault("q", false)},
            "sessions":{"agente":{"vaults":{"s":grant,"t":grant,"q":grant}}}})
        .to_string(),
    )
    .unwrap();
    config
}

fn subscribe<'a>(layer: &'a str, root: &'a str, vault: &'a str, name: &'a str) -> [&'a str; 11] {
    [
        "layer-subscribe",
        layer,
        root,
        "--right",
        "read",
        "--vault",
        vault,
        "--notebook",
        "q",
        "--computer",
        name,
    ]
}

#[test]
fn init_subscribe_and_show_keep_the_state_on_each_computer() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b, d) = (
        computer(&folder.path().join("a")),
        computer(&folder.path().join("b")),
        computer(&folder.path().join("d")),
    );
    let deposit = folder.path().join("deposit");
    std::fs::create_dir(&deposit).unwrap();
    let root = deposit.to_str().unwrap();

    let created = ok(
        &a,
        &[
            "layer-init",
            "hw",
            root,
            "--vault",
            "s",
            "--notebook",
            "q",
            "--computer",
            "pca",
        ],
    );
    assert_eq!(created["publisher"], "pca");
    assert_eq!(created["right"], "publish");
    assert_eq!(created["base"], Value::Null);
    assert_eq!(created["root"], "../deposit");
    assert_eq!(ok(&a, &["layer-show", "hw"]), created);

    let joined = ok(&b, &subscribe("hw", root, "s", "pcb"));
    assert_eq!(joined["publisher"], Value::Null);
    assert_eq!(ok(&b, &["layer-show", "hw"]), joined);
    refused(&d, &["layer-show", "hw"], "not_subscribed");

    // The publisher exports and stamps: nothing of any subscription leaves its computer.
    call(
        &a,
        "agente",
        "vault_set_project",
        json!({"vault":"s","project":"hw"}),
    );
    call(
        &a,
        "agente",
        "corpus_transaction",
        json!({"vault":"s","operations":[{"document":{"key":"hw:nota/a","title":"a",
            "ring":"Public","scope":0,"original":b"a","segments":[],"claims":[]}}]}),
    );
    ok(&a, &["export-conoscenza", "s", root]);
    ok(&a, &["layer-stamp", root, "hw", "pca"]);
    let mut pending = vec![deposit.clone()];
    while let Some(path) = pending.pop() {
        for entry in std::fs::read_dir(&path).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            assert_ne!(name, "layers");
            if path.is_dir() {
                pending.push(path);
            } else {
                let text = std::fs::read_to_string(&path).unwrap();
                for local in ["notebook", "\"right\"", "pcb"] {
                    assert!(!text.contains(local), "{name} holds {local}");
                }
            }
        }
    }
}

#[test]
fn refusals_leave_no_state() {
    let folder = tempfile::tempdir().unwrap();
    let base = folder.path().join("a");
    let a = computer(&base);
    let deposit = folder.path().join("deposit");
    std::fs::create_dir(&deposit).unwrap();
    let root = deposit.to_str().unwrap();

    refused(&a, &subscribe("../x", root, "s", "pcb"), "layer_config");
    refused(&a, &subscribe("hw", root, "s", "PC B"), "layer_config");
    refused(&a, &subscribe("hw", root, "q", "pcb"), "shared_zone");
    let missing = folder.path().join("nowhere");
    refused(
        &a,
        &subscribe("hw", missing.to_str().unwrap(), "s", "pcb"),
        "does not exist",
    );
    // The folder that holds the vaults cannot be the deposit: the state would travel.
    refused(
        &a,
        &subscribe("hw", base.to_str().unwrap(), "s", "pcb"),
        "inside the folder",
    );
    refused(
        &a,
        &subscribe("hw", folder.path().to_str().unwrap(), "s", "pcb"),
        "inside the folder",
    );
    refused(&a, &["layer-show", "hw"], "not_subscribed");
    assert!(!base.join("layers").exists());

    ok(&a, &subscribe("hw", root, "s", "pcb"));
    refused(&a, &subscribe("hw", root, "t", "pcb"), "already_subscribed");
    refused(
        &a,
        &subscribe("llm", root, "s", "pcb"),
        "already_subscribed",
    );
    call(
        &a,
        "agente",
        "vault_set_project",
        json!({"vault":"t","project":"hw"}),
    );
    call(
        &a,
        "agente",
        "corpus_transaction",
        json!({"vault":"t","operations":[{"document":{"key":"hw:nota/a","title":"a",
            "ring":"Public","scope":0,"original":b"a","segments":[],"claims":[]}}]}),
    );
    refused(&a, &subscribe("llm", root, "t", "pcb"), "empty copy");
}

/// plan-01, verifying G4: two subscriptions of the same copy at the same time.
#[test]
fn of_two_subscriptions_at_once_one_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let deposit = folder.path().join("deposit");
    std::fs::create_dir(&deposit).unwrap();
    let root = deposit.to_str().unwrap();
    for round in 0..8 {
        let config = computer(&folder.path().join(format!("pc{round}")));
        // The vaults exist already: the race is on the state alone.
        for vault in ["s", "q"] {
            call(
                &config,
                "agente",
                "vault_set_project",
                json!({"vault":vault,"project":"hw"}),
            );
        }
        let spawn = |layer: &str| {
            Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
                .args(["cli", config.to_str().unwrap(), "agente"])
                .args(subscribe(layer, root, "s", "pcb"))
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        };
        let both = [spawn("one"), spawn("two")].map(|child| child.wait_with_output().unwrap());
        let taken = both.iter().filter(|output| output.status.success()).count();
        assert!(taken <= 1, "round {round}: both were accepted");
        let states = ["one", "two"]
            .iter()
            .filter(|layer| {
                config
                    .parent()
                    .unwrap()
                    .join(format!("layers/{layer}.json"))
                    .is_file()
            })
            .count();
        assert_eq!(states, taken);
    }
}
