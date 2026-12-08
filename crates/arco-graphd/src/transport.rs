use std::{
    io::{BufRead, Read, Write},
    net::SocketAddr,
};

use serde::Deserialize;
use serde_json::{Value, json};
use tiny_http::{Header, Method, Response, Server, StatusCode};

use crate::limits::Limits;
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

struct Tool {
    name: &'static str,
    description: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
}

const fn tool(
    name: &'static str,
    description: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
) -> Tool {
    Tool {
        name,
        description,
        required,
        optional,
    }
}

const VIEW: &[&str] = &["branch", "revision"];
const TOOLS: &[Tool] = &[
    tool(
        "vault_mount",
        "Mount an authorized configured vault",
        &[],
        &[],
    ),
    tool("vault_status", "Report vault status", &[], &[]),
    tool(
        "scope_register",
        "Register a named scope for an authorized operator",
        &["name"],
        &[],
    ),
    tool("vault_unmount", "Unmount a configured vault", &[], &[]),
    tool(
        "vault_pack_originals",
        "Pack LZ4 originals with the vault's configured codec now",
        &[],
        &["max"],
    ),
    tool(
        "corpus_purge",
        "Remove a document key for good from every branch, revision and export (management only)",
        &["key"],
        &[],
    ),
    tool(
        "graph_put_batch",
        "Commit a graph batch with cognitive node and edge metadata",
        &["batch"],
        &["branch"],
    ),
    tool(
        "graph_update_node",
        "Update the epistemic status or horizon of a visible node",
        &["uid"],
        &["branch", "status", "horizon"],
    ),
    tool(
        "graph_get_node",
        "Read a visible node and its cognitive metadata",
        &["uid"],
        VIEW,
    ),
    tool(
        "graph_get_edge",
        "Read visible edge properties",
        &["source", "predicate", "target"],
        VIEW,
    ),
    tool(
        "graph_index_motif",
        "Index a visible witness path",
        &["vertices", "predicates"],
        &["branch"],
    ),
    tool(
        "graph_traverse",
        "Traverse by predicate",
        &["uid", "predicate", "hops", "direction"],
        VIEW,
    ),
    tool(
        "graph_pattern_intersect",
        "Evaluate a boolean graph pattern",
        &["pattern"],
        VIEW,
    ),
    tool(
        "graph_orthogonal_guard",
        "Find visible trials for an anchor node",
        &["uid"],
        VIEW,
    ),
    tool(
        "graph_federated_neighbors",
        "List local and authorized remote outgoing neighbors",
        &["uid", "predicate"],
        &["branch", "revision", "limit"],
    ),
    tool(
        "graph_federation_probe",
        "Confirm a visible node at a pinned revision",
        &["authority", "branch", "revision", "uid"],
        &[],
    ),
    tool(
        "get_raw_blob",
        "Return authorized original bytes",
        &["uid"],
        VIEW,
    ),
    tool(
        "branch_control",
        "List, fork, merge, discard, pin, diff or prune branches",
        &["action"],
        &[],
    ),
    tool(
        "corpus_search",
        "Search indexed document passages",
        &["query"],
        &["branch", "revision", "limit", "offset", "include_native"],
    ),
    tool(
        "corpus_knowledge_path",
        "Rank visible passages with local C1 and follow documented relations to their sources",
        &["query"],
        &["branch", "revision", "limit"],
    ),
    tool(
        "corpus_similar",
        "Rank authorized passages by lexical similarity",
        &["query"],
        &["branch", "revision", "limit", "offset"],
    ),
    tool(
        "corpus_traverse",
        "Traverse the extracted graph with source citations",
        &["uid", "hops", "direction"],
        &["branch", "revision", "predicate"],
    ),
    tool(
        "corpus_relations",
        "Query claims with source citations",
        &[],
        &["branch", "revision", "subject", "limit", "offset"],
    ),
    tool(
        "corpus_document_links",
        "Read visible document references with their original line, optionally filtered by source or target key",
        &[],
        &[
            "branch",
            "revision",
            "source_key",
            "target_key",
            "limit",
            "offset",
        ],
    ),
    tool(
        "corpus_entity_relations",
        "Find an entity by kind and name and return its visible documentary relations with sources; truncated says whether more exist",
        &["entity"],
        &[
            "branch",
            "revision",
            "predicate",
            "direction",
            "limit",
            "offset",
        ],
    ),
    tool(
        "corpus_paths",
        "Follow an ordered sequence of outgoing predicates from a named entity; return complete paths with visible sources for each edge",
        &["topic", "steps"],
        &["branch", "revision", "limit", "offset"],
    ),
    tool(
        "corpus_topic_context",
        "From an argomento, follow motiva then produce to documents; return their cited propone and verifica paths. The latter predicate denotes a documented positive outcome.",
        &["topic"],
        &["branch", "revision", "limit"],
    ),
    tool(
        "corpus_import",
        "Replace one document projection; with expected, only if its active version is still that one",
        &["document"],
        &["branch", "entity_refs", "document_format", "expected"],
    ),
    tool(
        "corpus_transaction",
        "Write several documents in one revision, all or none; each may name the active version it expects",
        &["operations"],
        &["branch"],
    ),
    tool(
        "corpus_sequence",
        "Read the visible documents of a sequence with a number above after, in number order",
        &["sequence"],
        &["branch", "revision", "after", "limit"],
    ),
    tool(
        "corpus_document",
        "Read the visible active version of a document key, with its UID, subject and fields",
        &["key"],
        &["branch", "revision"],
    ),
    tool(
        "corpus_select",
        "Entities of a kind described by visible active documents that satisfy a condition on fields and relations, in UID order, a page at a time",
        &["kind"],
        &["where", "fields", "after", "limit", "branch", "revision"],
    ),
    tool(
        "corpus_field_values",
        "The values of a document field with the number of visible entities that have each one, most frequent first",
        &["field"],
        &["kind", "limit", "branch", "revision"],
    ),
];

