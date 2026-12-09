//! arco-e5: turns texts into E5 vectors for arco-graphd, through the connector (protocol 1).
//!
//! Usage: `arco-e5 --model <directory of a Hugging Face E5 model>`
//!
//! The tool only encodes. Which texts it sees, the vector cache, ranking and timeouts belong to
//! arco-graphd. It reads one JSON request per line on stdin and writes one reply per line on
//! stdout; nothing else is written to stdout.
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

mod model;
mod protocol;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn model_directory() -> Result<PathBuf> {
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next(), args.next()) {
        (Some(flag), Some(path), None) if flag == "--model" => Ok(PathBuf::from(path)),
        _ => Err("usage: arco-e5 --model <model directory>".into()),
    }
}

fn main() {
    let stdin = io::stdin().lock();
    let mut stdout = io::stdout().lock();
    // The model loads before the opening reply: a tool that answers is ready to encode.
    let loaded = model_directory().and_then(|root| model::Model::load(&root));
    let mut session = protocol::Session::new(loaded);
    for line in stdin.split(b'\n') {
        let Ok(line) = line else { break };
        let reply = session.answer(&line);
        if stdout
            .write_all(reply.as_bytes())
            .and_then(|()| stdout.write_all(b"\n"))
            .and_then(|()| stdout.flush())
            .is_err()
        {
            break;
        }
    }
}
