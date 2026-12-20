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
        Err(error) => {
            REASON.with(|reason| *reason.borrow_mut() = Some(log_reason(error.as_ref())));
            match structured(error.as_ref()) {
                Some((code, data)) => json!({"jsonrpc":"2.0","id":id,"error":{
                    "code":code,"message":error.to_string(),"data":data}}),
                None => error_response(id, -32000, &error.to_string()),
            }
        }
    }
}

/// G3: the JSON-RPC code of a document that changed under a write, an `expected` or a guard
/// alike. The message keeps the text of before, so a reader of the text still works.
pub(crate) const DOCUMENT_CHANGED: i32 = -32010;

/// K2: the JSON-RPC code of a write refused by the shared zone of a project, because its ring
/// is above Operational. The message keeps the text, for the readers of the text.
pub(crate) const SHARED_ZONE_RING: i32 = -32011;

/// The code and the data of a refusal that has its own code. A conflict carries the key and the
/// active version the writer found (null when the document is absent or the session does not
/// see it); a shared zone refusal carries the ring it refused.
fn structured(error: &(dyn std::error::Error + 'static)) -> Option<(i32, Value)> {
    match error.downcast_ref::<arco_core::Error>()? {
        arco_core::Error::DocumentChanged { key, active } => Some((
            DOCUMENT_CHANGED,
            json!({"conflict":"document_changed","key":key,"active":active}),
        )),
        arco_core::Error::SharedZoneRing { ring } => Some((
            SHARED_ZONE_RING,
            json!({"refused":"shared_zone","ring":ring}),
        )),
        arco_core::Error::SharedZoneHolds { count, names } => Some((
            SHARED_ZONE_RING,
            json!({"refused":"shared_zone","above":count,"first":names}),
        )),
        arco_core::Error::SelectionChanged {
            key,
            revision,
            entered,
            left,
        } => Some((
            DOCUMENT_CHANGED,
            json!({"conflict":"document_changed","key":key,"active":null,
                "guard":"select","revision":revision,"entered":entered,"left":left}),
        )),
        _ => None,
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

/// Answers one request and logs it: a refusal (a JSON-RPC error or a tool error) as a
/// warning, every request at the detail level. Nothing the caller sent reaches the log: a
/// method or tool outside the registry is written as `sconosciuto`, a request id only when it
/// is a number or a short plain string, and the reason of a refusal is a fixed text (see
/// [`log_reason`]), never the parameters or a value quoted from them.
pub(crate) fn dispatch(
    service: &Service,
    session: &Session,
    bytes: &[u8],
    mcp: Option<&mut McpState>,
    federation_only: bool,
) -> Option<Value> {
    let started = std::time::Instant::now();
    REASON.with(|reason| reason.borrow_mut().take());
    let reply = answer(service, session, bytes, mcp, federation_only);
    let refusal = reply.as_ref().and_then(|reply| {
        if let Some(error) = reply.get("error") {
            return Some(error.get("code").cloned());
        }
        let result = reply.get("result")?;
        (result.get("isError") == Some(&Value::Bool(true))).then_some(None)
    });
    let detail = tracing::enabled!(tracing::Level::DEBUG);
    if refusal.is_some() || detail {
        let request: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
        let method = request.get("method").and_then(Value::as_str);
        let tool = (method == Some("tools/call"))
            .then(|| request.pointer("/params/name").and_then(Value::as_str))
            .flatten();
        let method = known_method(method);
        let tool = tool.map_or("", |name| methods::find(name).map_or(UNKNOWN, |m| m.name));
        let id = log_id(request.get("id"));
        let millis = started.elapsed().as_millis() as u64;
        match refusal {
            Some(code) => {
                // The macros bring their own `Value` into scope: read the reply first.
                let code = code.map(|code| code.to_string()).unwrap_or_default();
                let reason = REASON
                    .with(|reason| reason.borrow_mut().take())
                    .unwrap_or_else(|| "richiesta rifiutata".to_owned());
                tracing::warn!(
                    codice = "graph.rifiuto",
                    metodo = method,
                    strumento = tool,
                    richiesta = %id,
                    codice_rpc = %code,
                    durata_ms = millis,
                    "{reason}"
                )
            }
            None => tracing::debug!(
                codice = "graph.richiesta",
                metodo = method,
                strumento = tool,
                richiesta = %id,
                durata_ms = millis,
                "richiesta servita"
            ),
        }
    }
    reply
}

const UNKNOWN: &str = "sconosciuto";
const MCP_METHODS: [&str; 5] = [
    "initialize",
    "notifications/initialized",
    "ping",
    "tools/list",
    "tools/call",
];

thread_local! {
    /// The log text of the refusal being answered on this thread, set where a call's error
    /// becomes a reply; the fixed refusals of the protocol set it too.
    static REASON: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

fn known_method(method: Option<&str>) -> &'static str {
    let Some(method) = method else {
        return "";
    };
    MCP_METHODS
        .into_iter()
        .find(|known| *known == method)
        .or_else(|| methods::find(method).map(|m| m.name))
        .unwrap_or(UNKNOWN)
}

/// A request id goes to the log only when it cannot carry a token: a number, or a string of
/// at most 24 plain characters (session tokens are 32 bytes or more).
fn log_id(id: Option<&Value>) -> String {
    match id {
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::String(text))
            if text.len() <= 24
                && text
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b)) =>
        {
            text.clone()
        }
        Some(_) => "non-scritto".to_owned(),
        None => String::new(),
    }
}

