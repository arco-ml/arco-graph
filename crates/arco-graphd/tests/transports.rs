use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::Path,
    process::{Child, Command, Output, Stdio},
    time::Duration,
};

use serde_json::{Value, json};

#[path = "transports/backup.rs"]
mod backup;
#[path = "transports/conflict.rs"]
mod conflict;
#[path = "transports/corpus_paths.rs"]
mod corpus_paths;
#[path = "transports/documents.rs"]
mod documents;
#[path = "transports/fields.rs"]
mod fields;
#[path = "transports/ken_release.rs"]
mod ken_release;
#[path = "transports/knowledge_compare.rs"]
mod knowledge_compare;
#[path = "transports/knowledge_export.rs"]
mod knowledge_export;
#[path = "transports/knowledge_forbidden.rs"]
mod knowledge_forbidden;
#[path = "transports/knowledge_import.rs"]
mod knowledge_import;
#[path = "transports/knowledge_text.rs"]
mod knowledge_text;
#[path = "transports/layer.rs"]
mod layer;
#[path = "transports/layer_publish.rs"]
mod layer_publish;
#[path = "transports/layer_subscribe.rs"]
mod layer_subscribe;
#[path = "transports/layer_sync.rs"]
mod layer_sync;
#[path = "transports/limits.rs"]
mod limits;
#[path = "transports/log_file.rs"]
mod log_file;
#[path = "transports/node_keys.rs"]
mod node_keys;
#[path = "transports/open_main_scopes.rs"]
mod open_main_scopes;
#[path = "transports/originals.rs"]
mod originals;
#[path = "transports/purge.rs"]
mod purge;
#[path = "transports/rebuild.rs"]
mod rebuild;
#[path = "transports/registry.rs"]
mod registry;
#[path = "transports/select_guard.rs"]
mod select_guard;
#[path = "transports/sequence_restore.rs"]
mod sequence_restore;
#[path = "transports/shared_zone.rs"]
mod shared_zone;
#[path = "transports/transaction.rs"]
mod transaction;
#[path = "transports/traverse.rs"]
mod traverse;
#[path = "transports/vault_identity.rs"]
mod vault_identity;

const TOKEN: &str = "test-fixture-only-64-byte-token-0123456789abcd";

/// Maximum time a test helper waits for a response. Slow disks can delay
/// replies well past a few seconds, so allow generous headroom; a response
/// that never arrives must still fail the test via this timeout.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);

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
    let result = cli_output(path, user, method, params);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}

fn cli_output(path: &Path, user: &str, method: &str, params: Value) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args([
            "cli",
            path.to_str().unwrap(),
            user,
            "call",
            method,
            &params.to_string(),
        ])
        .output()
        .unwrap()
}

fn call_error(path: &Path, user: &str, method: &str, params: Value) -> String {
    let result = cli_output(path, user, method, params);
    assert!(!result.status.success());
    String::from_utf8(result.stderr).unwrap()
}

