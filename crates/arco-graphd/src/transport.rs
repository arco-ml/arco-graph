use std::{
    io::{BufRead, Read, Write},
    net::SocketAddr,
};

use serde::Deserialize;
use serde_json::{Value, json};
use tiny_http::{Header, Method, Response, Server, StatusCode};

use crate::service::{Result, Service, Session};

pub(crate) const MAX_INPUT: u64 = 2 * 1024 * 1024;
const MCP_VERSION: &str = "2025-11-25";

#[derive(Deserialize)]
struct Rpc {
    jsonrpc: String,
    method: String,
    id: Option<Value>,
    #[serde(default)]
    params: Value,
}

const TOOLS: &[(&str, &str, &[&str])] = &[
    ("vault_mount", "Mount an authorized configured vault", &[]),
    ("vault_status", "Report vault status", &[]),
    (
        "scope_register",
        "Register a named scope for an authorized operator",
        &["name"],
    ),
    ("vault_unmount", "Unmount a configured vault", &[]),
    (
        "graph_put_batch",
        "Commit a graph batch with cognitive node and edge metadata",
        &["batch"],
    ),
    (
        "graph_update_node",
        "Update the epistemic status or horizon of a visible node",
        &["uid"],
    ),
    (
        "graph_get_node",
        "Read a visible node and its cognitive metadata",
        &["uid"],
    ),
    (
        "graph_get_edge",
        "Read visible edge properties",
        &["source", "predicate", "target"],
    ),
    (
        "graph_index_motif",
        "Index a visible witness path",
        &["vertices", "predicates"],
    ),
    (
        "graph_traverse",
        "Traverse by predicate",
        &["uid", "predicate", "hops", "direction"],
    ),
    (
        "graph_pattern_intersect",
        "Evaluate a boolean graph pattern",
        &["pattern"],
    ),
    (
        "graph_orthogonal_guard",
        "Find visible trials for an anchor node",
        &["uid"],
    ),
    (
        "graph_federated_neighbors",
        "List local and authorized remote outgoing neighbors",
        &["uid", "predicate"],
    ),
    (
        "graph_federation_probe",
        "Confirm a visible node at a pinned revision",
        &["authority", "branch", "revision", "uid"],
    ),
    ("get_raw_blob", "Return authorized original bytes", &["uid"]),
    (
        "branch_control",
        "List, fork, merge, discard, pin, diff or prune branches",
        &["action"],
    ),
    (
        "corpus_search",
        "Search indexed document passages",
        &["query"],
    ),
    (
        "corpus_similar",
        "Rank authorized passages by lexical similarity",
        &["query"],
    ),
    (
        "corpus_traverse",
        "Traverse the extracted graph with source citations",
        &["uid", "hops", "direction"],
    ),
    (
        "corpus_relations",
        "Query claims with source citations",
        &[],
    ),
    (
        "corpus_import",
        "Replace one document projection",
        &["document"],
    ),
];

fn tool_catalog() -> Value {
    Value::Array(TOOLS.iter().map(|(name, description, fields)| {
        let mut required = vec!["vault"];
        required.extend_from_slice(fields);
        let mut properties = serde_json::Map::new();
        for field in &required {
            let schema = match *field {
                "uid" | "source" | "target" | "hops" | "branch" | "revision" => json!({"type":"integer","minimum":0}),
                "batch" => json!({"type":"object","required":["nodes","edges"], "properties":{
                    "nodes":{"type":"array","description":"Each node takes kind, original bytes, access_ring, scope_id, optional status and horizon (0–255)."},
                    "edges":{"type":"array","description":"Each edge takes source, predicate, target, optional status, weight_cost, confidence (0–100) and attrs_json (JSON bytes). Endpoints use {New:index} or {Existing:uid}."}
                }}),
                "pattern" | "document" => json!({"type":"object"}),
                "vertices" => json!({"type":"array","items":{"type":"integer","minimum":0}}),
                "predicates" => json!({"type":"array","items":{"type":"string"}}),
                "direction" => json!({"type":"string","enum":["Forward","Reverse","Both"]}),
                _ => json!({"type":"string"}),
            };
            properties.insert((*field).into(),schema);
        }
        for field in ["branch","revision","limit","subject"] {
            properties.insert(field.into(),json!({"type":"integer","minimum":0}));
        }
        if *name == "corpus_search" {
            properties.insert("include_native".into(), json!({"type":"boolean","description":"Also return matching native node UIDs in this view."}));
        }
        if *name == "graph_update_node" {
            properties.insert("status".into(),json!({"type":"string","enum":["Extracted","Inferred","Approved","DeadEnd","RolledBack"]}));
            properties.insert("horizon".into(),json!({"type":"integer","minimum":0,"maximum":255}));
        }
        if *name == "branch_control" {
            properties.insert("anchor_uid".into(),json!({"type":"integer","minimum":0}));
        }
        json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,"required":required}})
    }).collect())
}

fn response(id: Value, payload: Result<Value>) -> Value {
    match payload {
        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        Err(error) => error_response(id, -32000, &error.to_string()),
    }
}

