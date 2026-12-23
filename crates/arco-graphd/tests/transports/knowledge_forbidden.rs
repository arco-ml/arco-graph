//! K6: what stops an export, from the real entry point, on E1 and E2. Each refusal names file,
//! node, field and kind, never the value, and leaves the folder as it was. A path inside the
//! repository goes out relative. Every value here is made at run time: none is a real secret.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};

use super::call;

const FORMATS: [(&str, &str, &str); 2] = [("arco", "arco", "json"), ("testo", "testo", "md")];

/// What `cli … declare-secret` prints for `value`, read from standard input. The v0.13.0 name
/// must print the same.
fn declare(config: &Path, value: &str) -> Vec<Value> {
    let hashes = declare_as(config, "declare-secret", value);
    assert_eq!(declare_as(config, "dichiara-segreto", value), hashes);
    hashes
}

fn declare_as(config: &Path, command: &str, value: &str) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .arg("cli")
        .arg(config)
        .args(["agente", command])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(value.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(!String::from_utf8_lossy(&out.stdout).contains(value));
    serde_json::from_slice(&out.stdout).unwrap()
}

fn config(path: &Path, declared: &[&str]) {
    write_config(path, &[]);
    let secrets: Vec<Value> = declared
        .iter()
        .flat_map(|value| declare(path, value))
        .collect();
    write_config(path, &secrets);
}

fn write_config(path: &Path, secrets: &[Value]) {
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,"main_branch_ring":"Secret","declared_secrets":secrets},
            "n":{"path":"n","durability":"buffer","create":true}},
        "sessions":{"agente":{"vaults":{
            "m":{"write":true,"manage":true,"context":{"max_ring":"Secret","allowed_scopes":[]}},
            "n":{"write":true,"manage":true}}}}
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn document(config: &Path, key: &str, title: &str, text: &str, ring: &str) {
    call(
        config,
        "agente",
        "corpus_import",
        json!({"vault":"m","document":{"key":key,"title":title,"original":text.as_bytes(),
            "ring":ring,"scope":0,"segments":[],"claims":[]}}),
    );
}

fn project(config: &Path, vault: &str) {
    call(
        config,
        "agente",
        "vault_set_project",
        json!({"vault":vault,"project":"prova"}),
    );
}

fn cli(config: &Path, command: &str, vault: &str, repo: &Path, format: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .arg("cli")
        .arg(config)
        .args(["agente", command, vault])
        .arg(repo)
        .args(["--formato", format])
        // E-8a9a: an import writes only with a mode.
        .args(if command == "import-conoscenza" {
            &["--mode", "merge"][..]
        } else {
            &[]
        })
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
                found.insert(
                    path.strip_prefix(folder)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                    std::fs::read(&path).unwrap(),
                );
            }
        }
    }
    found
}

/// A clean export first, then the bad document: both formats must refuse, say `kind` and
/// `field`, never show `value`, and leave every file as the clean export wrote it.
fn refused(
    key: &str,
    title: &str,
    text: &str,
    value: &str,
    field: &str,
    kind: &str,
    declared: &[&str],
) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("config.json");
    config(&path, declared);
    project(&path, "m");
    document(&path, "pulito", "pulito", "niente di riservato", "Public");
    let repo = temp.path().join("repo");
    for (format, _, _) in FORMATS {
        let out = cli(&path, "export-conoscenza", "m", &repo, format);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let before = files(&repo);
    document(&path, key, title, text, "Public");
    for (format, folder, extension) in FORMATS {
        let out = cli(&path, "export-conoscenza", "m", &repo, format);
        let shown = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!out.status.success(), "{kind} {format}: {shown}");
        for wanted in [
            kind,
            field,
            &format!("conoscenza/{folder}"),
            &format!(".{extension} node "),
        ] {
            assert!(
                shown.contains(wanted) || (key.contains(value) && wanted.ends_with(" node ")),
                "{wanted}: {shown}"
            );
        }
        assert!(
            !shown.contains(value),
            "{kind} {format} shows the value: {shown}"
        );
        assert_eq!(files(&repo), before, "{kind} {format}: the folder changed");
    }
}

fn case(text: &str, value: &str, kind: &str) {
    refused("nota", "nota", text, value, "field testo:", kind, &[]);
}

