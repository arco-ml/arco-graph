//! MCP over stdio for one local session: one request per line, oversized lines refused
//! without closing the session. A backup runs aside, so the other requests keep being served:
//! its reply may arrive after those of later requests (JSON-RPC pairs them by `id`).
use std::io::{BufRead, Read, Write};
use std::sync::mpsc;

use serde_json::Value;

use super::{McpState, dispatch, error_response};
use crate::service::{Result, Service, Session};

fn reply(message: &Value) -> Result<()> {
    let mut output = std::io::stdout().lock();
    serde_json::to_writer(&mut output, message)?;
    writeln!(output)?;
    output.flush()?;
    Ok(())
}

fn is_backup(line: &[u8]) -> bool {
    serde_json::from_slice::<Value>(line).is_ok_and(|request| {
        request["method"] == "tools/call" && request["params"]["name"] == "vault_backup"
    })
}

pub fn serve(service: &Service, session: &Session) -> Result<()> {
    std::thread::scope(|scope| {
        // One backup at a time, in the order asked. At the end of the input the queue is
        // closed and the scope waits for the backups already asked.
        let (backups, queue) = mpsc::channel::<Vec<u8>>();
        scope.spawn(move || {
            let mut state = McpState::Ready;
            for line in queue {
                if let Some(message) = dispatch(service, session, &line, Some(&mut state), false)
                    && reply(&message).is_err()
                {
                    break;
                }
            }
        });
        read_requests(service, session, &backups)
    })
}

fn read_requests(
    service: &Service,
    session: &Session,
    backups: &mpsc::Sender<Vec<u8>>,
) -> Result<()> {
    let mut input = std::io::stdin().lock();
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
            tracing::warn!(
                codice = "graph.rifiuto",
                codice_rpc = "-32600",
                "request exceeds max_request_bytes"
            );
            reply(&error_response(
                Value::Null,
                -32600,
                "request exceeds max_request_bytes",
            ))?;
            continue;
        }
        if state == McpState::Ready && is_backup(&line) {
            backups.send(line)?;
            continue;
        }
        if let Some(message) = dispatch(service, session, &line, Some(&mut state), false) {
            reply(&message)?;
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
