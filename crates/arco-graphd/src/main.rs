#![forbid(unsafe_code)]
//! arco-graphd: reads the command line and starts a transport or runs a CLI command.

mod cli;
mod config;
mod connector;
mod federation;
mod knowledge_path;
mod limits;
mod log;
mod methods;
mod owner;
mod packer;
mod semantic_encoder;
mod service;
mod transport;

use std::{io::Read, path::Path};

use crate::service::{Result, Service};

/// Errors print as their message, the same text a JSON-RPC or MCP caller receives, and exit with 1.
fn main() -> std::process::ExitCode {
    log::init();
    let command = std::env::args().nth(1).unwrap_or_default();
    tracing::info!(codice = "graph.avvio", comando = %command, "avvio");
    let mut unopened = None;
    match run(&mut unopened) {
        Ok(()) => {
            tracing::info!(codice = "graph.arresto", comando = %command, "arresto");
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Error: {error}");
            if let Some(path) = unopened {
                eprintln!("Cannot open configuration: {path}");
            }
            tracing::error!(
                codice = "graph.errore",
                comando = %command,
                eccezione.tipo = "arco-graphd",
                eccezione.messaggio = %error,
                eccezione.stack = %log::error_chain(&*error),
                "il comando si ferma con un errore"
            );
            std::process::ExitCode::FAILURE
        }
    }
}

const USAGE: &str = "arco-graphd --version\n\
arco-graphd --help\n\
arco-graphd hash-token\n\
arco-graphd cli CONFIG SESSION COMMAND [ARGS...]\n\
arco-graphd stdio CONFIG SESSION\n\
arco-graphd http CONFIG ADDRESS\n\
arco-graphd https CONFIG\n\
";

fn run(unopened: &mut Option<String>) -> Result<()> {
    let mut args = std::env::args().skip(1);
    let command = args
        .next()
        .ok_or("expected cli, stdio, http, https or hash-token")?;
    if command == "--version" {
        no_arguments(args)?;
        println!("arco-graphd {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if command == "--help" {
        no_arguments(args)?;
        print!("{USAGE}");
        return Ok(());
    }
    if command == "hash-token" {
        no_arguments(args)?;
        let mut token = String::new();
        std::io::stdin().take(1025).read_to_string(&mut token)?;
        let token = token.trim_end_matches(['\r', '\n']);
        if !(32..=1024).contains(&token.len()) {
            return Err("token must contain 32–1024 bytes".into());
        }
        println!("{}", blake3::hash(token.as_bytes()));
        return Ok(());
    }
    // Test trigger for the panic line of the log; debug builds only, absent from a release.
    #[cfg(debug_assertions)]
    if command == "prova-panico" {
        panic!("panic di prova (solo nelle build di debug)");
    }
    if !matches!(command.as_str(), "cli" | "stdio" | "http" | "https") {
        return Err(format!("unknown command: {command}").into());
    }
    let config = args.next().ok_or("missing configuration path")?;
    // Named on stderr only: the path stays out of the log fields.
    if let Err(error) = std::fs::File::open(&config) {
        *unopened = Some(config);
        return Err(error.into());
    }
    let service = Service::load(Path::new(&config))?;
    if matches!(command.as_str(), "stdio" | "http" | "https") {
        service.enable_background();
    }
    if command == "https" {
        no_arguments(args)?;
        return transport::https::serve(service);
    }
    let selector = args.next().ok_or("missing session name or HTTP address")?;
    match command.as_str() {
        "stdio" => {
            no_arguments(args)?;
            transport::stdio::serve(&service, service.session(&selector)?)
        }
        "http" => {
            no_arguments(args)?;
            transport::http::serve(&service, selector.parse()?)
        }
        "cli" => cli::run(&service, service.session(&selector)?, args.collect()),
        _ => unreachable!("checked before reading the configuration"),
    }
}

fn no_arguments(mut remaining: impl Iterator<Item = String>) -> Result<()> {
    if remaining.next().is_some() {
        return Err("unexpected arguments".into());
    }
    Ok(())
}
