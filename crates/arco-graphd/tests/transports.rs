use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

use serde_json::{Value, json};

const TOKEN: &str = "test-fixture-only-64-byte-token-0123456789abcd";

fn fixture(path: &Path) {
    let config = json!({
        "vaults":{
            "alpha":{"path":"alpha","durability":"buffer","create":true},
            "beta":{"path":"beta","durability":"buffer","create":true}
        },
        "sessions":{
            "staff":{
                "token_hash":blake3::hash(TOKEN.as_bytes()).to_hex().to_string(),
                "vaults":{
                    "alpha":{"manage":true,"write":true,"context":{"max_ring":"Secret","allowed_scopes":[2]}},
                    "beta":{"manage":true,"write":true}
                }
            },
            "visitor":{"vaults":{"alpha":{}}}
        }
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn call(path: &Path, user: &str, method: &str, params: Value) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args([
            "cli",
            path.to_str().unwrap(),
            user,
            "call",
            method,
            &params.to_string(),
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}

fn batch() -> Value {
    json!({"nodes":[{"kind":"note","original":[65],"access_ring":"Public","scope_id":0},
                   {"kind":"note","original":[66],"access_ring":"Public","scope_id":0}],
           "edges":[{"source":{"New":0},"target":{"New":1},"predicate":"relation"}]})
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn http(
    address: &str,
    token: Option<&str>,
    origin: Option<&str>,
    message: Value,
) -> (u16, Option<Value>) {
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(6)))
        .unwrap();
    let body = message.to_string();
    write!(stream,"POST /rpc HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",body.len()).unwrap();
    if let Some(token) = token {
        write!(stream, "Authorization: Bearer {token}\r\n").unwrap();
    }
    if let Some(origin) = origin {
        write!(stream, "Origin: {origin}\r\n").unwrap();
    }
    write!(stream, "\r\n{body}").unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap();
    let code = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (
        code,
        (!body.is_empty()).then(|| serde_json::from_str(body).unwrap()),
    )
}

#[test]
fn cli_mcp_and_http_keep_sessions_and_local_ids_isolated() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("server.json");
    fixture(&config);
    let alpha = call(
        &config,
        "staff",
        "graph_put_batch",
        json!({"vault":"alpha","batch":batch()}),
    );
    let beta = call(
        &config,
        "staff",
        "graph_put_batch",
        json!({"vault":"beta","batch":{"nodes":[{"kind":"note","original":[90],"access_ring":"Public","scope_id":0}],"edges":[]}}),
    );
    assert_eq!(alpha["nodes"][0], beta["nodes"][0]);
    assert_eq!(
        call(
            &config,
            "staff",
            "get_raw_blob",
            json!({"vault":"beta","uid":1})
        )["bytes"],
        json!([90])
    );
    let branch=call(&config,"staff","branch_control",json!({"vault":"alpha","action":"fork","branch":0,"name":"restricted","premise":"proof","policy":{"ring":"Secret","scopes":[2]}}))["branch_id"].as_u64().unwrap();

    let mut mcp = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["stdio", config.to_str().unwrap(), "visitor"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let requests = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"graph_traverse","arguments":{"vault":"alpha","uid":1,"predicate":"relation","hops":1,"direction":"Forward"}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_raw_blob","arguments":{"vault":"alpha","branch":branch,"uid":1}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"get_raw_blob","arguments":{"vault":"beta","uid":1}}}),
    ];
    let mut input = mcp.stdin.take().unwrap();
    for request in requests {
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let output = mcp.wait_with_output().unwrap();
    assert!(output.status.success());
    let replies: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 4);
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-11-25");
    let mcp_traverse: Value =
        serde_json::from_str(replies[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(mcp_traverse["uids"], json!([2]));
    assert_eq!(replies[2]["result"]["isError"], true);
    assert_eq!(replies[3]["result"]["isError"], true);

    let mut server = Running(
        Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .args(["http", config.to_str().unwrap(), "127.0.0.1:0"])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut startup = String::new();
    BufReader::new(server.0.stderr.take().unwrap())
        .read_line(&mut startup)
        .unwrap();
    let addr = startup.split_whitespace().last().unwrap();
    let rpc = json!({"jsonrpc":"2.0","id":10,"method":"graph_traverse","params":{"vault":"alpha","uid":1,"predicate":"relation","hops":1,"direction":"Forward"}});
    assert_eq!(http(addr, None, None, rpc.clone()).0, 401);
    assert_eq!(
        http(
            addr,
            Some(TOKEN),
            Some("http://invalid.example"),
            rpc.clone()
        )
        .0,
        403
    );
    let (code, reply) = http(addr, Some(TOKEN), None, rpc);
    assert_eq!(code, 200);
    assert_eq!(reply.unwrap()["result"], mcp_traverse);
}

#[test]
fn search_responses_stay_equal_for_a_reader_after_private_import_and_restart() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("server.json");
    fixture(&config);

    let document = |key: &str, text: &str, ring: &str, scope: u32| {
        json!({
            "key":key,
            "title":"ESP32",
            "original":text.as_bytes(),
            "ring":ring,
            "scope":scope,
            "segments":[{"location":{"Page":2},"text":text}],
            "claims":[]
        })
    };
    let args = json!({"vault":"alpha","query":"ESP32"});
    call(
        &config,
        "staff",
        "corpus_import",
        json!({"vault":"alpha","document":document("public", "ESP32 with OLED", "Public", 0)}),
    );
    let visible = call(&config, "visitor", "corpus_search", args.clone());
    let ranked = call(&config, "visitor", "corpus_similar", args.clone());
    assert_eq!(visible["hits"][0]["location"], json!({"Page":2}));
    let private = call(
        &config,
        "staff",
        "branch_control",
        json!({"vault":"alpha","action":"fork","branch":0,"name":"private","premise":"restricted material","policy":{"ring":"Secret","scopes":[2]}}),
    )["branch_id"].as_u64().unwrap();
    call(
        &config,
        "staff",
        "corpus_import",
        json!({"vault":"alpha","branch":private,"document":document("private", "ESP32 ESP32 ESP32", "Secret", 2)}),
    );

    let unauthorized = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args([
            "cli",
            config.to_str().unwrap(),
            "visitor",
            "reindex-search",
            "alpha",
        ])
        .output()
        .unwrap();
    assert!(!unauthorized.status.success());
    let authorized = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args([
            "cli",
            config.to_str().unwrap(),
            "staff",
            "reindex-search",
            "alpha",
        ])
        .output()
        .unwrap();
    assert!(authorized.status.success());

    assert_eq!(
        visible,
        call(&config, "visitor", "corpus_search", args.clone())
    );
    assert_eq!(ranked, call(&config, "visitor", "corpus_similar", args));
    let allowed = call(
        &config,
        "staff",
        "corpus_search",
        json!({"vault":"alpha","branch":private,"query":"ESP32"}),
    );
    assert_eq!(allowed["hits"][0]["key"], "private");
    assert_eq!(allowed["hits"][1]["key"], "public");
}