#[test]
fn markdown_links_share_a_cited_snapshot_across_cli_sync_derive_and_rpc() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("config.json");
    fixture(&config);
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .arg("cli")
            .arg(&config)
            .arg("staff")
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let query = |params: Value| call(&config, "visitor", "corpus_document_links", params);
    let file = temp.path().join("instructions.md");
    let state = temp.path().join("sync.json");
    let source = "manual/procedures/instructions.md";
    let target = "manual/parts/Gasket.md";
    let text = "# Service\r\n\r\nOrder the [replacement](../parts/Gasket.md).\r\nSee [[Gasket|the part]].\r\n";
    std::fs::write(&file, text).unwrap();
    let sync = [
        "sync",
        "alpha",
        "0",
        source,
        file.to_str().unwrap(),
        state.to_str().unwrap(),
        "public",
        "0",
    ];
    assert_eq!(run(&sync), "imported");
    assert_eq!(
        query(json!({"vault":"alpha","source_key":source}))["links"],
        json!([])
    );
    let input = |key: &str, ring: &str| {
        json!({"vault":"alpha","document_format":"markdown",
        "document":{"key":key,"title":"Gasket","original":b"# Gasket".to_vec(),"ring":ring,"scope":0,"segments":[],"claims":[]}})
    };
    let dst = call(&config, "staff", "corpus_import", input(target, "Public"));
    let before = query(json!({"vault":"alpha","target_key":target}));
    let lines = before["links"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["line"], 3);
    assert_eq!(lines[1]["line"], 4);
    assert_eq!(lines[0]["target_uid"], dst["document"]);
    assert_eq!(lines[0]["source_key"], source);
    assert_eq!(
        run(&["document-links", "alpha", "0"])["links"],
        before["links"]
    );
    // A private homonym is ambiguous only for a reader who can see it.
    let fork = call(
        &config,
        "staff",
        "branch_control",
        json!({"vault":"alpha","action":"fork","branch":0,
        "name":"private","premise":"Restricted manuals","policy":{"ring":"Secret","scopes":[]}}),
    );
    let branch = &fork["branch_id"];
    let mut private = input("manual/private/Gasket.md", "Secret");
    private["branch"] = branch.clone();
    call(&config, "staff", "corpus_import", private);
    assert_eq!(
        query(json!({"vault":"alpha","source_key":source}))["links"],
        before["links"]
    );
    assert_eq!(
        call(
            &config,
            "staff",
            "corpus_document_links",
            json!({"vault":"alpha","branch":branch,"source_key":source})
        )["links"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let copy = "manual/procedures/alternate.md";
    let uid = lines[0]["source_uid"].as_u64().unwrap().to_string();
    run(&["derive", "alpha", "0", &uid, copy, "alternate.md"]);
    assert_eq!(
        query(json!({"vault":"alpha","source_key":copy}))["links"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    std::fs::write(&file, "# Service\n").unwrap();
    assert_eq!(run(&sync), "imported");
    assert_eq!(
        query(json!({"vault":"alpha","source_key":source}))["links"],
        json!([])
    );
    let historical = query(json!({"vault":"alpha","revision":dst["revision"],"source_key":source}));
    assert_eq!(historical, before);
}

#[test]
fn import_selects_the_configured_profile_for_each_vault() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("server.json");
    fixture(&config);
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
    settings["vaults"]["beta"]["extraction_profile"] = json!("structural");
    std::fs::write(&config, settings.to_string()).unwrap();
    let path = temp.path().join("wiring.md");
    std::fs::write(
        &path,
        "# ESP32 DevKit\n| MFRC522 | SPI |\n\n| Subject | Predicate | Object |\n| tool: Press | uses | part: Die |\n",
    )
    .unwrap();
    for (vault, claims) in [
        (
            "alpha",
            1 + usize::from(cfg!(feature = "compatibility-profile")),
        ),
        ("beta", 1),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .arg("cli")
            .arg(&config)
            .args(["staff", "import", vault, "0", "wiring"])
            .arg(&path)
            .args(["public", "0"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let imported: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(imported["claims"], claims);
        let result = call(
            &config,
            "staff",
            "corpus_relations",
            json!({"vault": vault}),
        );
        assert_eq!(result["relations"].as_array().unwrap().len(), claims);
    }
    let (unsupported, diagnostic) = if cfg!(feature = "compatibility-profile") {
        ("typo", "unknown variant")
    } else {
        ("compatibility", "compatibility-profile")
    };
    settings["vaults"]["beta"]["extraction_profile"] = json!(unsupported);
    std::fs::write(config.clone(), settings.to_string()).unwrap();
    assert!(
        call_error(&config, "staff", "vault_mount", json!({"vault":"beta"})).contains(diagnostic)
    );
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

fn start_http(config: &Path) -> (Running, String) {
    start_server(config, "http", &["127.0.0.1:0"])
}

fn start_server(config: &Path, mode: &str, args: &[&str]) -> (Running, String) {
    let mut server = Running(
        Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .args([mode, config.to_str().unwrap()])
            .args(args)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut startup = String::new();
    BufReader::new(server.0.stderr.take().unwrap())
        .read_line(&mut startup)
        .unwrap();
    assert!(startup.contains("listening on"), "{startup}");
    let addr = startup.split_whitespace().last().unwrap().to_owned();
    (server, addr)
}

fn http(
    address: &str,
    token: Option<&str>,
    origin: Option<&str>,
    message: Value,
) -> (u16, Option<Value>) {
    let mut stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(RESPONSE_TIMEOUT)).unwrap();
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
    let path_query =
        json!({"vault":"alpha","topic":{"kind":"topic","name":"unknown"},"steps":["documents"]});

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
        json!({"jsonrpc":"2.0","id":5,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"graph_orthogonal_guard","arguments":{"vault":"alpha","uid":1,"limit":10}}}),
        json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"graph_get_node","arguments":{"vault":"alpha","uid":1,"subject":1}}}),
        json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"corpus_paths","arguments":path_query}}),
        json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"corpus_topic_context","arguments":{"vault":"alpha","branch":branch,"topic":"unknown"}}}),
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
    assert_eq!(replies.len(), 9);
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-11-25");
    let mcp_traverse: Value =
        serde_json::from_str(replies[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(mcp_traverse["uids"], json!([2]));
    assert_eq!(replies[2]["result"]["isError"], true);
    assert_eq!(replies[3]["result"]["isError"], true);
    let tools = replies[4]["result"]["tools"].as_array().unwrap();
    assert!(
        tools
            .iter()
            .any(|tool| tool["name"] == "corpus_topic_context")
    );
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        let schema = &tool["inputSchema"];
        let props = schema["properties"].as_object().unwrap();
        assert_eq!(schema["additionalProperties"], false, "{name}");
        assert!(props.contains_key("vault"), "{name}");
        assert_eq!(
            props.contains_key("limit"),
            matches!(
                name,
                "corpus_relations"
                    | "corpus_traverse"
                    | "corpus_document_links"
                    | "corpus_entity_relations"
                    | "corpus_paths"
                    | "corpus_topic_context"
                    | "corpus_search"
                    | "corpus_similar"
                    | "corpus_knowledge_path"
                    | "corpus_sequence"
                    | "corpus_select"
                    | "corpus_field_values"
                    | "graph_federated_neighbors"
            ),
            "{name}"
        );
        assert_eq!(
            props.contains_key("subject"),
            name == "corpus_relations",
            "{name}"
        );
        if name == "corpus_paths" {
            assert_eq!(schema["required"], json!(["vault", "topic", "steps"]));
            assert_eq!(props["topic"]["required"], json!(["kind", "name"]));
            assert_eq!(props["steps"]["minItems"], 1);
            assert_eq!(props["steps"]["maxItems"], 4);
            assert_eq!(props["limit"]["minimum"], 1);
            assert_eq!(props["limit"]["maximum"], 100);
        }
        if name == "corpus_topic_context" {
            assert_eq!(schema["required"], json!(["vault", "topic"]));
            assert_eq!(props["topic"]["type"], "string");
            assert_eq!(props["limit"]["maximum"], 100);
        }
        assert_eq!(
            props.contains_key("entity_refs"),
            name == "corpus_import",
            "{name}"
        );
        assert_eq!(
            props.contains_key("include_native"),
            name == "corpus_search",
            "{name}"
        );
        if name == "corpus_knowledge_path" {
            assert_eq!(
                props["limit"],
                json!({"type":"integer","minimum":1,"maximum":20,"default":5})
            );
            assert!(
                schema["required"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("query"))
            );
        }
        if name == "branch_control" {
            let variants = schema["oneOf"].as_array().unwrap();
            assert_eq!(variants.len(), 7);
            for variant in variants {
                let fields = variant["properties"].as_object().unwrap();
                let action = &fields["action"]["const"];
                assert_eq!(fields.contains_key("anchor_uid"), action == "fork");
                assert_eq!(fields.contains_key("keep_last_revs"), action == "prune");
            }
        }
    }
    for reply in &replies[5..7] {
        assert_eq!(reply["result"]["isError"], true);
        assert!(
            reply["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("unknown field")
        );
    }
    let mcp_paths: Value =
        serde_json::from_str(replies[7]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(mcp_paths["revision"].is_number());
    assert_eq!(mcp_paths["paths"], json!([]));
    assert_eq!(mcp_paths["truncated"], false);
    assert_eq!(replies[8]["result"]["isError"], true);
    assert!(
        replies[8]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("unknown branch")
    );
    assert_eq!(
        call(&config, "visitor", "corpus_paths", path_query.clone()),
        mcp_paths
    );

    let (_server, address) = start_http(&config);
    let addr = &address;
    let (_, reply) = http(
        addr,
        Some(TOKEN),
        None,
        json!({
            "jsonrpc":"2.0","id":9,"method":"corpus_paths","params":path_query
        }),
    );
    assert_eq!(reply.unwrap()["result"], mcp_paths);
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
    let promote = json!({"jsonrpc":"2.0","id":11,"method":"graph_update_node",
        "params":{"vault":"alpha","uid":1,"status":"Approved","horizon":17}});
    let (_, reply) = http(addr, Some(TOKEN), None, promote);
    assert!(reply.unwrap()["result"]["revision"].is_number());
    let read = json!({"jsonrpc":"2.0","id":12,"method":"graph_get_node",
        "params":{"vault":"alpha","uid":1}});
    let (_, reply) = http(addr, Some(TOKEN), None, read);
    let node = reply.unwrap()["result"]["node"].clone();
    assert_eq!(
        (node["status"].as_str(), node["horizon"].as_u64()),
        (Some("Approved"), Some(17))
    );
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
    assert!(visible.get("node_uids").is_none());
    let combined_query = json!({"vault":"alpha","query":"esp32","include_native":true});
    let combined = call(&config, "visitor", "corpus_search", combined_query.clone());
    assert_eq!(combined["hits"], visible["hits"]);
    assert_eq!(
        combined["node_uids"],
        json!([visible["hits"][0]["document"]])
    );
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
    assert_eq!(
        combined,
        call(&config, "visitor", "corpus_search", combined_query)
    );
    let native = call(
        &config,
        "staff",
        "graph_put_batch",
        json!({"vault":"alpha","branch":private,"batch":{"nodes":[{
            "kind":"note","original":"esp32 native".as_bytes(),"access_ring":"Secret","scope_id":2
        }],"edges":[]}}),
    );
    let both = call(
        &config,
        "staff",
        "corpus_search",
        json!({"vault":"alpha","branch":private,"query":"ESP32","include_native":true}),
    );
    assert!(
        both["node_uids"]
            .as_array()
            .unwrap()
            .contains(&native["nodes"][0])
    );
    assert_eq!(both["hits"].as_array().unwrap().len(), 2);
    let allowed = call(
        &config,
        "staff",
        "corpus_search",
        json!({"vault":"alpha","branch":private,"query":"ESP32"}),
    );
    assert_eq!(allowed["hits"][0]["key"], "private");
    assert_eq!(allowed["hits"][1]["key"], "public");
}

/// Declares the fake external tool as connector `e5` of vault alpha, with extra arguments.
fn connect_fake(config: &Path, args: &[&str], timeout_secs: u64) {
    let mut settings: Value = serde_json::from_slice(&std::fs::read(config).unwrap()).unwrap();
    settings["connectors"] = json!({"e5":{
        "command": env!("CARGO_BIN_EXE_arco-connector-fake"), "args": args}});
    settings["vaults"]["alpha"]["semantic"] = json!({"connector":"e5","timeout_secs":timeout_secs});
    std::fs::write(config, settings.to_string()).unwrap();
}

fn import_note(config: &Path, key: &str, text: &str) {
    call(
        config,
        "staff",
        "corpus_import",
        json!({"vault":"alpha","document":{"key":key,"title":key,"original":text.as_bytes(),
            "ring":"Public","scope":0,"claims":[],
            "segments":[{"text":text,"location":{"Lines":{"first":1,"last":1}}}]}}),
    );
}

#[test]
fn knowledge_path_requires_configured_encoder_and_bounded_query() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("server.json");
    fixture(&config);
    call(&config, "staff", "vault_mount", json!({"vault":"alpha"}));
    for (query, limit, error) in [
        ("passage", 1, "not configured"),
        (" ", 1, "nonempty"),
        ("passage", 0, "limit"),
        ("passage", 21, "limit"),
    ] {
        assert!(
            call_error(
                &config,
                "visitor",
                "corpus_knowledge_path",
                json!({"vault":"alpha","query":query,"limit":limit})
            )
            .contains(error)
        );
    }
    let q = json!({"vault":"alpha","query":"passage"});
    // The Python worker is gone: its keys stop the service with a word on what to do.
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
    settings["vaults"]["alpha"]["semantic"] = json!({"python":"python","model":"offline"});
    std::fs::write(&config, settings.to_string()).unwrap();
    let error = call_error(&config, "visitor", "corpus_search", q.clone());
    assert!(
        error.contains("semantic.python and semantic.model are no longer supported"),
        "{error}"
    );
    settings["vaults"]["alpha"]["semantic"] = json!({"connector":"e5"});
    std::fs::write(&config, settings.to_string()).unwrap();
    let error = call_error(&config, "visitor", "corpus_search", q.clone());
    assert!(error.contains("unknown connector: e5"), "{error}");
    // A missing program affects only calls that actually need to encode.
    settings["connectors"] = json!({"e5":{"command":"missing/arco-e5"}});
    std::fs::write(&config, settings.to_string()).unwrap();
    assert_eq!(
        call(&config, "visitor", "corpus_search", q.clone())["hits"],
        json!([])
    );
    assert_eq!(
        call(&config, "visitor", "corpus_knowledge_path", q.clone())["hits"],
        json!([])
    );
    import_note(&config, "note", "passage");
    let error = call_error(&config, "visitor", "corpus_knowledge_path", q.clone());
    assert!(
        error.contains("cannot start the semantic encoder connector"),
        "{error}"
    );
    // A tool that answers is checked: protocol, capability, frames, counts and vectors.
    for (mode, expected) in [
        (
            "old-protocol",
            "cannot start the semantic encoder connector",
        ),
        ("no-encode", "cannot start the semantic encoder connector"),
        ("error", "semantic encoder failed"),
        ("garbage", "semantic encoder failed"),
        ("not-unit", "semantic encoder failed"),
        ("short", "semantic encoder failed"),
        ("exit", "semantic encoder failed"),
    ] {
        connect_fake(&config, &["--mode", mode], 30);
        let error = call_error(&config, "visitor", "corpus_knowledge_path", q.clone());
        assert!(error.contains(expected), "{mode}: {error}");
        assert!(!error.contains("tool detail"), "{mode}: {error}");
    }
    let started = std::time::Instant::now();
    connect_fake(&config, &["--mode", "slow"], 1);
    let error = call_error(&config, "visitor", "corpus_knowledge_path", q.clone());
    assert!(error.contains("semantic encoder timed out"), "{error}");
    assert!(started.elapsed() < std::time::Duration::from_secs(4));
    connect_fake(&config, &[], 30);
    let hits = call(&config, "visitor", "corpus_knowledge_path", q)["hits"].clone();
    assert_eq!(hits.as_array().unwrap().len(), 1, "{hits}");
}

#[test]
fn knowledge_path_only_encodes_visible_segments_and_preserves_cited_source() {
    use std::fs;
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("server.json");
    fixture(&config);
    let seen = temp.path().join("seen");
    connect_fake(&config, &["--log", seen.to_str().unwrap()], 30);
    let source = "The archive board chose dry storage.";
    let import = |branch: u64, key: &str, text: &str, ring: &str, scope: u32, claims: Value| {
        call(
            &config,
            "staff",
            "corpus_import",
            json!({"vault":"alpha","branch":branch,"document":{
                "key":key,"title":key,"original":text.as_bytes(),"ring":ring,"scope":scope,
                "segments":[{"text":text,"location":{"Lines":{"first":1,"last":1}}}],"claims":claims
            }}),
        )
    };
    import(
        0,
        "public",
        source,
        "Public",
        0,
        json!([{
            "subject":{"kind":"board","name":"archive board"},"predicate":"chose",
            "object":{"kind":"decision","name":"dry storage"},"segment":0
        }]),
    );
    let q = json!({"vault":"alpha","query":"What happened?","limit":1});
    let before = call(&config, "visitor", "corpus_knowledge_path", q.clone());
    let anchor = &before["hits"][0]["paths"][0]["anchor"];
    assert_eq!(anchor["predicate"], "chose");
    assert_eq!(anchor["sources"][0]["excerpt"], source);
    let private = "Restricted investigation findings.";
    let branch = call(
        &config,
        "staff",
        "branch_control",
        json!({"vault":"alpha","action":"fork",
        "branch":0,"name":"staff","premise":"restricted","policy":{"ring":"Secret","scopes":[2]}}),
    )["branch_id"]
        .as_u64()
        .unwrap();
    import(branch, "secret", private, "Secret", 2, json!([]));
    let mut scoped = q.clone();
    scoped["branch"] = json!(branch);
    call(&config, "staff", "corpus_knowledge_path", scoped);
    let after = call(&config, "visitor", "corpus_knowledge_path", q);
    assert_eq!(before, after);
    // What the tool received: each passage once (then the vault cache), and the private one
    // only in the call of the session that may read it.
    let seen: Vec<Value> = fs::read_to_string(&seen)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let question = json!({"kind":"query","texts":["What happened?"]});
    assert_eq!(
        seen,
        [
            json!({"kind":"passage","texts":[source]}),
            question.clone(),
            json!({"kind":"passage","texts":[private]}),
            question.clone(),
            question,
        ]
    );
}

struct TestSigningKey {
    key: ed25519_dalek::SigningKey,
    public_key: [u8; 32],
}

impl TestSigningKey {
    fn new(seed: u8) -> Self {
        let key = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]);
        Self {
            public_key: key.verifying_key().to_bytes(),
            key,
        }
    }
}

