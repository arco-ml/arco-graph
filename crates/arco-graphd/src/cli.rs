//! The `cli` command: one call of the registry (`call`) or one local operation on a vault,
//! for one configured session. JSON on stdout, or explicit --umano for knowledge import.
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
        ("restore-backup", [name, id, destination]) => {
            // K8: always into a new folder; the configuration is changed by hand.
            if !session.permission(name)?.manage {
                return Err("restoring a backup requires management permission".into());
            }
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                return Err("a backup is named by its digits, as vault_backup returns it".into());
            }
            let (durability, options) = service.vault_options(name)?;
            let manifest = arco_core::restore_backup(
                &service.backups_folder(name)?.join(id),
                std::path::Path::new(destination),
                durability,
                &options,
            )?;
            print(json!({"restored":true,"taken_unix_millis":manifest.taken_unix_millis}));
            Ok(())
        }
        ("import", args) => import::run(service, session, args),
        // `dichiara-segreto` is the v0.13.0 name, kept until at least v0.15.0 (R-025).
        ("declare-secret" | "dichiara-segreto", []) => {
            // K6: the value comes from stdin, never from the command line; only hashes go out.
            let value = std::io::read_to_string(std::io::stdin())?;
            let value = value.trim_end_matches(['\r', '\n']);
            if value.is_empty() {
                return Err("declare-secret reads the value from standard input".into());
            }
            let hashes: Vec<_> = arco_doc::declare_secret(value)
                .into_iter()
                .map(|secret| json!({"blake3":secret.blake3.to_hex().to_string(),"bytes":secret.bytes}))
                .collect();
            print(json!(hashes));
            Ok(())
        }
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
        ("export-conoscenza", args) => {
            let KnowledgeArgs { name, repo, text, dry_run, operational, human } = knowledge_args(args)?;
            if dry_run || human {
                return Err("--prova and --umano belong to import-conoscenza".into());
            }
            // K3a: the shared knowledge of the vault's project into REPO/conoscenza/arco.
            let permission = session.permission(name)?;
            if !permission.manage {
                return Err("management permission required".into());
            }
            let op = if let Some(op) = operational {
                if op == name { return Err("the operational vault must differ from the shared vault".into()); }
                if !session.permission(op)?.manage {return Err("management permission required on operational vault".into());}
                if service.config.vaults.get(op).ok_or("unknown vault")?.shared_zone {
                    return Err("knowledge alignment belongs in the operational vault".into());
                }
                service.comparison_vault(session,op)?
            } else {None};
            let mounted = service.vault(session, name)?;
            let context = crate::service::session_context(&mounted.vault, permission)?;
            let written = arco_doc::export_knowledge_with_operational(&mounted.vault, &context, std::path::Path::new(repo), text, op.as_ref().map(|v|v.vault()), permission.manage, &service.config.vaults.get(name).ok_or("unknown vault")?.declared_secrets()?)?;
            print(with_english_names(serde_json::to_value(written)?));
            Ok(())
        }
        ("import-conoscenza", args) => {
            let KnowledgeArgs { name, repo, text, dry_run, operational, human } = knowledge_args(args)?;
            if dry_run { return knowledge_probe(service,session,name,repo,text,operational,human); }
            if human && operational.is_none() { return Err("--umano requires --operativo (or --prova)".into()); }
            let operational_name = operational;
            let operational = if let Some(op) = operational {
                if op == name { return Err("the operational vault must differ from the shared vault".into()); }
                if !session.permission(op)?.manage { return Err("management permission required on operational vault".into()); }
                Some(service.vault(session, op)?)
            } else { None };
            // K3c: REPO/conoscenza/arco into an empty vault, through a staging branch.
            let permission = session.permission(name)?;
            if !permission.manage {
                return Err("management permission required".into());
            }
            let mounted = service.vault(session, name)?;
            let context = crate::service::session_context(&mounted.vault, permission)?;
            let by = service
                .config
                .sessions
                .iter()
                .find(|(_, other)| std::ptr::eq(*other, session))
                .map_or("sconosciuta", |(name, _)| name.as_str());
            // K8: no import without a backup of every vault it writes; restore with restore-backup.
            // Each import keeps its own copy; a vault that would be refused is not even copied.
            if operational.is_none() {
                arco_doc::check_import_target(&mounted.vault, &context)?;
            }
            let mut backups = serde_json::Map::new();
            for vault in std::iter::once(name).chain(operational_name) {
                let report = service.execute(session, "vault_backup", json!({"vault":vault,"keep":true}))?;
                backups.insert(vault.to_string(), report["id"].clone());
            }
            if let Some(op) = operational {
                let report = arco_doc::sync_knowledge(&mounted.vault, &context, std::path::Path::new(repo), text, &op.vault, by)?;
                let failed = report.confronto.conflitti > 0 || report.errore.is_some();
                if human { println!("{}\n{}\nbackup: {}", report.testo, report.confronto.human_text(), Value::Object(backups)); }
                else {
                    let mut answer = serde_json::to_value(report)?;
                    answer["backup"] = Value::Object(backups);
                    print(answer);
                }
                if failed { return Err("knowledge synchronization incomplete; inspect report".into()); }
                return Ok(());
            }
            let import = if text { arco_doc::import_knowledge_text } else { arco_doc::import_knowledge };
            let written = import(&mounted.vault, &context, std::path::Path::new(repo), by)?;
            mounted.vault.flush()?;
            let mut answer = serde_json::to_value(written)?;
            answer["backup"] = Value::Object(backups);
            print(answer);
            Ok(())
        }

        ("sync", args) => sync::run(service, session, args),
        _ => Err("expected call, import, document-links, derive, export, export-conoscenza, import-conoscenza, restore, sync, reindex-search, verify, rebuild or declare-secret".into()),
    }
}

