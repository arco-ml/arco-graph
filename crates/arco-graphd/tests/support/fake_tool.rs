//! A test double of an external tool for the connector prove (protocol 1). Not released.
//!
//! `arco-connector-fake [--mode M] [--log FILE] [--namespace LABEL]`
//! - ok: bag-of-words unit vectors of 8 dimensions;
//! - error: answers encode with an error frame; garbage: a line that is not JSON;
//! - not-unit: vectors that are not unit length; short: one vector less than asked;
//! - slow: waits 5 s before each encode; old-protocol: opens with protocol 2;
//! - no-encode: offers no encode capability; exit: stops after the opening.
//!
//! With --log, every encode request is appended to FILE as one JSON line.
use std::io::{self, BufRead, Write};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

fn vector(text: &str) -> Vec<f32> {
    let mut v = [0.01f32; 8];
    for word in text.split_whitespace() {
        let word = word.to_lowercase();
        v[usize::from(blake3::hash(word.as_bytes()).as_bytes()[0]) % 8] += 1.0;
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.iter().map(|x| x / norm).collect()
}

fn encoded(v: &[f32]) -> String {
    STANDARD.encode(v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let mode = option("--mode").unwrap_or_else(|| "ok".into());
    let log = option("--log");
    let label = option("--namespace").unwrap_or_else(|| "fake".into());
    let namespace = blake3::hash(label.as_bytes()).to_hex().to_string();
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let request: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        let reply = if request.get("hello").is_some() {
            let protocol = if mode == "old-protocol" { 2 } else { 1 };
            let capabilities = if mode == "no-encode" {
                json!([])
            } else {
                json!(["encode"])
            };
            json!({"protocol":protocol,"tool":"arco-connector-fake","version":"0",
                "capabilities":capabilities,"encode":{"dimension":8,"namespace":namespace}})
            .to_string()
        } else if let Some(encode) = request.get("encode") {
            if let Some(path) = &log {
                let mut file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .unwrap();
                writeln!(file, "{encode}").unwrap();
            }
            let texts: Vec<&str> = encode["texts"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            match mode.as_str() {
                "error" => json!({"error":"tool detail that must not reach clients"}).to_string(),
                "garbage" => "not json".to_owned(),
                "exit" => return,
                "slow" => {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    json!({"vectors": texts.iter().map(|t| encoded(&vector(t))).collect::<Vec<_>>()}).to_string()
                }
                "not-unit" => json!({"vectors": texts.iter().map(|_| encoded(&[1.0; 8])).collect::<Vec<_>>()}).to_string(),
                "short" => json!({"vectors": texts.iter().skip(1).map(|t| encoded(&vector(t))).collect::<Vec<_>>()}).to_string(),
                _ => json!({"vectors": texts.iter().map(|t| encoded(&vector(t))).collect::<Vec<_>>()}).to_string(),
            }
        } else {
            json!({"error":"unknown request"}).to_string()
        };
        if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
            break;
        }
    }
}
