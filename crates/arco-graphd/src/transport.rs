//! JSON-RPC 2.0 and MCP, shared by every transport: parsing a request, the MCP session
//! (initialize, tools/list from the registry, tools/call) and the replies. Each transport in
//! `transport/` only moves bytes and authenticates; it calls [`dispatch`].
use serde::Deserialize;
use serde_json::{Value, json};

use crate::methods;
use crate::service::{Result, Service, Session};

pub(crate) mod http;
pub(crate) mod https;
pub(crate) mod stdio;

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

fn response(id: Value, payload: Result<Value>) -> Value {
    match payload {
        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        Err(error) => error_response(id, -32000, &error.to_string()),
    }
}

pub(crate) fn error_response(id: Value, code: i32, message: &str) -> Value {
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
    if federation_only && !methods::find(&request.method).is_some_and(|method| method.federation) {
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
                if methods::find(name).is_none() {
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
        if methods::find(&request.method).is_none() {
            return Some(error_response(id, -32601, "method not found"));
        }
        Some(response(
            id,
            service.execute(session, &request.method, request.params),
        ))
    }
}
