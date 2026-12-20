//! R-015: vault paths that one volume takes for one folder (case on NTFS and default APFS,
//! Unicode form on APFS) are refused by the configuration, at the first start and after, with
//! the names of the two vaults. The check does not depend on the volume.

use std::path::Path;

use serde_json::json;

use super::{call, call_error};

fn config(path: &Path, vaults: &[(&str, &str)]) {
    let mut config = json!({"vaults":{},"sessions":{"s":{"vaults":{}}}});
    for (name, folder) in vaults {
        config["vaults"][name] = json!({"path":folder,"durability":"buffer","create":true});
        config["sessions"]["s"]["vaults"][name] = json!({"manage":true,"write":true});
    }
    std::fs::write(path, config.to_string()).unwrap();
}

#[test]
fn two_vault_paths_equal_up_to_case_are_refused_at_every_start() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path, &[("a", "Dati"), ("b", "dati")]);
    let expected =
        "configuration names the same vault twice, up to case or Unicode form: a (Dati), b (dati)";
    // First start: neither folder exists yet.
    let error = call_error(&path, "s", "vault_status", json!({"vault":"a"}));
    assert!(error.contains(expected), "{error}");
    assert!(!folder.path().join("Dati").exists());
    // `Dati` made by a configuration with only `a`: the pair is refused the same way.
    config(&path, &[("a", "Dati")]);
    call(&path, "s", "vault_mount", json!({"vault":"a"}));
    assert!(folder.path().join("Dati").exists());
    config(&path, &[("a", "Dati"), ("b", "dati")]);
    let error = call_error(&path, "s", "vault_status", json!({"vault":"a"}));
    assert!(error.contains(expected), "{error}");
}

#[test]
fn two_vault_paths_equal_up_to_unicode_form_are_refused() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    // "é" precomposed (NFC) and "e" with the combining acute accent (NFD).
    config(&path, &[("a", "caf\u{e9}"), ("b", "cafe\u{301}")]);
    let error = call_error(&path, "s", "vault_status", json!({"vault":"a"}));
    assert!(
        error.contains("configuration names the same vault twice, up to case or Unicode form: a (caf\u{e9}), b (cafe\u{301})"),
        "{error}"
    );
}

#[test]
fn the_same_path_written_twice_keeps_its_message() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path, &[("a", "m"), ("b", "./m")]);
    let error = call_error(&path, "s", "vault_status", json!({"vault":"a"}));
    assert!(
        error.contains("configuration aliases the same vault more than once"),
        "{error}"
    );
}