impl rcgen::PublicKeyData for TestSigningKey {
    fn der_bytes(&self) -> &[u8] {
        &self.public_key
    }

    fn algorithm(&self) -> &'static rcgen::SignatureAlgorithm {
        &rcgen::PKCS_ED25519
    }
}

impl rcgen::SigningKey for TestSigningKey {
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, rcgen::Error> {
        use ed25519_dalek::Signer;
        Ok(self.key.sign(message).to_bytes().to_vec())
    }
}

fn test_ca(seed: u8) -> rcgen::CertifiedIssuer<'static, TestSigningKey> {
    let mut params = rcgen::CertificateParams::default();
    params.serial_number = Some(u64::from(seed).into());
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, format!("Arco test CA {seed}"));
    rcgen::CertifiedIssuer::self_signed(params, TestSigningKey::new(seed)).unwrap()
}

fn private_file(path: &Path, bytes: impl AsRef<[u8]>) {
    std::fs::write(path, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
}

fn test_tls_files(root: &Path) -> String {
    use ed25519_dalek::pkcs8::{EncodePrivateKey, spki::der::pem::LineEnding};
    let ca = test_ca(11);
    let server_key = TestSigningKey::new(12);
    let mut params = rcgen::CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap();
    params.serial_number = Some(12_u64.into());
    let server = params.signed_by(&server_key, &ca).unwrap();
    let pem = ca.pem();
    std::fs::write(root.join("peer-ca.pem"), &pem).unwrap();
    std::fs::write(root.join("server.pem"), server.pem()).unwrap();
    let key = server_key.key.to_pkcs8_pem(LineEnding::LF).unwrap();
    private_file(&root.join("server.key"), key.as_bytes());
    pem
}

fn tls_rpc(address: &str, ca: &str, token: &str, message: Value) -> Result<Value, ureq::Error> {
    use ureq::tls::{Certificate, RootCerts, TlsConfig};
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(RESPONSE_TIMEOUT))
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::new_with_certs(&[Certificate::from_pem(
                    ca.as_bytes(),
                )
                .unwrap()]))
                .unversioned_rustls_crypto_provider(rustls_pure::provider().into())
                .build(),
        )
        .build()
        .into();
    let body = message.to_string();
    let mut response = agent
        .post(format!("https://{address}/rpc"))
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {token}"))
        .send(body.as_bytes())?;
    Ok(serde_json::from_str(&response.body_mut().read_to_string()?).unwrap())
}

