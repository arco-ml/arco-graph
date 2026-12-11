//! Local JSON-RPC over HTTP on a loopback address: Host and Origin checks, bearer tokens,
//! one POST /rpc per request.
use std::io::Read;
use std::net::SocketAddr;

use tiny_http::{Header, Method, Response, Server, StatusCode};

use super::dispatch;
use crate::service::{Result, Service};

pub fn serve(service: &Service, addr: SocketAddr) -> Result<()> {
    if !addr.ip().is_loopback() {
        return Err("HTTP must bind to a loopback address".into());
    }
    let server = Server::http(addr)?;
    let host = server
        .server_addr()
        .to_ip()
        .ok_or("expected TCP listener")?;
    eprintln!("Arco Graph JSON-RPC listening on {host}");
    tracing::info!(codice = "graph.ascolto", indirizzo = %host, "JSON-RPC in ascolto");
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
            refuse(request, 403);
            continue;
        }
        let session = header("Authorization")
            .and_then(|value| value.strip_prefix("Bearer "))
            .and_then(|token| service.authenticate(token));
        let Some(session) = session else {
            refuse(request, 401);
            continue;
        };
        if request.url() != "/rpc" || request.method() != &Method::Post {
            refuse(request, 404);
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
            refuse(request, 400);
            continue;
        }
        if data.len() as u64 > limit {
            refuse(request, 413);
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

/// Answers an HTTP refusal with its status and logs it as a warning.
fn refuse(request: tiny_http::Request, status: u16) {
    tracing::warn!(
        codice = "graph.http-rifiuto",
        stato = status,
        "richiesta HTTP rifiutata"
    );
    let _ = request.respond(Response::empty(StatusCode(status)));
}
