#![forbid(unsafe_code)]

mod config;
mod connector;
mod federation;
mod knowledge_path;
mod limits;
mod methods;
mod owner;
mod packer;
mod semantic_encoder;
mod service;
mod transport;

use std::{
    fs,
    io::{Read, Write},
    path::Path,
    time::Duration,
};

use arco_core::CorpusInput;
use arco_doc::{
    Format, ScopeMapping, SyncBinding, export_pack, extract_with_profile, import_pack,
    markdown_document_links, sync_markdown_with_profiles,
};
use arco_proto::{AccessRing, BranchId, ScopeId, Uid};
use serde_json::{Value, json};

use crate::service::{Result, Service, Session};

/// Errors print as their message, the same text a JSON-RPC or MCP caller receives, and exit with 1.
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let command = args
        .next()
        .ok_or("expected cli, stdio, http, https or hash-token")?;
    if command == "hash-token" {
        let mut token = String::new();
        std::io::stdin().take(1025).read_to_string(&mut token)?;
        let token = token.trim_end_matches(['\r', '\n']);
        if !(32..=1024).contains(&token.len()) {
            return Err("token must contain 32–1024 bytes".into());
        }
        println!("{}", blake3::hash(token.as_bytes()));
        return Ok(());
    }
    let config = args.next().ok_or("missing configuration path")?;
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
        "cli" => cli(&service, service.session(&selector)?, args.collect()),
        _ => Err("unknown command".into()),
    }
}

fn no_arguments(mut remaining: impl Iterator<Item = String>) -> Result<()> {
    if remaining.next().is_some() {
        return Err("unexpected arguments".into());
    }
    Ok(())
}

fn print(value: Value) {
    println!("{}", value);
}

fn import_file(service: &Service, session: &Session, args: &[String]) -> Result<()> {
    let [vault, branch, key, path, ring, scope] = args else {
        return Err("import expects VAULT BRANCH KEY FILE RING SCOPE".into());
    };
    let permission = session.permission(vault)?;
    if !permission.write {
        return Err("write permission required".into());
    }
    let path = Path::new(path);
    let format = Format::for_path(path).ok_or("unsupported document format")?;
    let title = path
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or("missing UTF-8 title")?;
    let original = fs::read(path)?;
    let (segments, claims) =
        extract_with_profile(format, title, &original, service.extraction_profile(vault)?)?;
    let document = CorpusInput {
        key: key.clone(),
        title: title.into(),
        original,
        ring: parse_ring(ring)?,
        scope: scope.parse()?,
        segments,
        claims,
    };
    print(service.execute(
        session,
        "corpus_import",
        json!({"vault":vault,"branch":branch.parse::<BranchId>()?,"document":document,"document_format":format}),
    )?);
    Ok(())
}

fn derive(service: &Service, session: &Session, args: &[String]) -> Result<()> {
    let [name, branch, uid, key, filename] = args else {
        return Err("derive expects VAULT BRANCH ORIGINAL_UID KEY FILENAME".into());
    };
    let mounted = service.vault(session, name)?;
    let permission = session.permission(name)?;
    if !permission.write {
        return Err("write permission required".into());
    }
    let branch = branch.parse::<BranchId>()?;
    let view = mounted.vault.snapshot_for(
        branch,
        None,
        &service::session_context(&mounted.vault, permission)?,
    )?;
    let uid = uid.parse::<Uid>()?;
    let source = view.node(uid)?.ok_or("source not found")?;
    let original = view.original(uid)?.ok_or("missing original")?;
    let filename = Path::new(filename);
    let title = filename
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or("missing UTF-8 title")?;
    let format = Format::for_path(filename).ok_or("unsupported document format")?;
    let (segments, claims) =
        extract_with_profile(format, title, &original, service.extraction_profile(name)?)?;
    let links = if format == Format::Markdown {
        markdown_document_links(
            key,
            std::str::from_utf8(&original)?,
            service.document_reference_profile(name)?,
        )
    } else {
        Default::default()
    };
    let (document, written) = mounted.vault.import_document_with_links(
        branch,
        CorpusInput {
            key: key.clone(),
            title: title.into(),
            original,
            ring: source.access_ring,
            scope: source.scope_id,
            segments,
            claims,
        },
        &[],
        links,
    )?;
    print(
        json!({"document":document.uid,"revision":document.revision,"written":written,"claims":document.claims.len(),"segments":document.segments.len()}),
    );
    Ok(())
}

fn parse_ring(ring: &str) -> Result<AccessRing> {
    Ok(match ring {
        "public" => AccessRing::Public,
        "operational" => AccessRing::Operational,
        "coordination" => AccessRing::Coordination,
        "secret" => AccessRing::Secret,
        _ => return Err("unknown access ring".into()),
    })
}