#[test]
fn a_secret_in_a_known_form_stops_the_export() {
    for value in [
        format!("ghp_{}", "a1".repeat(18)),
        format!("AKIA{}", "Q7".repeat(8)),
        format!("-----BEGIN RSA {} KEY-----", "PRIVATE"),
        format!("Server=x;Password={}", "gatto1"),
        format!("Server=x;pwd={}", "gatto5"),
        format!("password = {}", "gatto due"),
        format!("Password: {}", "gatto3"),
        format!("{{\"password\": \"{}\"}}", "gatto4"),
        format!("accountkey={}", "abcd".repeat(8)),
    ] {
        case(
            &format!("ecco {value} qui"),
            &value,
            "segreto in forma nota",
        );
    }
    let token = format!("ghp_{}", "b2".repeat(18));
    refused(
        "nota",
        &token,
        "testo pulito",
        &token,
        "field titolo:",
        "segreto in forma nota",
        &[],
    );
    refused(
        &format!("chiave/{token}"),
        "nota",
        "testo",
        &token,
        "field chiave:",
        "segreto in forma nota",
        &[],
    );
}

#[test]
fn a_declared_secret_its_fragments_and_its_encodings_stop_the_export() {
    let secret = "cavallo blu al mare 42";
    let fragment = &secret[7..15];
    let utf16: Vec<u8> = secret.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let unaligned = BASE64.encode(format!("x={secret}"));
    let hex: String = secret.bytes().map(|b| format!("{b:02x}")).collect();
    let percent: String = secret.bytes().map(|b| format!("%{b:02X}")).collect();
    for text in [
        secret.to_owned(),
        format!("solo {fragment}..."),
        BASE64.encode(secret),
        hex,
        percent,
        BASE64.encode(utf16),
        unaligned,
        secret.replace(' ', "+"),
        secret[secret.len() - 9..].to_owned(),
        BASE64.encode(&secret[3..17]),
    ] {
        refused(
            "nota",
            "nota",
            &text,
            &text,
            "field testo:",
            "segreto dichiarato",
            &[secret],
        );
    }
}

#[test]
fn a_high_entropy_text_stops_the_export() {
    let value = "q7Rk2ZpX9mVb4TnL8sWc3HjF6dGy1AeU5oKi0xYt".to_owned();
    case(&format!("chiave {value}"), &value, "testo ad alta entropia");
}

#[test]
fn a_secret_ring_stops_the_export_on_both_formats() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("config.json");
    config(&path, &[]);
    project(&path, "m");
    document(
        &path,
        "riservato",
        "riservato",
        "contenuto-riservato",
        "Secret",
    );
    let repo = temp.path().join("repo");
    for (format, _, _) in FORMATS {
        let out = cli(&path, "export-conoscenza", "m", &repo, format);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && error.contains("above Operational"),
            "{error}"
        );
        assert!(
            error.contains("file conoscenza/{arco,testo}/documento/riservato node")
                && error.contains("field anello:"),
            "{error}"
        );
        assert!(!error.contains("contenuto-riservato"), "{error}");
        assert!(!repo.exists(), "nothing written");
    }
}

#[test]
fn an_absolute_path_outside_the_repository_stops_the_export() {
    for (value, kind) in [
        ("C:\\fuori\\dati", "percorso assoluto di Windows"),
        ("/Users/tizio/dati", "percorso assoluto /Users"),
        ("/home/tizio/dati", "percorso assoluto /home"),
        ("/mnt/c/fuori/dati", "percorso assoluto /mnt"),
        ("\\\\server\\quota\\dati", "percorso di rete"),
        ("/root/dati", "percorso assoluto /root"),
        ("~/dati", "percorso della cartella utente"),
        ("X:/fuori/dati", "percorso assoluto di Windows"),
        ("file://server/quota/dati", "percorso di rete"),
        ("//server/quota/dati", "percorso di rete"),
        ("\\\\?\\UNC\\s\\quota\\dati", "percorso di rete"),
        ("/users/tizio/dati", "percorso assoluto /Users"),
        ("file://localhost/home/tizio", "percorso assoluto /home"),
        ("file:///C:/fuori", "percorso assoluto di Windows"),
    ] {
        case(&format!("vedi {value} ora"), value, kind);
    }
}

