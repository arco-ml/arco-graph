//! Connector to external tools (protocol 1): a program declared in `connectors`, started by
//! arco-graphd, that answers one JSON line per request on stdin and stdout.
//!
//! This module owns only the process and the framing: start, opening handshake, one
//! request at a time with a deadline, and stopping the process. What a request means
//! (for example `encode`) and every check on the answer belong to the caller.
//! The protocol is described in docs/connettore.md.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::Result;

pub(crate) const PROTOCOL: u64 = 1;
/// Upper bound of the opening reply, which carries only the tool's description.
const HELLO_BYTES: usize = 64 * 1024;

/// One entry of `connectors` in the configuration.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConnectorConfig {
    command: PathBuf,
    #[serde(default)]
    args: Vec<String>,
}

impl ConnectorConfig {
    /// A relative command is relative to the configuration file, like vault paths.
    pub(crate) fn resolve(&mut self, root: &Path) -> Result<()> {
        if self.command.as_os_str().is_empty() {
            return Err("a connector requires a command".into());
        }
        self.command = root.join(&self.command);
        Ok(())
    }
}

/// What a tool says about itself when it starts.
#[derive(Debug, Deserialize)]
pub(crate) struct Hello {
    pub(crate) protocol: u64,
    pub(crate) tool: String,
    pub(crate) version: String,
    pub(crate) capabilities: Vec<String>,
    /// Description of the `encode` capability, present when the tool offers it.
    pub(crate) encode: Option<Value>,
}

/// A running tool. Dropping it stops the process.
pub(crate) struct Tool {
    child: Child,
    requests: mpsc::Sender<(Vec<u8>, usize)>,
    replies: mpsc::Receiver<io::Result<Vec<u8>>>,
    pub(crate) hello: Hello,
}

impl Tool {
    /// Starts the program and reads its opening reply before `deadline`.
    pub(crate) fn start(config: &ConnectorConfig, deadline: Instant) -> Result<Self> {
        if !config.command.is_file() {
            return Err(
                format!("connector program not found: {}", config.command.display()).into(),
            );
        }
        let mut child = Command::new(&config.command)
            .args(&config.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start connector program: {e}"))?;
        let input = child.stdin.take().expect("piped stdin");
        let output = BufReader::new(child.stdout.take().expect("piped stdout"));
        let (requests, receive) = mpsc::channel();
        let (send, replies) = mpsc::channel();
        // Both pipes can block. Keep them off the caller's thread so the deadline also
        // covers writing a large request to a tool that has stopped reading.
        thread::Builder::new()
            .name("arco-connector-io".into())
            .spawn(move || pump(input, output, &receive, &send))?;
        let mut tool = Self {
            child,
            requests,
            replies,
            hello: Hello {
                protocol: 0,
                tool: String::new(),
                version: String::new(),
                capabilities: Vec::new(),
                encode: None,
            },
        };
        let reply = tool.request(
            &json!({"hello":{"protocol":PROTOCOL}}),
            HELLO_BYTES,
            deadline,
        )?;
        if let Some(error) = reply.get("error") {
            return Err(format!("connector program failed to start: {}", short(error)).into());
        }
        let hello: Hello = serde_json::from_value(reply)
            .map_err(|_| "connector program did not answer the opening of protocol 1")?;
        if hello.protocol != PROTOCOL {
            return Err(format!(
                "connector speaks protocol {}, expected {PROTOCOL}",
                hello.protocol
            )
            .into());
        }
        tool.hello = hello;
        Ok(tool)
    }

    /// Sends one request and waits for its reply, at most `max_reply` bytes, until `deadline`.
    pub(crate) fn request(
        &self,
        request: &Value,
        max_reply: usize,
        deadline: Instant,
    ) -> Result<Value> {
        let timeout = deadline
            .checked_duration_since(Instant::now())
            .ok_or("local C1 encoder timed out")?;
        self.requests
            .send((serde_json::to_vec(request)?, max_reply))
            .map_err(|_| "connector program stopped")?;
        let line = match self.replies.recv_timeout(timeout) {
            Ok(reply) => reply.map_err(|e| format!("connector program stopped: {e}"))?,
            Err(mpsc::RecvTimeoutError::Timeout) => return Err("local C1 encoder timed out".into()),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("connector program stopped".into());
            }
        };
        Ok(serde_json::from_slice(&line)
            .map_err(|_| "connector program answered with invalid JSON")?)
    }
}

impl Drop for Tool {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Writes each request as one line and reads one line back, never more than the allowed bytes.
fn pump(
    mut input: impl Write,
    mut output: impl BufRead,
    requests: &mpsc::Receiver<(Vec<u8>, usize)>,
    replies: &mpsc::Sender<io::Result<Vec<u8>>>,
) {
    for (bytes, max_reply) in requests {
        let reply = (|| {
            input.write_all(&bytes)?;
            input.write_all(b"\n")?;
            input.flush()?;
            let mut line = Vec::new();
            output
                .by_ref()
                .take(max_reply as u64)
                .read_until(b'\n', &mut line)?;
            if line.last() != Some(&b'\n') {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "incomplete or oversized reply",
                ));
            }
            Ok(line)
        })();
        let failed = reply.is_err();
        if replies.send(reply).is_err() || failed {
            break;
        }
    }
}

/// A tool's error word, bounded: it is not echoed to clients, only to the operator's log.
fn short(value: &Value) -> String {
    let text = value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned);
    text.chars().take(80).collect()
}
