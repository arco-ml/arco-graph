//! Originals packed after ingestion, large requests on stdio and the base64 original field.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{Value, json};

use super::{call, call_error, cli_output};

fn config(path: &Path, packing: Value, limit: Option<u64>) {
    let mut config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,"originals_compression":packing}},
        "sessions":{"writer":{"vaults":{"m":{"manage":true,"write":true}}}}
    });
    if packing.is_null() {
        config["vaults"]["m"]
            .as_object_mut()
            .unwrap()
            .remove("originals_compression");
    }
    if let Some(limit) = limit {
        config["max_request_bytes"] = json!(limit);
    }
    std::fs::write(path, config.to_string()).unwrap();
}

/// A mail-like original: repeated text with accents, about `size` bytes.
fn original(seed: usize, size: usize) -> Vec<u8> {
    let line = format!("Messaggio {seed}: perché il preventivo è già pronto, città e caffè.\r\n");
    line.repeat(size / line.len() + 1).into_bytes()
}

fn document(key: &str, bytes: &[u8], base64: bool) -> Value {
    let mut doc = json!({
        "key": key, "title": key, "ring": "Public", "scope": 0,
        "segments": [{"text": "Messaggio", "location": {"Lines": {"first": 1, "last": 1}}}],
        "claims": []
    });
    if base64 {
        doc["original_base64"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
    } else {
        doc["original"] = json!(bytes);
    }
    json!({"vault": "m", "document": doc})
}

fn raw_blob(result: &Value) -> Vec<u8> {
    result["bytes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_u64().unwrap() as u8)
        .collect()
}

struct Mcp {
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Mcp {
    fn send_line(&mut self, line: &str) -> Value {
        writeln!(self.input, "{line}").unwrap();
        self.input.flush().unwrap();
        let mut reply = String::new();
        self.output.read_line(&mut reply).unwrap();
        serde_json::from_str(&reply).unwrap()
    }

    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        self.next += 1;
        let request = json!({"jsonrpc":"2.0","id":self.next,"method":"tools/call",
            "params":{"name":name,"arguments":arguments}});
        let reply = self.send_line(&request.to_string());
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert_ne!(reply["result"]["isError"], true, "{name}: {text}");
        serde_json::from_str(text).unwrap()
    }
}

#[test]
fn originals_pack_in_the_background_and_read_back_identical() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(
        &path,
        json!({"codec":"brotli","level":5}),
        Some(8 * 1024 * 1024),
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["stdio", path.to_str().unwrap(), "writer"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut mcp = Mcp {
        input: child.stdin.take().unwrap(),
        output: BufReader::new(child.stdout.take().unwrap()),
        next: 1,
    };
    let init = mcp.send_line(
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}})
            .to_string(),
    );
    assert_eq!(
        init["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    writeln!(
        mcp.input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();

    // 3 MiB of original travels as base64 (about 4 MiB of request), above the 2 MiB default.
    let originals = [
        original(1, 3 * 1024 * 1024),
        original(2, 40_000),
        original(3, 10),
    ];
    let mut uids = Vec::new();
    for (i, bytes) in originals.iter().enumerate() {
        let receipt = mcp.tool(
            "corpus_import",
            document(&format!("mail/{i}"), bytes, i != 2),
        );
        assert_eq!(receipt["written"], true);
        uids.push(receipt["document"].as_u64().unwrap());
    }

    let start = Instant::now();
    let progress = loop {
        let status = mcp.tool("vault_status", json!({"vault":"m"}));
        let progress = status["originals"]["progress"].clone();
        assert_eq!(status["originals"]["codec"], "brotli");
        if progress["done"] == true && progress["packed"].as_u64().unwrap() >= 3 {
            break progress;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "{status}");
        std::thread::sleep(Duration::from_millis(200));
    };
    assert_eq!(progress["running"], true);
    assert!(progress["packed_bytes"].as_u64() < progress["raw_bytes"].as_u64());
    for (uid, bytes) in uids.iter().zip(&originals) {
        let blob = mcp.tool("get_raw_blob", json!({"vault":"m","uid":uid}));
        assert_eq!(&raw_blob(&blob), bytes);
    }

    // An oversized request is answered with an error and the session keeps working.
    let oversized = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"tools/call\",\"params\":{{\"pad\":\"{}\"}}}}",
        "x".repeat(9 * 1024 * 1024)
    );
    let refused = mcp.send_line(&oversized);
    assert_eq!(refused["error"]["code"], -32600);
    assert_eq!(
        refused["error"]["message"],
        "request exceeds max_request_bytes"
    );
    let again = mcp.tool("get_raw_blob", json!({"vault":"m","uid":uids[2]}));
    assert_eq!(raw_blob(&again), originals[2]);

    drop(mcp);
    assert!(child.wait().unwrap().success());

    // After restart the CLI reads the packed originals without packing anything itself.
    for (uid, bytes) in uids.iter().zip(&originals) {
        let blob = call(
            &path,
            "writer",
            "get_raw_blob",
            json!({"vault":"m","uid":uid}),
        );
        assert_eq!(&raw_blob(&blob), bytes);
    }
}

#[test]
fn cli_packs_on_request_and_reports_unconfigured_vaults() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path, json!({"codec":"xz","level":6}), None);
    let originals = [original(4, 15_000), original(5, 4_000)];
    let mut uids = Vec::new();
    for (i, bytes) in originals.iter().enumerate() {
        let receipt = call(
            &path,
            "writer",
            "corpus_import",
            document(&format!("k/{i}"), bytes, i == 0),
        );
        uids.push(receipt["document"].as_u64().unwrap());
    }
    // Windows limits a command line to 32 KiB, so the CLI originals stay small.
    // The one-shot CLI does not start the background packer.
    let status = call(&path, "writer", "vault_status", json!({"vault":"m"}));
    assert_eq!(status["mounted"], false);
    assert_eq!(
        status["originals"],
        json!({"codec":"xz","level":6,"progress":null})
    );
    let first = call(
        &path,
        "writer",
        "vault_pack_originals",
        json!({"vault":"m","max":1}),
    );
    assert_eq!(
        (first["packed"].clone(), first["done"].clone()),
        (json!(1), json!(false))
    );
    let rest = call(
        &path,
        "writer",
        "vault_pack_originals",
        json!({"vault":"m"}),
    );
    assert_eq!(
        (rest["packed"].clone(), rest["done"].clone()),
        (json!(1), json!(true))
    );
    assert_eq!(rest["codec"], "xz");
    let none = call(
        &path,
        "writer",
        "vault_pack_originals",
        json!({"vault":"m"}),
    );
    assert_eq!(none["packed"], 0);
    for (uid, bytes) in uids.iter().zip(&originals) {
        let blob = call(
            &path,
            "writer",
            "get_raw_blob",
            json!({"vault":"m","uid":uid}),
        );
        assert_eq!(&raw_blob(&blob), bytes);
    }
    // Re-importing an identical original after packing writes nothing.
    let again = call(
        &path,
        "writer",
        "corpus_import",
        document("k/0", &originals[0], true),
    );
    assert_eq!(again["written"], false);

    // A vault without the parameter keeps LZ4 originals and says why it cannot pack.
    std::fs::create_dir(folder.path().join("p")).unwrap();
    let plain = folder.path().join("p").join("plain.json");
    config(&plain, Value::Null, None);
    let error = call_error(
        &plain,
        "writer",
        "vault_pack_originals",
        json!({"vault":"m"}),
    );
    assert!(
        error.contains("originals_compression is not configured"),
        "{error}"
    );
    let status = call(&plain, "writer", "vault_status", json!({"vault":"m"}));
    assert_eq!(status["originals"], Value::Null);
}