#[test]
fn federated_neighbors_require_both_authorities_and_keep_pinned_views() {
    federated_roundtrip(false);
}

#[test]
fn direct_https_federation_verifies_identity_and_limits_rpc_access() {
    federated_roundtrip(true);
}

fn federated_roundtrip(use_https: bool) {
    const REMOTE_PUBLIC: &str = "fixture-remote-public-read-token-01234567";
    const REMOTE_RESTRICTED: &str = "fixture-remote-scoped-read-token-01234567";
    const LOCAL_DENIED: &str = "fixture-local-denied-read-token-012345678";
    const LOCAL_ALLOWED: &str = "fixture-local-scoped-read-token-012345678";
    const LOCAL_ONLY: &str = "fixture-local-no-peer-token-012345678901";
    let root = tempfile::tempdir().unwrap();
    let remote_config = root.path().join("remote.json");
    let local_config = root.path().join("local.json");

    let token_hash = |token: &str| blake3::hash(token.as_bytes()).to_hex().to_string();
    let save = |path: &Path, config: &Value| std::fs::write(path, config.to_string()).unwrap();
    let token_file = |name: &str, token: &str| private_file(&root.path().join(name), token);
    token_file("remote-public.token", REMOTE_PUBLIC);
    token_file("remote-scoped.token", REMOTE_RESTRICTED);

    let mut remote_settings = json!({
        "federation":{"authority":"software"},
        "vaults":{"code":{"path":"code","durability":"buffer","create":true}},
        "sessions":{
          "writer":{"vaults":{"code":{"manage":true,"write":true,"context":{"max_ring":"Secret","allowed_scopes":[7]}}}},
          "reader":{"token_hash":token_hash(REMOTE_PUBLIC),"vaults":{"code":{}}},
          "scoped":{"token_hash":token_hash(REMOTE_RESTRICTED),"vaults":{"code":{"context":{"max_ring":"Secret","allowed_scopes":[7]}}}}
        }
    });

    let ca = use_https.then(|| {
        remote_settings["https"] = json!({"bind":"127.0.0.1:0","host":"127.0.0.1","certificate":"server.pem","private_key":"server.key"});
        test_tls_files(root.path())
    });
    save(&remote_config, &remote_settings);
    let remote_main = call(
        &remote_config,
        "writer",
        "graph_put_batch",
        json!({"vault":"code","batch":batch()}),
    );
    let restricted = call(
        &remote_config,
        "writer",
        "branch_control",
        json!({"vault":"code","action":"fork","branch":0,"name":"restricted","premise":"integration fixture","policy":{"ring":"Secret","scopes":[7]}}),
    );
    let remote_private = call(
        &remote_config,
        "writer",
        "graph_put_batch",
        json!({"vault":"code","branch":restricted["branch_id"],"batch":{
          "nodes":[{"kind":"note","original":[90],"access_ring":"Secret","scope_id":7}],"edges":[]
        }}),
    );
    let remote_later = call(
        &remote_config,
        "writer",
        "graph_put_batch",
        json!({"vault":"code","batch":{"nodes":[{"kind":"note","original":[91],"access_ring":"Public","scope_id":0}],"edges":[]}}),
    );
    assert!(remote_later["revision"].as_u64().unwrap() > remote_main["revision"].as_u64().unwrap());
    let (remote, remote_addr) = if use_https {
        start_server(&remote_config, "https", &[])
    } else {
        start_http(&remote_config)
    };
    let peer = if use_https {
        json!({"address":remote_addr,"ca_certificate":"peer-ca.pem"})
    } else {
        json!(remote_addr)
    };

    let mut config = json!({
        "federation":{"authority":"hardware","peers":{"software":peer}},
        "vaults":{"devices":{"path":"devices","durability":"buffer","create":true}},
        "sessions":{
          "writer":{"vaults":{"devices":{"manage":true,"write":true}}},
          "local":{"token_hash":token_hash(LOCAL_ONLY),"vaults":{"devices":{}}},
          "denied":{"token_hash":token_hash(LOCAL_DENIED),"peer_token_files":{"software":"remote-public.token"},"vaults":{"devices":{}}},
          "allowed":{"token_hash":token_hash(LOCAL_ALLOWED),"peer_token_files":{"software":"remote-scoped.token"},"vaults":{"devices":{"context":{"max_ring":"Operational","allowed_scopes":[2]}}}}
        }
    });
    if use_https {
        config["https"] = remote_settings["https"].clone();
    }
    save(&local_config, &config);
    let local_main = call(
        &local_config,
        "writer",
        "graph_put_batch",
        json!({"vault":"devices","batch":batch()}),
    );
    assert_eq!(local_main["nodes"][0], remote_main["nodes"][0]);
    let source = json!({"vault":"devices","branch":0,"revision":local_main["revision"],"uid":local_main["nodes"][0]});
    let secret_target = json!({"authority":"software","vault":"code","branch":restricted["branch_id"],"revision":remote_private["revision"],"uid":remote_private["nodes"][0]});
    let scope_target = json!({"authority":"software","vault":"code","branch":0,"revision":remote_main["revision"],"uid":remote_main["nodes"][0]});
    let missing_target = json!({"authority":"software","vault":"code","branch":0,"revision":remote_main["revision"],"uid":999});
    let uncitable_target = json!({"authority":"software","vault":"code","branch":0,"revision":remote_main["revision"],"uid":remote_main["nodes"][1]});
    config["federation"]["links"] = json!([
        {"source":source,"predicate":"relation","target":secret_target,"ring":"Public"},
        {"source":source,"predicate":"relation","target":scope_target,"ring":"Operational","required_scopes":[2],"citation":{"document":local_main["nodes"][1],"lines":{"first":1,"last":1}}},
        {"source":source,"predicate":"relation","target":missing_target,"ring":"Public"},
        {"source":source,"predicate":"relation","target":uncitable_target,"ring":"Public","citation":{"document":local_main["nodes"][1],"lines":{"first":2,"last":3}}}
    ]);
    save(&local_config, &config);

    // Advance the owner. Remote links stay pinned to the explicitly configured source view.
    let later = call(
        &local_config,
        "writer",
        "graph_put_batch",
        json!({"vault":"devices","batch":{"nodes":[{"kind":"note","original":[80],"access_ring":"Public","scope_id":0}],"edges":[]}}),
    );
    let (_local, local_addr) = if use_https {
        start_server(&local_config, "https", &[])
    } else {
        start_http(&local_config)
    };
    let query = |token, revision: Value| {
        let message = json!({"jsonrpc":"2.0","id":1,"method":"graph_federated_neighbors","params":{
            "vault":"devices","branch":0,"revision":revision,"uid":local_main["nodes"][0],"predicate":"relation"
        }});
        let reply = if let Some(ca) = &ca {
            tls_rpc(&local_addr, ca, token, message).unwrap()
        } else {
            let (status, response) = http(&local_addr, Some(token), None, message);
            assert_eq!(status, 200);
            response.unwrap()
        };
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    };
    let base = query(LOCAL_ONLY, local_main["revision"].clone());
    assert_eq!(base["neighbors"].as_array().unwrap().len(), 1);
    assert_eq!(query(LOCAL_DENIED, local_main["revision"].clone()), base);
    let allowed = query(LOCAL_ALLOWED, local_main["revision"].clone());
    let neighbors = allowed["neighbors"].as_array().unwrap();
    assert_eq!(neighbors.len(), 3);
    assert_eq!(neighbors[0]["target"]["authority"], "hardware");
    assert_eq!(neighbors[1]["target"], secret_target);
    assert_eq!(neighbors[2]["target"], scope_target);
    assert_eq!(
        neighbors[2]["citation"]["document"]["revision"],
        local_main["revision"]
    );
    assert_eq!(
        neighbors[2]["citation"]["lines"],
        json!({"first":1,"last":1})
    );
    let latest = query(LOCAL_ALLOWED, Value::Null);
    assert_eq!(latest["source"]["revision"], later["revision"]);
    assert_eq!(latest["neighbors"].as_array().unwrap().len(), 1);

    let probe_request = |target: Value| json!({"jsonrpc":"2.0","id":1,"method":"graph_federation_probe","params":target});
    let probe = |target| {
        let request = probe_request(target);
        if let Some(ca) = &ca {
            tls_rpc(&remote_addr, ca, REMOTE_PUBLIC, request).unwrap()
        } else {
            http(&remote_addr, Some(REMOTE_PUBLIC), None, request)
                .1
                .unwrap()
        }
    };
    assert_eq!(probe(secret_target)["result"], Value::Null);
    assert_eq!(probe(missing_target)["result"], Value::Null);
    assert_eq!(probe(scope_target.clone())["result"], scope_target);
    if let Some(ca) = &ca {
        let request = probe_request(scope_target);
        let untrusted = test_ca(13).pem();
        assert!(tls_rpc(&remote_addr, &untrusted, REMOTE_PUBLIC, request.clone()).is_err());
        let port = remote_addr.parse::<std::net::SocketAddr>().unwrap().port();
        assert!(
            tls_rpc(
                &format!("localhost:{port}"),
                ca,
                REMOTE_PUBLIC,
                request.clone()
            )
            .is_err()
        );
        let denied = tls_rpc(&remote_addr, ca, LOCAL_DENIED, request);
        assert!(
            matches!(denied, Err(ureq::Error::StatusCode(401))),
            "a denied token must get 401, got {denied:?}"
        );
        let unavailable = tls_rpc(&remote_addr, ca, REMOTE_PUBLIC,
            json!({"jsonrpc":"2.0","id":1,"method":"get_raw_blob","params":{"vault":"code","uid":1}})).unwrap();
        assert_eq!(unavailable["error"]["code"], -32601);
    }

    drop(remote);
    assert_eq!(query(LOCAL_ALLOWED, local_main["revision"].clone()), base);
}