fn local_pack(service: &Service, session: &Session, mode: &str, args: &[String]) -> Result<()> {
    let [name, branch, path, extra] = args else {
        return Err("pack command expects VAULT BRANCH FILE NAMESPACE_OR_MAPPING_FILE".into());
    };
    let permission = session.permission(name)?;
    if !permission.manage {
        return Err("management permission required".into());
    }
    let mounted = service.vault(session, name)?;
    let branch = branch.parse::<BranchId>()?;
    match mode {
        "export" => {
            let bytes = export_pack(
                &mounted.vault,
                branch,
                None,
                &service::session_context(&mounted.vault, permission)?,
                extra,
            )?;
            let path = Path::new(path);
            let directory = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let mut file = tempfile::NamedTempFile::new_in(directory)?;
            file.write_all(&bytes)?;
            file.as_file().sync_all()?;
            file.persist_noclobber(path)?;
            print(json!({"bytes":bytes.len()}));
        }
        "restore" => {
            if !permission.write {
                return Err("write permission required".into());
            }
            let map: ScopeMapping = serde_json::from_slice(&fs::read(extra)?)?;
            let imported = import_pack(
                &mounted.vault,
                branch,
                &service::session_context(&mounted.vault, permission)?,
                &fs::read(path)?,
                &map,
            )?;
            print(serde_json::to_value(imported)?);
        }
        _ => unreachable!("validated pack command"),
    }
    Ok(())
}

fn sync(service: &Service, session: &Session, args: &[String]) -> Result<()> {
    let [name, branch, key, path, state, ring, scope, rest @ ..] = args else {
        return Err("sync expects VAULT BRANCH KEY FILE STATE RING SCOPE [SECONDS]".into());
    };
    let interval = match rest {
        [] => None,
        [seconds] => {
            let seconds: u64 = seconds.parse()?;
            if !(1..=300).contains(&seconds) {
                return Err("sync interval must be 1–300 seconds".into());
            }
            Some(Duration::from_secs(seconds))
        }
        _ => return Err("unexpected sync arguments".into()),
    };
    let branch = branch.parse::<BranchId>()?;
    let scope = scope.parse::<ScopeId>()?;
    let ring = parse_ring(ring)?;
    let permission = session.permission(name)?;
    if !permission.manage || !permission.write {
        return Err("sync requires management and write permission".into());
    }
    let mounted = service.vault(session, name)?;
    let profile = service.extraction_profile(name)?;
    let references = service.document_reference_profile(name)?;
    loop {
        let outcome = sync_markdown_with_profiles(
            &mounted.vault,
            &service::session_context(&mounted.vault, permission)?,
            SyncBinding {
                branch,
                key,
                path: Path::new(path),
                state_path: Path::new(state),
                ring,
                scope,
            },
            profile,
            references,
        )?;
        print(serde_json::to_value(&outcome)?);
        if outcome == arco_doc::SyncOutcome::Conflict {
            return Err("concurrent document edits require reconciliation".into());
        }
        let Some(delay) = interval else { break };
        std::thread::sleep(delay);
    }
    Ok(())
}

fn cli(service: &Service, session: &Session, args: Vec<String>) -> Result<()> {
    let Some((mode, rest)) = args.split_first() else {
        return Err("missing CLI operation".into());
    };
    match (mode.as_str(), rest) {
        ("call", [method, parameters]) => {
            print(service.execute(session, method, serde_json::from_str(parameters)?)?);
            Ok(())
        }
        ("reindex-search", [name]) => {
            if !session.permission(name)?.manage {
                return Err("search backfill requires management permission".into());
            }
            let mounted = service.vault(session, name)?;
            mounted.vault.backfill_search_index()?;
            mounted.vault.flush()?;
            print(json!({"indexed":true}));
            Ok(())
        }
        ("verify", [name]) => {
            // Read every entry of every keyspace; exit 1 if anything failed.
            if !session.permission(name)?.manage {
                return Err("storage verification requires management permission".into());
            }
            let report = service.vault(session, name)?.vault.verify_storage()?;
            let ok = report.ok;
            print(serde_json::to_value(report)?);
            if ok {
                Ok(())
            } else {
                Err("storage verification found damaged entries".into())
            }
        }
        ("import", args) => import_file(service, session, args),
        ("document-links", [vault, branch, revision @ ..]) => {
            let revision = match revision {
                [] => None,
                [value] => Some(value.parse::<arco_proto::RevSeq>()?),
                _ => return Err("document-links expects VAULT BRANCH [REVISION]".into()),
            };
            print(service.execute(session, "corpus_document_links",
                json!({"vault":vault,"branch":branch.parse::<BranchId>()?,"revision":revision,"limit":1000}))?);
            Ok(())
        }
        ("derive", args) => derive(service, session, args),
        ("export" | "restore", args) => local_pack(service, session, mode, args),
        ("sync", args) => sync(service, session, args),
        _ => Err("expected call, import, document-links, derive, export, restore, sync, reindex-search or verify".into()),
    }
}