fn knowledge_probe(
    service: &Service,
    session: &Session,
    name: &str,
    repo: &str,
    text: bool,
    operational: Option<&str>,
    human: bool,
) -> Result<()> {
    let permission = session.permission(name)?;
    if !permission.manage {
        return Err("management permission required".into());
    }
    let op = if let Some(op) = operational {
        if op == name {
            return Err("the operational vault must differ from the shared vault".into());
        }
        if !session.permission(op)?.manage {
            return Err("management permission required on operational vault".into());
        }
        if service
            .config
            .vaults
            .get(op)
            .ok_or("unknown vault")?
            .shared_zone
        {
            return Err("knowledge alignment belongs in the operational vault".into());
        }
        service.comparison_vault(session, op)?
    } else {
        None
    };
    let operational = op.as_ref().map(|v| v.vault());
    let mounted = service.comparison_vault(session, name)?;
    let comparison = if let Some(mounted) = &mounted {
        let context = crate::service::session_context(mounted.vault(), permission)?;
        arco_doc::compare_knowledge(
            mounted.vault(),
            &context,
            std::path::Path::new(repo),
            text,
            operational,
        )?
    } else {
        arco_doc::compare_knowledge_missing_for(
            std::path::Path::new(repo),
            text,
            operational,
            &permission.context,
        )?
    };
    let conflict = comparison.conflitti > 0 || !comparison.problemi.is_empty();
    if human {
        println!("{}Nessuna scrittura (--prova).", comparison.human_text());
    } else {
        print(serde_json::to_value(comparison)?);
    }
    if conflict {
        Err("knowledge comparison found conflicts; no writes".into())
    } else {
        Ok(())
    }
}

struct KnowledgeArgs<'a> {
    name: &'a str,
    repo: &'a str,
    text: bool,
    dry_run: bool,
    operational: Option<&'a str>,
    human: bool,
}

fn knowledge_args(args: &[String]) -> Result<KnowledgeArgs<'_>> {
    let [name, repo, options @ ..] = args else {
        return Err("knowledge operation expects VAULT REPO [--formato arco|testo] [--operativo VAULT] [--prova] [--umano]".into());
    };
    let mut parsed = KnowledgeArgs {
        name,
        repo,
        text: false,
        dry_run: false,
        operational: None,
        human: false,
    };
    let mut format_seen = false;
    let mut rest = options;
    while let Some((option, tail)) = rest.split_first() {
        match (option.as_str(), tail) {
            ("--umano", _) if !parsed.human => {
                parsed.human = true;
                rest = tail;
            }
            ("--prova", _) if !parsed.dry_run => {
                parsed.dry_run = true;
                rest = tail;
            }
            ("--operativo", [op, more @ ..]) if parsed.operational.is_none() => {
                parsed.operational = Some(op);
                rest = more;
            }
            ("--formato", [format, more @ ..]) if !format_seen => {
                parsed.text = match format.as_str() {
                    "testo" => true,
                    "arco" => false,
                    _ => return Err("--formato expects arco or testo".into()),
                };
                format_seen = true;
                rest = more;
            }
            _ => return Err("unknown, duplicate or incomplete knowledge option".into()),
        }
    }
    Ok(parsed)
}

/// R-025: the export report gains English names next to the v0.13.0 ones, which stay unchanged.
fn with_english_names(mut report: serde_json::Value) -> serde_json::Value {
    let relativized: Option<Vec<_>> = report["percorsi_resi_relativi"].as_array().map(|list| {
        list.iter()
            .map(|item| json!({"key":item["chiave"],"field":item["campo"]}))
            .collect()
    });
    if let Some(relativized) = relativized {
        report["relativized_paths"] = relativized.into();
    }
    report
}