fn field_schema(field: &str) -> Value {
    match field {
        "uid" | "source" | "target" | "branch" | "revision" | "anchor_uid" | "subject"
        | "limit" | "against_branch" | "against_revision" | "keep_duration_ms" => {
            json!({"type":"integer","minimum":0})
        }
        "keep_last_revs" => json!({"type":"integer","minimum":1}),
        "hops" => json!({"type":"integer","minimum":0,"maximum":32}),
        "offset" => json!({"type":"integer","minimum":0,"default":0,
            "description":"Skip this many results: pass next_offset from the previous page, with the same revision."}),
        "batch" => json!({"type":"object","required":["nodes","edges"], "properties":{
            "nodes":{"type":"array","description":"Each node takes kind, original bytes, access_ring, scope_id, optional status and horizon (0–255)."},
            "edges":{"type":"array","description":"Each edge takes source, predicate, target, optional status, weight_cost, confidence (0–100) and attrs_json (JSON bytes). Endpoints use {New:index} or {Existing:uid}."}
        }}),
        "pattern" | "document" => json!({"type":"object"}),
        "document_format" => {
            json!({"type":"string","enum":["markdown","text","pdf","spreadsheet"]})
        }
        "topic" | "entity" => json!({"type":"object","required":["kind","name"],"properties":{
            "kind":{"type":"string","minLength":1},"name":{"type":"string","minLength":1}
        }}),
        "steps" => {
            json!({"type":"array","minItems":1,"maxItems":4,"items":{"type":"string","minLength":1}})
        }
        "vertices" => json!({"type":"array","items":{"type":"integer","minimum":0}}),
        "predicates" => json!({"type":"array","items":{"type":"string"}}),
        "direction" => json!({"type":"string","enum":["Forward","Reverse","Both"]}),
        "status" => {
            json!({"type":"string","enum":["Extracted","Inferred","Approved","DeadEnd","RolledBack"]})
        }
        "horizon" => json!({"type":"integer","minimum":0,"maximum":255}),
        "include_native" => {
            json!({"type":"boolean","description":"Also return matching native node UIDs in this view."})
        }
        "entity_refs" => {
            json!({"type":"array","items":{"type":"object","required":["entity","uid"],"properties":{
                "entity":{"type":"object","required":["kind","name"],"properties":{"kind":{"type":"string"},"name":{"type":"string"}}},
                "uid":{"type":"integer","minimum":0}
            }}})
        }
        "policy" => json!({"type":"object","required":["ring","scopes"],"properties":{
            "ring":{"enum":["Public","Operational","Coordination","Secret"]},
            "scopes":{"type":"array","items":{"type":"integer","minimum":0,"maximum":u32::MAX}}
        }}),
        "expected" => {
            json!({"description":"The UID of the active version (from corpus_import or corpus_document), or \"absent\" for a key with no active version. On a mismatch nothing is written.",
            "oneOf":[{"type":"integer","minimum":0},{"const":"absent"}]})
        }
        "operations" => {
            json!({"type":"array","minItems":1,"items":{"type":"object","required":["document"],"additionalProperties":false,
            "properties":{"document":field_schema("document"),"document_format":field_schema("document_format"),
                "entity_refs":field_schema("entity_refs"),"expected":field_schema("expected"),
                "sequence":{"type":"string","minLength":1,"maxLength":256,
                    "description":"Number this new document with the next value of this sequence (main branch only). {n} in the key and title becomes the number."}}}})
        }
        "sequence" => json!({"type":"string","minLength":1,"maxLength":256}),
        "kind" => json!({"type":"string","minLength":1,
            "description":"Kind of the entities: those a document names as its subject."}),
        "field" => json!({"type":"string","minLength":1,"maxLength":256}),
        "fields" => json!({"type":"array","items":{"type":"string","minLength":1},
            "description":"Fields to return for each entity; all of them when omitted."}),
        "where" => json!({"type":"object",
            "description":"A condition: {\"all\":[…]}, {\"any\":[…]}, {\"not\":{…}}, {\"field\":name,\"equals\":value} or {\"related\":predicate,\"to\":{kind,name}} (\"from\" for the other direction). Values are text, integers, booleans or null."}),
        "after" => json!({"type":"integer","minimum":0,"default":0,
            "description":"Return numbers above this one: pass next_after from the previous page, with the same revision."}),
        _ => json!({"type":"string"}),
    }
}