#[test]
fn configuration_and_documents_are_checked() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    for (packing, limit, message) in [
        (json!({"codec":"zstd"}), None, "unknown originals codec"),
        (
            json!({"codec":"xz","level":10}),
            None,
            "xz level must be 0-9",
        ),
        (
            json!({"codec":"brotli","level":12}),
            None,
            "brotli level must be 0-11",
        ),
        (
            json!({"codec":"xz"}),
            Some(100),
            "max_request_bytes must be between",
        ),
    ] {
        config(&path, packing, limit);
        let output = cli_output(&path, "writer", "vault_status", json!({"vault":"m"}));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && stderr.contains(message),
            "{stderr}"
        );
    }
    config(&path, json!({"codec":"xz"}), None);
    let mut both = document("d", b"ciao", true);
    both["document"]["original"] = json!([1, 2]);
    let error = call_error(&path, "writer", "corpus_import", both);
    assert!(
        error.contains("exactly one of original and original_base64"),
        "{error}"
    );
    let mut bad = document("d", b"ciao", true);
    bad["document"]["original_base64"] = json!("non è base64!");
    let error = call_error(&path, "writer", "corpus_import", bad);
    assert!(error.contains("not valid base64"), "{error}");
}

#[test]
fn native_text_skips_originals_above_the_vault_threshold() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,"native_text_max_bytes":1000}},
        "sessions":{"writer":{"vaults":{"m":{"manage":true,"write":true}}}}
    });
    std::fs::write(&path, config.to_string()).unwrap();
    let small = call(
        &path,
        "writer",
        "corpus_import",
        document("small", &original(6, 500), true),
    );
    let large = call(
        &path,
        "writer",
        "corpus_import",
        document("large", &original(7, 5000), true),
    );
    let found = call(
        &path,
        "writer",
        "corpus_search",
        json!({"vault":"m","query":"preventivo","include_native":true,"limit":10}),
    );
    assert_eq!(found["node_uids"], json!([small["document"]]), "{found}");
    // The passage search and the original are unaffected.
    let passages = call(
        &path,
        "writer",
        "corpus_search",
        json!({"vault":"m","query":"Messaggio"}),
    );
    assert_eq!(passages["hits"].as_array().unwrap().len(), 2);
    let blob = call(
        &path,
        "writer",
        "get_raw_blob",
        json!({"vault":"m","uid":large["document"]}),
    );
    assert_eq!(raw_blob(&blob), original(7, 5000));
}