fn error_response(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

#[derive(PartialEq, Eq)]
pub(crate) enum McpState {
    New,
    Initializing,
    Ready,
}

pub(crate) fn dispatch(
    service: &Service,
    session: &Session,
    bytes: &[u8],
    mcp: Option<&mut McpState>,
    federation_only: bool,
) -> Option<Value> {
    let value: Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(_) => return Some(error_response(Value::Null, -32700, "parse error")),
    };
    let request: Rpc = match serde_json::from_value(value) {
        Ok(request) => request,
        Err(_) => return Some(error_response(Value::Null, -32600, "invalid request")),
    };
    if request.jsonrpc != "2.0"
        || request
            .id
            .as_ref()
            .is_some_and(|id| !(id.is_string() || id.is_number()))
    {
        return Some(error_response(Value::Null, -32600, "invalid request"));
    }
    let Some(id) = request.id else {
        if let Some(state) = mcp
            && request.method == "notifications/initialized"
            && *state == McpState::Initializing
        {
            *state = McpState::Ready;
        }
        return None;
    };
    if federation_only
        && !matches!(
            request.method.as_str(),
            "graph_federation_probe" | "graph_federated_neighbors"
        )
    {
        return Some(error_response(id, -32601, "method not found"));
    }
    if let Some(state) = mcp {
        let result = match request.method.as_str() {
            "initialize" if *state == McpState::New => {
                if request
                    .params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .is_none()
                {
                    return Some(error_response(id, -32602, "missing protocol version"));
                }
                *state = McpState::Initializing;
                json!({"protocolVersion":MCP_VERSION,"capabilities":{"tools":{}},"serverInfo":{"name":"arco-graphd","version":env!("CARGO_PKG_VERSION")}})
            }
            "initialize" => return Some(error_response(id, -32600, "session already initialized")),
            _ if *state != McpState::Ready && request.method != "ping" => {
                return Some(error_response(id, -32002, "MCP session is not initialized"));
            }
            "ping" => json!({}),
            "tools/list" => json!({"tools":tool_catalog()}),
            "tools/call" => {
                let Some(name) = request.params.get("name").and_then(Value::as_str) else {
                    return Some(error_response(id, -32602, "missing tool name"));
                };
                let arguments = request
                    .params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if !TOOLS.iter().any(|(known, _, _)| *known == name) {
                    return Some(error_response(id, -32602, "unknown tool"));
                }
                match service.execute(session, name, arguments) {
                    Ok(result) => json!({"content":[{"type":"text","text":result.to_string()}]}),
                    Err(error) => {
                        json!({"content":[{"type":"text","text":error.to_string()}],"isError":true})
                    }
                }
            }
            _ => return Some(error_response(id, -32601, "method not found")),
        };
        Some(response(id, Ok(result)))
    } else {
        if !TOOLS.iter().any(|(name, _, _)| *name == request.method) {
            return Some(error_response(id, -32601, "method not found"));
        }
        Some(response(
            id,
            service.execute(session, &request.method, request.params),
        ))
    }
}

pub fn stdio(service: &Service, session: &Session) -> Result<()> {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let mut state = McpState::New;
    loop {
        let mut line = Vec::new();
        if (&mut input)
            .take(MAX_INPUT + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            break;
        }
        if line.len() as u64 > MAX_INPUT {
            return Err("stdio input exceeds limit".into());
        }
        if let Some(message) = dispatch(service, session, &line, Some(&mut state), false) {
            serde_json::to_writer(&mut output, &message)?;
            writeln!(output)?;
            output.flush()?;
        }
    }
    Ok(())
}

pub fn http(service: &Service, addr: SocketAddr) -> Result<()> {
    if !addr.ip().is_loopback() {
        return Err("HTTP must bind to a loopback address".into());
    }
    let server = Server::http(addr)?;
    let host = server
        .server_addr()
        .to_ip()
        .ok_or("expected TCP listener")?;
    eprintln!("Arco Graph JSON-RPC listening on {host}");
    let allowed_hosts = [host.to_string(), format!("localhost:{}", host.port())];
    let allowed_origins = allowed_hosts
        .each_ref()
        .map(|name| format!("http://{name}"));
    for mut request in server.incoming_requests() {
        let header = |name: &'static str| {
            request
                .headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str())
        };
        if !header("Host").is_some_and(|value| {
            allowed_hosts
                .iter()
                .any(|host| host.eq_ignore_ascii_case(value))
        }) || header("Origin")
            .is_some_and(|value| !allowed_origins.iter().any(|origin| origin == value))
        {
            let _ = request.respond(Response::empty(StatusCode(403)));
            continue;
        }
        let session = header("Authorization")
            .and_then(|value| value.strip_prefix("Bearer "))
            .and_then(|token| service.authenticate(token));
        let Some(session) = session else {
            let _ = request.respond(Response::empty(StatusCode(401)));
            continue;
        };
        if request.url() != "/rpc" || request.method() != &Method::Post {
            let _ = request.respond(Response::empty(StatusCode(404)));
            continue;
        }
        let mut data = Vec::new();
        if request
            .as_reader()
            .take(MAX_INPUT + 1)
            .read_to_end(&mut data)
            .is_err()
        {
            let _ = request.respond(Response::empty(StatusCode(400)));
            continue;
        }
        if data.len() as u64 > MAX_INPUT {
            let _ = request.respond(Response::empty(StatusCode(413)));
            continue;
        }
        if let Some(result) = dispatch(service, session, &data, None, false) {
            let content = Header::from_bytes("Content-Type", "application/json")
                .map_err(|_| "invalid response content type")?;
            let _ = request
                .respond(Response::from_data(serde_json::to_vec(&result)?).with_header(content));
        } else {
            let _ = request.respond(Response::empty(StatusCode(204)));
        }
    }
    Ok(())
}
