//! MCP over stdio for one local session: one request per line, oversized lines refused
//! without closing the session.
use std::io::{BufRead, Read, Write};

use serde_json::Value;

use super::{McpState, dispatch, error_response};
use crate::service::{Result, Service, Session};

pub fn serve(service: &Service, session: &Session) -> Result<()> {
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
            tracing::warn!(
                codice = "graph.rifiuto",
                codice_rpc = "-32600",
                "request exceeds max_request_bytes"
            );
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