#[test]
fn a_path_inside_the_repository_goes_out_relative_and_reads_back() {
    for (format, folder, _) in FORMATS {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.json");
        config(&path, &[]);
        project(&path, "m");
        let repo = temp.path().join("repo");
        let inside = repo.join("src").join("lib.rs");
        let root = repo.display().to_string();
        let text = format!("vedi {} e poi basta\n", inside.display());
        document(&path, "nota", "nota", &text, "Public");
        let out = cli(&path, "export-conoscenza", "m", &repo, format);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            report["percorsi_resi_relativi"][0]["campo"], "testo",
            "{report}"
        );
        let old = &report["percorsi_resi_relativi"][0];
        assert_eq!(
            report["relativized_paths"][0],
            serde_json::json!({"key": old["chiave"], "field": old["campo"]}),
            "{report}"
        );
        let written = files(&repo.join("conoscenza").join(folder));
        assert!(!written.is_empty());
        for bytes in written.values() {
            let content = String::from_utf8_lossy(bytes);
            assert!(
                !content.contains(&root) && !content.contains(&root.replace('\\', "\\\\")),
                "{content}"
            );
        }
        assert!(
            written
                .values()
                .any(|b| String::from_utf8_lossy(b).contains("vedi src/lib.rs e poi basta")),
            "{format}"
        );
        project(&path, "n");
        let back = cli(&path, "import-conoscenza", "n", &repo, format);
        assert!(
            back.status.success(),
            "{format}: {}",
            String::from_utf8_lossy(&back.stderr)
        );
    }
}

/// Fields, segments and sequence names are read too, and made relative like the text.
#[test]
fn nested_fields_and_sequences_are_checked_and_made_relative() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("config.json");
    config(&path, &[]);
    project(&path, "m");
    let repo = temp.path().join("repo");
    let inside = |name: &str| repo.join(name).display().to_string();
    let write = |key: &str, sequence: Option<&str>, field: &str, segment: &str| {
        let mut operation = json!({"document":{"key":key,"title":"t","ring":"Public","scope":0,
            "original":b"testo".to_vec(),"claims":[],
            "segments":[{"location":{"Page":1},"text":segment}],
            "subject":{"kind":"elemento","name":key},"fields":{"nota":field}}});
        if let Some(sequence) = sequence {
            operation["sequence"] = json!(sequence);
        }
        call(
            &path,
            "agente",
            "corpus_transaction",
            json!({"vault":"m","operations":[operation]}),
        );
    };
    write(
        "registro/{n}",
        Some(&format!("righe di {}", inside("diario"))),
        &inside("campo"),
        &inside("pezzo"),
    );
    for (format, folder, _) in FORMATS {
        let out = cli(&path, "export-conoscenza", "m", &repo, format);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        let changed = report["percorsi_resi_relativi"].to_string();
        for field in [
            "campi.valori.nota",
            "segmenti[0].testo",
            "indice.json",
            "sequenza.nome",
        ] {
            assert!(changed.contains(field), "{field}: {changed}");
        }
        let root = repo.display().to_string();
        for bytes in files(&repo.join("conoscenza").join(folder)).values() {
            let content = String::from_utf8_lossy(bytes);
            assert!(
                !content.contains(&root) && !content.contains(&root.replace('\\', "\\\\")),
                "{content}"
            );
        }
    }
    let before = files(&repo);
    write("registro/fuori", None, "/home/tizio/x", "pulito");
    for (format, _, _) in FORMATS {
        let out = cli(&path, "export-conoscenza", "m", &repo, format);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && error.contains("field campi.valori.nota:"),
            "{error}"
        );
        assert_eq!(files(&repo), before);
    }
}