#[test]
fn cognitive_metadata_and_anchored_trials_survive_service_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.json");
    fixture(&config);
    // Each CLI invocation reopens the vault in a new service process.
    let invoke = |method, params| call(&config, "staff", method, params);
    let params = json!({"vault":"alpha","uid":1});
    let anchor = invoke("graph_put_batch", json!({"vault":"alpha","batch":{
        "nodes":[{"kind":"problem","original":[65],"access_ring":"Public","scope_id":0}],"edges":[]}}))["nodes"][0].clone();
    assert_eq!(anchor, 1);
    let before = call(&config, "visitor", "graph_orthogonal_guard", params.clone());
    let historical_on_main = json!({"vault":"alpha","uid":anchor,"branch":0,"revision":3});
    let hidden_revision = call_error(
        &config,
        "visitor",
        "graph_orthogonal_guard",
        historical_on_main.clone(),
    );
    assert!(hidden_revision.contains("revision outside branch history"));
    let trial = invoke(
        "branch_control",
        json!({"vault":"alpha","action":"fork","branch":0,
        "anchor_uid":anchor,"name":"trial","premise":"Try a different route","policy":{"ring":"Secret","scopes":[2]}}),
    );
    assert_eq!(trial["anchor_uid"], anchor);
    let branch = &trial["branch_id"];
    let edge_attrs = b"{\"cost_unit\":\"tokens\"}";
    let write = invoke(
        "graph_put_batch",
        json!({"vault":"alpha","branch":branch,"batch":{
            "nodes":[{"kind":"hypothesis","original":[72],"access_ring":"Secret","scope_id":2,"status":"Inferred","horizon":9}],
            "edges":[{"source":{"Existing":anchor},"target":{"New":0},"predicate":"tests","status":"Inferred","weight_cost":1.5,"confidence":75,"attrs_json":edge_attrs}]
        }}),
    );
    let uid = &write["nodes"][0];
    let node = invoke(
        "graph_get_node",
        json!({"vault":"alpha","branch":branch,"uid":uid}),
    );
    assert_eq!(
        (
            node["node"]["status"].as_str(),
            node["node"]["horizon"].as_u64()
        ),
        (Some("Inferred"), Some(9))
    );
    let edge = invoke(
        "graph_get_edge",
        json!({"vault":"alpha","branch":branch,"source":anchor,"predicate":"tests","target":uid}),
    );
    assert_eq!(
        edge["edge"],
        json!({"status":"Inferred","weight_cost":1.5,"confidence":75,"attrs_json":edge_attrs})
    );
    let motif = invoke(
        "graph_index_motif",
        json!({"vault":"alpha","branch":branch,"vertices":[anchor,uid],"predicates":["tests"]}),
    );
    let motif_query = json!({"vault":"alpha","branch":branch,"pattern":{"Motif":motif["hash"]}});
    let historical = invoke("graph_pattern_intersect", motif_query.clone());
    assert_eq!(historical["uids"], json!([anchor]));
    let promoted = invoke(
        "graph_update_node",
        json!({"vault":"alpha","branch":branch,"uid":uid,"status":"DeadEnd"}),
    );
    assert_eq!(
        invoke(
            "graph_update_node",
            json!({"vault":"alpha","branch":branch,"uid":uid,"status":"DeadEnd"})
        ),
        promoted
    );
    assert_eq!(
        invoke("graph_pattern_intersect", motif_query)["uids"],
        json!([])
    );
    let old_node = invoke(
        "graph_get_node",
        json!({"vault":"alpha","branch":branch,"uid":uid,"revision":historical["revision"]}),
    );
    assert_eq!(old_node, node);
    let dead = invoke(
        "graph_get_node",
        json!({"vault":"alpha","branch":branch,"uid":uid}),
    );
    assert_eq!(dead["node"]["status"], "DeadEnd");
    assert_eq!(dead["node"]["horizon"], 9);
    invoke(
        "branch_control",
        json!({"vault":"alpha","branch":branch,"action":"discard","outcome":"Too expensive"}),
    );
    assert_eq!(
        invoke("graph_orthogonal_guard", params.clone()),
        json!([{
            "name":"trial","premise":"Try a different route","outcome":"Too expensive","state":"Discarded"
        }])
    );
    let active = invoke(
        "graph_orthogonal_guard",
        json!({"vault":"alpha","branch":branch,"uid":anchor,"revision":write["revision"]}),
    );
    assert_eq!(active[0]["state"], "Active");
    assert_eq!(active[0]["outcome"], "");
    assert_eq!(write["revision"], 3);
    assert_eq!(
        invoke("graph_orthogonal_guard", historical_on_main.clone()),
        active
    );
    assert_eq!(
        call_error(
            &config,
            "visitor",
            "graph_orthogonal_guard",
            historical_on_main.clone()
        ),
        hidden_revision
    );
    assert!(
        call_error(
            &config,
            "staff",
            "graph_get_node",
            historical_on_main.clone()
        )
        .contains("revision outside branch history")
    );
    assert_eq!(
        call(&config, "visitor", "graph_orthogonal_guard", params),
        before
    );

    // Once main advances, an unpinned compacted revision stays unavailable,
    // while a pin preserves the anchor and catalog history at the selected cut.
    invoke("graph_put_batch", json!({"vault":"alpha","batch":batch()}));
    invoke(
        "branch_control",
        json!({"vault":"alpha","action":"pin","branch":0,"revision":3}),
    );
    invoke(
        "branch_control",
        json!({"vault":"alpha","action":"prune","branch":0,"keep_last_revs":1,"keep_duration_ms":0}),
    );
    assert_eq!(invoke("graph_orthogonal_guard", historical_on_main), active);
    let compacted = call_error(
        &config,
        "staff",
        "graph_orthogonal_guard",
        json!({"vault":"alpha","uid":anchor,"branch":0,"revision":4}),
    );
    assert!(
        compacted.contains("Error: revision 4 was compacted (window starts at"),
        "{compacted}"
    );
}

