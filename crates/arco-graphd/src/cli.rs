//! The `cli` command: one call of the registry (`call`) or one local operation on a vault,
//! for one configured session. Every command prints JSON on stdout.
use arco_proto::{AccessRing, BranchId};
use serde_json::{Value, json};

use crate::service::{Result, Service, Session};

mod derive;
mod import;
mod pack;
mod sync;

fn print(value: Value) {
    println!("{}", value);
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

pub(crate) fn run(service: &Service, session: &Session, args: Vec<String>) -> Result<()> {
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
        ("rebuild", [name, destination]) => {
            // G13: copy every entry into a new database with today's table layout, compare it
            // entry by entry, then verify the copy as a vault. The source is not changed.
            if !session.permission(name)?.manage {
                return Err("rebuilding a vault requires management permission".into());
            }
            let destination = std::path::Path::new(destination);
            let (durability, options) = service.vault_options(name)?;
            let report = service.vault(session, name)?.vault.rebuild_into(destination, &options)?;
            let check = if report.ok {
                Some(arco_core::Vault::open_with_options(destination, durability, options)?.verify_storage()?)
            } else {
                None
            };
            let ok = report.ok && check.as_ref().is_some_and(|check| check.ok);
            print(json!({"rebuild": report, "verify": check, "ok": ok}));
            if ok {
                Ok(())
            } else {
                Err("the rebuilt vault differs from the source: keep the source".into())
            }
        }
        ("import", args) => import::run(service, session, args),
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
        ("derive", args) => derive::run(service, session, args),
        ("export" | "restore", args) => pack::run(service, session, mode, args),
        ("sync", args) => sync::run(service, session, args),
        _ => Err("expected call, import, document-links, derive, export, restore, sync, reindex-search, verify or rebuild".into()),
    }
}