/// E-72d6 from the command line: a shared zone refuses at once, on that note, a key that
/// differs only by case or looks like a secret; a vault that is not shared takes both, and real
/// model names are written and published.
#[test]
fn a_shared_zone_refuses_a_bad_key_when_it_is_written() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let vault = |name: &str, shared: bool| json!({"path":name,"create":true,"durability":"buffer","shared_zone":shared});
    std::fs::write(
        &path,
        json!({"vaults":{"shared":vault("shared", true),"own":vault("own", false)},
            "sessions":{"s":{"vaults":{"shared":{"manage":true,"write":true},"own":{"manage":true,"write":true}}}}})
        .to_string(),
    )
    .unwrap();
    let note = |vault: &str, key: &str| {
        json!({"vault":vault,"document":{"key":key,"title":"n","original":"testo".as_bytes(),
            "ring":"Public","scope":0,"segments":[],"claims":[]}})
    };
    let token = "Zx8_vB3nQ-mK7pL2wR9tY4uI6oP1aS5dF0gHjKlZcVbN";
    super::call(
        &path,
        "s",
        "vault_set_project",
        json!({"vault":"shared","project":"p"}),
    );
    super::call(
        &path,
        "s",
        "corpus_import",
        note("shared", "scoperta/Qwen2.5-Coder-32B-Instruct-Q4_K_M"),
    );

    let error = super::call_error(
        &path,
        "s",
        "corpus_import",
        note("shared", "scoperta/qwen2.5-coder-32b-instruct-q4_k_m"),
    );
    assert!(error.contains("differs only by case"), "{error}");
    let error = super::call_error(&path, "s", "corpus_import", note("shared", token));
    assert!(
        error.contains("not allowed in a shared zone") && !error.contains(token),
        "{error}"
    );
    let batch = json!({"vault":"shared","batch":{"nodes":[
        {"key":format!("p:scoperta/{token}"),"kind":"scoperta","original":[1],"access_ring":"Public","scope_id":0,
         "status":"Extracted","horizon":0}],"edges":[]}});
    let error = super::call_error(&path, "s", "graph_put_batch", batch);
    assert!(error.contains("not allowed in a shared zone"), "{error}");
    // The same key again is a new version, not a case conflict.
    super::call(
        &path,
        "s",
        "corpus_import",
        note("shared", "scoperta/Qwen2.5-Coder-32B-Instruct-Q4_K_M"),
    );
    for key in [token, "nota/A", "nota/a"] {
        super::call(&path, "s", "corpus_import", note("own", key));
    }
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args([
            "cli",
            path.to_str().unwrap(),
            "s",
            "export-conoscenza",
            "shared",
        ])
        .arg(folder.path().join("repo"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

/// E-72d6: a forbidden key already in a vault, as an earlier version let it in. The export
/// names it by a code, `retire-knowledge` takes the code, and then the export passes, also
/// when the vault keeps its history. The key is never printed nor written.
#[test]
fn a_forbidden_key_already_there_is_retired_by_its_code() {
    let secret = format!(
        "sk-proj-{}",
        BASE64
            .encode(blake3::hash(b"e-72d6").as_bytes())
            .replace(['+', '/', '='], "x")
    );
    let key = format!("prova:nota/{secret}");
    for keeps_history in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("config.json");
        // Not a shared zone: the write is accepted, as it was before.
        std::fs::write(
            &path,
            json!({"vaults":{"m":{"path":"m","durability":"buffer","create":true,
                    "keep_history":keeps_history}},
                "sessions":{"agente":{"vaults":{"m":{"write":true,"manage":true}}}}})
            .to_string(),
        )
        .unwrap();
        project(&path, "m");
        document(&path, &key, "t", "text", "Public");
        call(
            &path,
            "agente",
            "graph_put_batch",
            json!({"vault":"m","batch":{"nodes":[{"key":format!("prova:altro/{secret}"),
                "kind":"nota","original":b"x".as_slice(),"access_ring":"Public","scope_id":0}],
                "edges":[]}}),
        );
        let repo = folder.path().join("repo");
        for round in 0..2 {
            let refused = cli(&path, "export-conoscenza", "m", &repo, "arco");
            let error = String::from_utf8_lossy(&refused.stderr).into_owned();
            assert!(
                !refused.status.success() && !error.contains(&secret),
                "{error}"
            );
            let at = error
                .find('@')
                .unwrap_or_else(|| panic!("no code: {error}"));
            let code = &error[at..at + 13];
            let retired = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
                .arg("cli")
                .arg(&path)
                .args(["agente", "retire-knowledge", "m", code])
                .output()
                .unwrap();
            let answer = String::from_utf8_lossy(&retired.stdout).into_owned();
            assert!(
                retired.status.success(),
                "{round}: {answer}{}",
                String::from_utf8_lossy(&retired.stderr)
            );
            assert!(
                answer.contains(code) && !answer.contains(&secret),
                "{answer}"
            );
        }
        let passed = cli(&path, "export-conoscenza", "m", &repo, "arco");
        assert!(
            passed.status.success(),
            "{}",
            String::from_utf8_lossy(&passed.stderr)
        );
        for (name, bytes) in files(&repo) {
            assert!(!name.contains(&secret));
            assert!(!String::from_utf8_lossy(&bytes).contains(&secret), "{name}");
        }
    }
}