#[test]
fn federated_local_neighbors_include_only_active_document_citations() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.json");
    fixture(&config);
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
    settings["federation"] = json!({"authority":"diagrams"});
    std::fs::write(&config, settings.to_string()).unwrap();
    let document = |key: &str| {
        json!({"key":key, "title":key, "ring":"Public", "scope":0,
        "original":[65], "segments":[{"location":{"Page":2},"text":"A feeds B"}],
        "claims":[{"subject":{"kind":"component","name":"A"}, "predicate":"feeds",
                   "object":{"kind":"component","name":"B"},"segment":0}]})
    };
    let first = call(
        &config,
        "staff",
        "corpus_import",
        json!({"vault":"alpha","document":document("a")}),
    );
    let second = call(
        &config,
        "staff",
        "corpus_import",
        json!({"vault":"alpha","document":document("b")}),
    );
    let rows = call(
        &config,
        "visitor",
        "corpus_relations",
        json!({"vault":"alpha"}),
    );
    let edge = &rows["relations"][0];
    let mut request = json!({"vault":"alpha","uid":edge["subject_uid"],"predicate":"feeds","revision":second["revision"]});
    let response = call(
        &config,
        "visitor",
        "graph_federated_neighbors",
        request.clone(),
    );
    let neighbor = &response["neighbors"][0];
    assert_eq!(neighbor["target"]["uid"], edge["object_uid"]);
    assert_eq!(neighbor["sources"].as_array().unwrap().len(), 2);
    assert_eq!(
        neighbor["sources"][0]["document"],
        json!({"authority":"diagrams","vault":"alpha","branch":0,"revision":first["revision"],"uid":first["document"]})
    );
    assert_eq!(neighbor["sources"][0]["location"], json!({"Page":2}));
    let mut details = json!({"vault":"alpha","source":edge["subject_uid"],"predicate":"feeds","target":edge["object_uid"],"revision":second["revision"]});
    let exact = call(&config, "visitor", "graph_get_edge", details.clone());
    assert_eq!(exact["edge"], Value::Null);
    assert_eq!(exact["sources"], edge["sources"]);
    let mut withdrawn = document("a");
    withdrawn["claims"] = json!([]);
    call(
        &config,
        "staff",
        "corpus_import",
        json!({"vault":"alpha","document":withdrawn}),
    );
    assert_eq!(
        call(
            &config,
            "visitor",
            "graph_federated_neighbors",
            request.clone()
        ),
        response
    );
    assert_eq!(
        call(&config, "visitor", "graph_get_edge", details.clone()),
        exact
    );
    details.as_object_mut().unwrap().remove("revision");
    let single = call(&config, "visitor", "graph_get_edge", details.clone());
    assert_eq!(single["sources"].as_array().unwrap().len(), 1);
    assert_eq!(single["sources"][0]["document"], second["document"]);
    request.as_object_mut().unwrap().remove("revision");
    let current = call(&config, "visitor", "graph_federated_neighbors", request);
    assert_eq!(
        current["neighbors"][0]["sources"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        current["neighbors"][0]["sources"][0]["document"]["uid"],
        second["document"]
    );
    let mut withdrawn = document("b");
    withdrawn["claims"] = json!([]);
    call(
        &config,
        "staff",
        "corpus_import",
        json!({"vault":"alpha","document":withdrawn}),
    );
    assert_eq!(
        call(&config, "visitor", "graph_get_edge", details),
        json!({"edge":null})
    );
}

