//! The `cli` command: one call of the registry (`call`) or one local operation on a vault,
//! for one configured session. JSON on stdout, or explicit --umano for knowledge import.
use arco_doc::{ImportChoice, ImportMode};
use arco_proto::{AccessRing, BranchId};
use serde_json::{Value, json};

use crate::service::{Result, Service, Session};

mod derive;
mod import;
pub(crate) mod layer;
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

/// The parameters of `call`: the JSON itself, or `@path` for a file that holds it, for what
/// does not fit a command line (a purge of many keys).
fn call_parameters(argument: &str) -> Result<Value> {
    let Some(path) = argument.strip_prefix('@') else {
        return Ok(serde_json::from_str(argument)?);
    };
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("parameters file {path}: {error}"))?;
    // Windows PowerShell 5 starts a UTF-8 file with a byte order mark.
    serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(&text))
        .map_err(|error| format!("parameters file {path}: {error}").into())
}

pub(crate) fn run(service: &Service, session: &Session, args: Vec<String>) -> Result<()> {
    let Some((mode, rest)) = args.split_first() else {
        return Err("missing CLI operation".into());
    };
    match (mode.as_str(), rest) {
        ("call", [method, parameters]) => {
            print(service.execute(session, method, call_parameters(parameters)?)?);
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
            let mut answer = json!({"restored":true,"taken_unix_millis":manifest.taken_unix_millis});
            // G7: a backup taken before the subscription has no read-only mark: say so.
            if layer::subscribed(service, name)?.is_some()
                && arco_core::Vault::open_with_options(destination, durability, options)?
                    .layer_copy()?
                    .is_none()
            {
                answer["warning"] = json!(format!(
                    "this backup of {name} was taken before the subscription to its layer: the restored vault does not carry the read-only mark, and under another name it can be written until layer-sync has run on it"
                ));
            }
            print(answer);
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
        // K7: retiring is a delete on main; earlier revisions still read the node and
        // restore-retired brings it back. Management only.
        ("retire-knowledge" | "restore-retired", [name, key]) => {
            let permission = session.permission(name)?;
            if !permission.manage {
                return Err("management permission required".into());
            }
            layer::writable(service, session, name)?;
            let mounted = service.vault(session, name)?;
            let context = crate::service::session_context(&mounted.vault, permission)?;
            // `@code` is how an export names a key that it must not repeat.
            let named = key.starts_with('@').then(|| arco_doc::key_of_locator(&mounted.vault, &context, key)).transpose()?;
            let given = key;
            let key = named.as_ref().unwrap_or(key);
            let view = mounted.vault.snapshot_for(0, None, &context)?;
            // A node by its stable key; a document by its key in the vault or in the folder.
            let uid = match view.node_by_key(key)? {
                Some(uid) => uid,
                None => match view.document_uid(key)? {
                    Some(uid) => uid,
                    None => {
                        let project = key.split_once(':').map_or("", |(project, _)| project);
                        view.document_uid(&arco_doc::local_document_key(project, key))?
                            .ok_or("unknown key")?
                    }
                },
            };
            let revision = if mode == "retire-knowledge" {
                if view.node(uid)?.is_none() {
                    return Err("the node is already retired".into());
                }
                let approved = view.native_snapshot()?.edges.iter().any(|edge| {
                    (edge.source == uid || edge.target == uid)
                        && edge.properties.status == arco_proto::EpistemicStatus::Approved
                });
                if approved {
                    return Err("cannot retire a node with an Approved edge".into());
                }
                mounted.vault.delete_node_on(0, uid)?
            } else {
                if view.retired_node(uid)?.is_none() {
                    return Err("the node is not retired".into());
                }
                mounted.vault.restore_node_on(0, uid)?
            };
            mounted.vault.flush()?;
            // Named by its code, the key is not repeated here either.
            print(json!({"key": given, "revision": revision}));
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
            let KnowledgeArgs { name, repo, text, dry_run, operational, human, mode, takes } = knowledge_args(args)?;
            if dry_run || human || mode.is_some() || !takes.is_empty() {
                return Err("--mode, --take, --prova and --umano belong to import-conoscenza".into());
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
            let written = arco_doc::export_knowledge_with_operational(&mounted.vault, &context, std::path::Path::new(repo), text, op.as_ref().map(|v|v.vault()), permission.manage, &service.config.vaults.get(name).ok_or("unknown vault")?.declared_secrets()?, &layer::left(service, name)?, &layer::finding_rules(service, name)?.unwrap_or_default().names)?;
            print(with_english_names(serde_json::to_value(written)?));
            Ok(())
        }
        ("import-conoscenza", args) => {
            let KnowledgeArgs { name, repo, text, dry_run, operational, human, mode, takes } = knowledge_args(args)?;
            // E-8a9a: without --mode nothing is written.
            let Some(mode) = mode.flatten() else {
                if !takes.is_empty() { return Err("--take needs --mode merge".into()); }
                return knowledge_probe(service,session,name,repo,text,operational,human);
            };
            if dry_run { return Err("--prova is --mode preview: it takes no other mode".into()); }
            if !takes.is_empty() && mode != ImportMode::Merge { return Err("--take needs --mode merge".into()); }
            if mode == ImportMode::Branch && operational.is_none() { return Err("--mode branch requires --operativo".into()); }
            if human && operational.is_none() { return Err("--umano requires --operativo (or --prova)".into()); }
            let operational_name = operational;
            for vault in std::iter::once(name).chain(operational_name) {
                layer::writable(service, session, vault)?;
            }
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
                let choice = ImportChoice { mode, takes };
                let report = arco_doc::sync_knowledge_with(&mounted.vault, &context, std::path::Path::new(repo), text, &op.vault, by, &choice)?;
                let receipt = receipt(service, name, repo, text, &choice, &backups, report.applicato, report.ramo_attesa)?;
                let failed = report.confronto.conflitti > 0 || report.errore.is_some();
                if human { println!("{}\n{}\nbackup: {}\nreceipt: {receipt}", report.testo, report.confronto.human_text(), Value::Object(backups)); }
                else {
                    let mut answer = serde_json::to_value(report)?;
                    answer["backup"] = Value::Object(backups);
                    answer["receipt"] = receipt;
                    print(answer);
                }
                if failed { return Err("knowledge synchronization incomplete; inspect report".into()); }
                return Ok(());
            }
            let import = if text { arco_doc::import_knowledge_text } else { arco_doc::import_knowledge };
            let written = import(&mounted.vault, &context, std::path::Path::new(repo), by)?;
            mounted.vault.flush()?;
            let choice = ImportChoice { mode, takes };
            let receipt = receipt(service, name, repo, text, &choice, &backups, true, None)?;
            let mut answer = serde_json::to_value(written)?;
            answer["receipt"] = receipt;
            answer["backup"] = Value::Object(backups);
            print(answer);
            Ok(())
        }

        // Layers, block G3: the folder only. `layer-publish` (G6) will write it from a copy.
        ("layer-stamp", [repo, layer, publisher, successor @ ..]) if successor.len() <= 1 => {
            let written = arco_doc::stamp_layer(
                std::path::Path::new(repo),
                &arco_doc::LayerStamp {
                    layer: layer.clone(),
                    publisher: publisher.clone(),
                    published_at: crate::log::utc_now().1,
                    successor: successor.first().cloned(),
                    finding: Default::default(),
                    change: None,
                },
            )?;
            print(serde_json::to_value(written)?);
            Ok(())
        }
        ("layer-check", [repo, layer @ ..]) if layer.len() <= 1 => {
            let manifest = arco_doc::check_layer(
                &layer::readable_root(std::path::Path::new(repo)),
                layer.first().map(String::as_str),
            )?;
            print(serde_json::to_value(manifest)?);
            Ok(())
        }
        ("layer-init" | "layer-subscribe" | "layer-show", args) => {
            print(layer::run(service, session, mode, args)?);
            Ok(())
        }
        ("layer-propose", [layer, keys @ ..]) if !keys.is_empty() => {
            print(layer::propose(service, session, layer, keys)?);
            Ok(())
        }
        ("layer-rules", [layer, rest @ ..]) => {
            print(layer::rules(service, session, layer, rest)?);
            Ok(())
        }
        ("layer-unsubscribe", [layer, rest @ ..]) => {
            print(layer::unsubscribe(service, session, layer, rest)?);
            Ok(())
        }
        ("layer-allow", [layer, computer]) => {
            print(layer::allow(service, session, layer, computer)?);
            Ok(())
        }
        ("layer-review", [layer]) => {
            print(layer::review(service, session, layer)?);
            Ok(())
        }
        ("layer-review", [layer, gesture @ ..]) => {
            print(layer::decide(service, session, layer, gesture)?);
            Ok(())
        }
        ("layer-status", [layer]) => {
            print(layer::status(service, session, layer)?);
            Ok(())
        }
        ("layer-publish", [layer]) => {
            print(layer::publish(service, session, layer)?);
            Ok(())
        }
        ("layer-sync", args) => {
            let (answer, done) = layer::sync(service, session, args)?;
            print(answer);
            if done {
                Ok(())
            } else {
                Err("layer-sync refused: see the answer".into())
            }
        }
        ("sync", args) => sync::run(service, session, args),
        _ => Err("expected call, import, document-links, derive, export, export-conoscenza, import-conoscenza, restore, sync, reindex-search, verify, rebuild, declare-secret, retire-knowledge, restore-retired, layer-init, layer-subscribe, layer-show, layer-sync, layer-propose, layer-rules, layer-unsubscribe, layer-allow, layer-review, layer-status, layer-publish, layer-stamp or layer-check".into()),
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
    /// `None`: not given; `Some(None)`: preview.
    mode: Option<Option<ImportMode>>,
    takes: std::collections::BTreeMap<String, bool>,
}

/// E-8a9a: what was imported, how and from where, kept beside the backups.
#[allow(clippy::too_many_arguments)]
fn receipt(
    service: &Service,
    name: &str,
    repo: &str,
    text: bool,
    choice: &ImportChoice,
    backups: &serde_json::Map<String, Value>,
    applied: bool,
    branch: Option<BranchId>,
) -> Result<Value> {
    let folder = if text {
        "conoscenza/testo"
    } else {
        "conoscenza/arco"
    };
    let index = std::fs::read(std::path::Path::new(repo).join(folder).join("indice.json"))?;
    let receipt = json!({
        "mode": format!("{:?}", choice.mode).to_lowercase(),
        "choices": choice.takes.iter()
            .map(|(key, theirs)| (key.clone(), Value::from(if *theirs { "theirs" } else { "ours" })))
            .collect::<serde_json::Map<_, _>>(),
        "source": {"folder": folder, "index_blake3": blake3::hash(&index).to_hex().to_string()},
        "applied": applied,
        "waiting_branch": branch,
        "backup": backups,
    });
    let folder = service
        .backups_folder(name)?
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or("vault has no parent")?
        .join("receipts")
        .join(name);
    std::fs::create_dir_all(&folder)?;
    let id = backups
        .get(name)
        .map(ToString::to_string)
        .unwrap_or_default();
    let id = id.trim_matches('"');
    std::fs::write(folder.join(format!("{id}.json")), receipt.to_string())?;
    Ok(receipt)
}

fn knowledge_args(args: &[String]) -> Result<KnowledgeArgs<'_>> {
    let [name, repo, options @ ..] = args else {
        return Err("knowledge operation expects VAULT REPO [--formato arco|testo] [--operativo VAULT] [--mode preview|ours|theirs|merge|branch] [--take KEY=ours|theirs] [--prova] [--umano]".into());
    };
    let mut parsed = KnowledgeArgs {
        name,
        repo,
        text: false,
        dry_run: false,
        operational: None,
        human: false,
        mode: None,
        takes: Default::default(),
    };
    let mut format_seen = false;
    let mut rest = options;
    while let Some((option, tail)) = rest.split_first() {
        match (option.as_str(), tail) {
            ("--umano", _) if !parsed.human => {
                parsed.human = true;
                rest = tail;
            }
            ("--mode", [mode, more @ ..]) if parsed.mode.is_none() => {
                parsed.mode = Some(match mode.as_str() {
                    "preview" => None,
                    "ours" => Some(ImportMode::Ours),
                    "theirs" => Some(ImportMode::Theirs),
                    "merge" => Some(ImportMode::Merge),
                    "branch" => Some(ImportMode::Branch),
                    _ => return Err("--mode expects preview, ours, theirs, merge or branch".into()),
                });
                rest = more;
            }
            ("--take", [take, more @ ..]) => {
                let (key, side) = take
                    .rsplit_once('=')
                    .ok_or("--take expects KEY=ours|theirs")?;
                let theirs = match side {
                    "ours" => false,
                    "theirs" => true,
                    _ => return Err("--take expects KEY=ours|theirs".into()),
                };
                if parsed.takes.insert(key.to_owned(), theirs).is_some() {
                    return Err("--take names a key twice".into());
                }
                rest = more;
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