fn input_schema(fields: &[&str], optional: &[&str]) -> Value {
    let required = std::iter::once("vault")
        .chain(fields.iter().copied())
        .collect::<Vec<_>>();
    let properties = required
        .iter()
        .chain(optional)
        .map(|name| (name.to_string(), field_schema(name)))
        .collect::<serde_json::Map<_, _>>();
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

fn branch_schema() -> Value {
    let actions: &[(&str, &[&str], &[&str])] = &[
        ("list", &[], &[]),
        (
            "fork",
            &["branch", "name", "premise"],
            &["anchor_uid", "policy"],
        ),
        ("merge", &["branch"], &[]),
        ("discard", &["branch", "outcome"], &[]),
        ("pin", &["branch", "revision"], &[]),
        (
            "diff",
            &["branch", "revision", "against_branch"],
            &["against_revision"],
        ),
        (
            "prune",
            &["branch", "keep_last_revs", "keep_duration_ms"],
            &[],
        ),
    ];
    let variants = actions
        .iter()
        .map(|(action, required, optional)| {
            let fields = std::iter::once("action")
                .chain(required.iter().copied())
                .collect::<Vec<_>>();
            let mut variant = input_schema(&fields, optional);
            variant["properties"]["action"] = json!({"type":"string", "const":action});
            variant
        })
        .collect::<Vec<_>>();
    // Keep the full field list discoverable to MCP clients, and constrain each
    // operation to its own required and optional arguments.
    let fields = actions
        .iter()
        .flat_map(|(_, required, optional)| required.iter().chain(*optional).copied())
        .collect::<Vec<_>>();
    let mut schema = input_schema(&["action"], &fields);
    schema["properties"]["action"] =
        json!({"type":"string","enum":actions.iter().map(|(name,_,_)| name).collect::<Vec<_>>()});
    schema["oneOf"] = Value::Array(variants);
    schema
}

/// Tools that act on the vault as a whole and so take no call context.
const NO_CALL_CONTEXT: &[&str] = &[
    "corpus_purge",
    "vault_mount",
    "vault_unmount",
    "vault_status",
    "vault_pack_originals",
    "graph_federation_probe",
];

fn call_context_schema() -> Value {
    json!({"type":"object","additionalProperties":false,
    "description":"Narrow this call to fewer rings and scopes than the session allows; it can never widen them.",
    "properties":{
        "max_ring":{"enum":["Public","Operational","Coordination","Secret"]},
        "allowed_scopes":{"type":"array","items":{"type":"integer","minimum":0,"maximum":u32::MAX}}
    }})
}

/// The tool list, with the maxima of this service's configured limits.
pub(crate) fn tool_catalog(limits: &Limits) -> Value {
    Value::Array(
        TOOLS
            .iter()
            .map(|tool| {
                let mut schema = input_schema(tool.required, tool.optional);
                match tool.name {
                    "corpus_knowledge_path" => {
                        schema["properties"]["limit"] = json!({"type":"integer","minimum":1,"maximum":limits.knowledge_hits,"default":5});
                    }
                    "branch_control" => schema = branch_schema(),
                    "corpus_sequence" | "corpus_field_values" => {
                        schema["properties"]["limit"] = json!({"type":"integer","minimum":1,
                            "maximum":limits.relations,"default":100});
                    }
                    "corpus_select" => {
                        schema["properties"]["limit"] = json!({"type":"integer","minimum":1,
                            "maximum":limits.relations,"default":100});
                        schema["properties"]["after"] = json!({"type":"integer","minimum":0,
                            "description":"Return entities with a UID above this one: pass next_after from the previous page, with the same revision."});
                    }
                    "corpus_entity_relations" => {
                        schema["properties"]["limit"] = json!({"type":"integer","minimum":1,
                            "maximum":limits.relations,"default":100});
                    }
                    "corpus_paths" | "corpus_topic_context" => {
                        schema["properties"]["limit"] =
                            json!({"type":"integer","minimum":1,"maximum":limits.paths,"default":50});
                        if tool.name == "corpus_topic_context" {
                            schema["properties"]["topic"] = json!({"type":"string","minLength":1});
                        }
                    }
                    "graph_update_node" => {
                        schema["anyOf"] = json!([{"required":["status"]},{"required":["horizon"]}])
                    }
                    "corpus_transaction" => {
                        schema["properties"]["operations"]["maxItems"] =
                            json!(limits.transaction_operations);
                    }
                    "graph_traverse" | "corpus_traverse" => {
                        schema["properties"]["hops"] =
                            json!({"type":"integer","minimum":0,"maximum":limits.traverse_hops});
                    }
                    _ => {}
                }
                if !NO_CALL_CONTEXT.contains(&tool.name) {
                    schema["properties"]["context"] = call_context_schema();
                    if let Some(variants) = schema["oneOf"].as_array_mut() {
                        for variant in variants {
                            variant["properties"]["context"] = call_context_schema();
                        }
                    }
                }
                json!({"name":tool.name,"description":tool.description,"inputSchema":schema})
            })
            .collect(),
    )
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
            "tools/list" => json!({"tools":service.tool_catalog()}),
            "tools/call" => {
                let Some(name) = request.params.get("name").and_then(Value::as_str) else {
                    return Some(error_response(id, -32602, "missing tool name"));
                };
                let arguments = request
                    .params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if !TOOLS.iter().any(|tool| tool.name == name) {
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
        if !TOOLS.iter().any(|tool| tool.name == request.method) {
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
    let limit = service.max_request_bytes();
    loop {
        let mut line = Vec::new();
        if (&mut input).take(limit + 1).read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if line.len() as u64 > limit {
            // Skip the rest of the oversized line and keep serving the session.
            if line.last() != Some(&b'\n') {
                skip_line(&mut input)?;
            }
            serde_json::to_writer(
                &mut output,
                &error_response(Value::Null, -32600, "request exceeds max_request_bytes"),
            )?;
            writeln!(output)?;
            output.flush()?;
            continue;
        }
        if let Some(message) = dispatch(service, session, &line, Some(&mut state), false) {
            serde_json::to_writer(&mut output, &message)?;
            writeln!(output)?;
            output.flush()?;
        }
    }
    Ok(())
}

fn skip_line(input: &mut impl BufRead) -> Result<()> {
    loop {
        let buffer = input.fill_buf()?;
        if buffer.is_empty() {
            return Ok(());
        }
        if let Some(end) = buffer.iter().position(|&byte| byte == b'\n') {
            input.consume(end + 1);
            return Ok(());
        }
        let len = buffer.len();
        input.consume(len);
    }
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
        let limit = service.max_request_bytes();
        if request
            .as_reader()
            .take(limit + 1)
            .read_to_end(&mut data)
            .is_err()
        {
            let _ = request.respond(Response::empty(StatusCode(400)));
            continue;
        }
        if data.len() as u64 > limit {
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