#[test]
fn confirmed_document_endpoints_keep_each_sources_acl_and_history() {
    // Each CLI call reopens the same vault with the named session.
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.json");
    fixture(&path);
    let doc = |key: &str, ring: &str, scope: u32| {
        json!({
            "key":key, "title":key, "original":[65], "ring":ring, "scope":scope,
            "segments":[{"text":"pump feeds tank","location":{"Page":1}}],
            "claims":[{"subject":{"kind":"part","name":"pump"},"predicate":"feeds",
                       "object":{"kind":"part","name":"tank"},"segment":0}]
        })
    };
    let public = doc("drawing", "Public", 0);
    let secret = doc("inspection", "Secret", 2);
    let write = |branch: u64, document: &Value, refs: Value| {
        call(
            &path,
            "staff",
            "corpus_import",
            json!({
                "vault":"alpha","branch":branch,"document":document,"entity_refs":refs
            }),
        )
    };
    write(0, &public, json!([]));
    let rows = call(
        &path,
        "visitor",
        "corpus_relations",
        json!({"vault":"alpha"}),
    );
    let relation = &rows["relations"][0];
    let edge = json!({"vault":"alpha","source":relation["subject_uid"],
                      "predicate":"feeds","target":relation["object_uid"]});
    let refs = json!([{"entity":relation["subject"],"uid":edge["source"]},
                      {"entity":relation["object"],"uid":edge["target"]}]);
    let read = |session: &str, branch: u64, revision: Option<u64>| {
        let mut args = edge.clone();
        args["branch"] = json!(branch);
        args["revision"] = json!(revision);
        call(&path, session, "graph_get_edge", args)
    };
    let public_before = read("visitor", 0, None);
    let fork = call(
        &path,
        "staff",
        "branch_control",
        json!({"vault":"alpha","action":"fork",
            "branch":0,"name":"maintenance","premise":"inspection","policy":{"ring":"Secret","scopes":[2]}}),
    );
    let branch = fork["branch_id"].as_u64().unwrap();
    // A previous import with equal spelling alone keeps its compartment's UIDs.
    let old = write(branch, &secret, json!([]))["revision"]
        .as_u64()
        .unwrap();
    assert_eq!(read("staff", branch, Some(old)), public_before);
    let linked = write(branch, &secret, refs.clone());
    let both_at = linked["revision"].as_u64().unwrap();
    assert!(both_at > old);
    assert_eq!(write(branch, &secret, refs)["written"], false);
    let both = read("staff", branch, None);
    let keys = |row: &Value| {
        row["sources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["key"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&both), ["drawing", "inspection"]);
    assert_eq!(read("visitor", 0, None), public_before);
    let mut invalid = edge.clone();
    invalid["branch"] = json!(branch);
    assert!(call_error(&path, "visitor", "graph_get_edge", invalid).contains("unknown branch"));

    // Ordinary re-extraction of the same key preserves its confirmed endpoints.
    let mut update = secret;
    update["original"] = json!([66]);
    write(branch, &update, json!([]));
    assert_eq!(
        keys(&read("staff", branch, None)),
        ["drawing", "inspection"]
    );
    update["claims"] = json!([]);
    write(branch, &update, json!([]));
    assert_eq!(read("staff", branch, None), public_before);
    assert_eq!(read("visitor", 0, None), public_before);
    assert_eq!(read("staff", branch, Some(both_at)), both);
    assert_eq!(read("staff", branch, Some(old)), public_before);

    // A privileged writer cannot attach a public claim to a secret or mismatched UID.
    let mut crossed = json!({"vault":"alpha","branch":branch,"document":public,
        "entity_refs":[{"entity":relation["subject"],"uid":edge["target"]}]});
    assert!(
        call_error(&path, "staff", "corpus_import", crossed.clone())
            .contains("invalid corpus entity reference")
    );
    let historic = call(
        &path,
        "staff",
        "corpus_relations",
        json!({"vault":"alpha","branch":branch,"revision":old}),
    );
    let private = historic["relations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["sources"][0]["key"] == "inspection")
        .unwrap();
    crossed["entity_refs"][0]["uid"] = private["subject_uid"].clone();
    assert!(
        call_error(&path, "staff", "corpus_import", crossed)
            .contains("invalid corpus entity reference")
    );
    assert_eq!(read("visitor", 0, None), public_before);
}