/// The text of a refusal for the log, without anything the caller sent. Parameters that do
/// not read are one category (serde would quote the value or the field); a document that
/// changed is named without its key; any other text loses what stands between quotes.
pub(crate) fn log_reason(error: &(dyn std::error::Error + 'static)) -> String {
    if error.downcast_ref::<serde_json::Error>().is_some() {
        return "parametri non validi".to_owned();
    }
    if let Some(
        arco_core::Error::DocumentChanged { .. } | arco_core::Error::SelectionChanged { .. },
    ) = error.downcast_ref::<arco_core::Error>()
    {
        return "document changed: active version differs".to_owned();
    }
    let mut text = String::new();
    let mut closing = None;
    for c in error.to_string().chars() {
        match closing {
            Some(end) if c == end => closing = None,
            Some(_) => {}
            None if matches!(c, '"' | '`' | '\'') => {
                closing = Some(c);
                text.push('…');
            }
            None => text.push(c),
        }
    }
    text
}

fn refused(message: &str) -> &str {
    REASON.with(|reason| *reason.borrow_mut() = Some(message.to_owned()));
    message
}

fn answer(
    service: &Service,
    session: &Session,
    bytes: &[u8],
    mcp: Option<&mut McpState>,
    federation_only: bool,
) -> Option<Value> {
    let value: Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(_) => return Some(error_response(Value::Null, -32700, refused("parse error"))),
    };
    let request: Rpc = match serde_json::from_value(value) {
        Ok(request) => request,
        Err(_) => {
            return Some(error_response(
                Value::Null,
                -32600,
                refused("invalid request"),
            ));
        }
    };
    if request.jsonrpc != "2.0"
        || request
            .id
            .as_ref()
            .is_some_and(|id| !(id.is_string() || id.is_number()))
    {
        return Some(error_response(
            Value::Null,
            -32600,
            refused("invalid request"),
        ));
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
        return Some(error_response(id, -32601, refused("method not found")));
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
                    return Some(error_response(
                        id,
                        -32602,
                        refused("missing protocol version"),
                    ));
                }
                *state = McpState::Initializing;
                json!({"protocolVersion":MCP_VERSION,"capabilities":{"tools":{}},"serverInfo":{"name":"arco-graphd","version":env!("CARGO_PKG_VERSION")}})
            }
            "initialize" => {
                return Some(error_response(
                    id,
                    -32600,
                    refused("session already initialized"),
                ));
            }
            _ if *state != McpState::Ready && request.method != "ping" => {
                return Some(error_response(
                    id,
                    -32002,
                    refused("MCP session is not initialized"),
                ));
            }
            "ping" => json!({}),
            "tools/list" => json!({"tools":service.tool_catalog()}),
            "tools/call" => {
                let Some(name) = request.params.get("name").and_then(Value::as_str) else {
                    return Some(error_response(id, -32602, refused("missing tool name")));
                };
                let arguments = request
                    .params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if methods::find(name).is_none() {
                    return Some(error_response(id, -32602, refused("unknown tool")));
                }
                match service.execute(session, name, arguments) {
                    Ok(result) => json!({"content":[{"type":"text","text":result.to_string()}]}),
                    Err(error) => {
                        REASON.with(|reason| {
                            *reason.borrow_mut() = Some(log_reason(error.as_ref()));
                        });
                        let mut result = json!({"content":[{"type":"text","text":error.to_string()}],"isError":true});
                        if let Some((_, data)) = structured(error.as_ref()) {
                            result["structuredContent"] = data;
                        }
                        result
                    }
                }
            }
            _ => return Some(error_response(id, -32601, refused("method not found"))),
        };
        Some(response(id, Ok(result)))
    } else {
        if methods::find(&request.method).is_none() {
            return Some(error_response(id, -32601, refused("method not found")));
        }
        Some(response(
            id,
            service.execute(session, &request.method, request.params),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_zone_refusal_leaves_the_names_out_of_the_log() {
        let error = arco_core::Error::SharedZoneHolds {
            count: 2,
            names: vec!["riservato/uno".into(), "arco-graph:segreto/x".into()],
        };
        let reason = log_reason(&error);
        assert!(
            !reason.contains("riservato") && !reason.contains("segreto"),
            "{reason}"
        );
        assert!(
            reason.contains("holds 2 documents or nodes above Operational"),
            "{reason}"
        );
    }

    #[test]
    fn a_refusal_reason_keeps_no_quoted_text_and_ids_carry_no_token() {
        let error: Box<dyn std::error::Error> = "unknown entity \"alice\" in `team` 'x'".into();
        assert_eq!(log_reason(error.as_ref()), "unknown entity … in … …");
        let serde = serde_json::from_str::<u64>("\"ECHO\"").unwrap_err();
        assert_eq!(log_reason(&serde), "parametri non validi");
        assert_eq!(log_id(Some(&json!(7))), "7");
        assert_eq!(log_id(Some(&json!("req-1"))), "req-1");
        assert_eq!(log_id(Some(&json!("a".repeat(32)))), "non-scritto");
        assert_eq!(log_id(Some(&json!("a b"))), "non-scritto");
        assert_eq!(known_method(Some("tools/list")), "tools/list");
        assert_eq!(known_method(Some("vault_status")), "vault_status");
        assert_eq!(known_method(Some("ECHO")), UNKNOWN);
    }
}
