//! The subscriptions of this computer to distributed layers: `layer-init`, `layer-subscribe`,
//! `layer-show` (block G4, chapters 2 and 4 of the layers contract).
//!
//! The state of a subscription is local to this computer: `layers/<layer>.json` beside the
//! folder of the copy. It is never inside the folder of the layer, which travels.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use arco_doc::{LayerBase, LayerContent, LayerStep};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::service::{Result, Service, Session, session_context};

/// Right of this computer on a layer.
const RIGHTS: [&str; 3] = ["read", "propose", "publish"];

/// What this computer remembers of a layer. Folders are relative to the one that holds
/// `layers/`, when a relative path to them exists.
#[derive(Debug, Serialize, Deserialize)]
struct Subscription {
    layer: String,
    root: String,
    right: String,
    computer: String,
    vault: String,
    notebook: String,
    /// The folder of the copy, as seen from the folder that holds this state: the copy is
    /// known by it under any vault name. Absent in a state written by 0.16.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    directory: Option<String>,
    /// The expected publisher: `None` until the first alignment.
    publisher: Option<String>,
    /// Generation and index of the last state applied or published.
    base: Option<LayerBase>,
    /// Written before a publication replaces the folder, to know it as ours after a stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending: Option<Pending>,
    /// Notes an alignment took out of the copy, so that a later one that brings them back
    /// says they are added.
    #[serde(default)]
    left: BTreeSet<String>,
    /// G8, given to `layer-init`: what goes into the manifest of the first generation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    conditions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    names: Vec<String>,
    /// Given to `layer-rules`: the rules of the next generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rules: Option<NewRules>,
    /// G10, of the publisher: who may propose (`layer-allow`), who proposed without it, and
    /// the notes accepted into the copy whose outcome waits for the next generation.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    allowed: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    ignored: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    accepted: std::collections::BTreeMap<String, BTreeSet<String>>,
    /// Set before `layer-unsubscribe` removes anything: the same command finishes the work.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    leaving: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct NewRules {
    finding: arco_doc::Finding,
    change: arco_doc::RulesChange,
}

#[derive(Debug, Serialize, Deserialize)]
struct Pending {
    generation: u64,
    index: String,
}

/// The keys the layers copied into `vault` have taken out of it.
pub(super) fn left(service: &Service, vault: &str) -> Result<BTreeSet<String>> {
    let layers = holder(service, vault)?.join("layers");
    let mut keys = BTreeSet::new();
    let entries = match std::fs::read_dir(layers) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(keys),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            let found: Subscription = serde_json::from_slice(&std::fs::read(path)?)?;
            if found.vault == vault {
                keys.extend(found.left);
            }
        }
    }
    Ok(keys)
}

/// G7: the copy of a layer is read-only on a computer that does not publish it, so that an
/// alignment never meets a change made here. Alignment and publication do not pass here.
/// The mark in the data decides; the states of this computer cover a copy not marked yet.
pub(crate) fn writable(service: &Service, session: &Session, vault: &str) -> Result<()> {
    let mounted = service.vault(session, vault)?;
    if let Some((layer, notebook)) = mounted.vault.layer_copy()? {
        return Err(read_only(vault, &layer, &notebook, ""));
    }
    match subscribed(service, vault)? {
        Some(found) => Err(read_only(
            vault,
            &found.state.layer,
            &found.state.notebook,
            found.unsure,
        )),
        None => Ok(()),
    }
}

fn read_only(
    vault: &str,
    layer: &str,
    notebook: &str,
    unsure: &str,
) -> Box<dyn std::error::Error + Send + Sync> {
    format!(
        "layer_read_only: {vault} is the copy of the layer {layer} and this computer does not \
         publish it, nothing was written; write in the notebook {notebook}{unsure}"
    )
    .into()
}

/// A subscription that makes `vault` a read-only copy.
pub(crate) struct Copy {
    state: Subscription,
    unsure: &'static str,
    /// The folder is this one for certain: the mark may be written in it.
    certain: bool,
}

impl Copy {
    /// The layer and the notebook to mark in the data, only when the folder is certain: a
    /// mark written in another vault would not go away by itself.
    pub(crate) fn mark(&self) -> Option<(&str, &str)> {
        self.certain
            .then_some((self.state.layer.as_str(), self.state.notebook.as_str()))
    }
}

pub(crate) fn subscribed(service: &Service, vault: &str) -> Result<Option<Copy>> {
    let config = service.config.vaults.get(vault).ok_or("unknown vault")?;
    let mine = real(&config.path)?;
    // The state is beside the folder as configured; a link may lead to the same folder.
    let mut holders = vec![real(holder(service, vault)?)?];
    holders.extend(mine.parent().map(Path::to_path_buf));
    holders.dedup();
    for holder in holders {
        let entries = match std::fs::read_dir(holder.join("layers")) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let found: Subscription =
                serde_json::from_slice(&std::fs::read(&path)?).map_err(|error| {
                    format!("layer_config: a subscription is not readable: {error}")
                })?;
            if found.publishes() {
                continue;
            }
            // By name, because layer-sync writes into the vault of that name; by folder,
            // because another name or another configuration may open the same copy.
            let mut unsure = "";
            let folder = match &found.directory {
                Some(directory) => Some(real(&holder.join(directory))?),
                None => match service.config.vaults.get(&found.vault) {
                    Some(named) => Some(real(&named.path)?),
                    None => None,
                },
            };
            let certain = folder.as_ref() == Some(&mine);
            let copy = certain
                || found.vault == vault
                // Nothing says which folder is the copy: only the notebook is sure.
                || (folder.is_none() && vault != found.notebook);
            if folder.is_none() && found.vault != vault {
                unsure = " (the subscription does not say the folder of the copy: \
                          run layer-sync with the configuration that has its vault)";
            }
            if copy {
                return Ok(Some(Copy {
                    state: found,
                    unsure,
                    certain,
                }));
            }
        }
    }
    Ok(None)
}

/// Brings the mark in the data to what the state says.
fn mark(vault: &arco_core::Vault, state: &Subscription) -> Result<()> {
    let copy = (!state.publishes()).then_some((state.layer.as_str(), state.notebook.as_str()));
    Ok(vault.mark_layer_copy(copy)?)
}

impl Subscription {
    /// The right to publish counts only for the publisher this copy expects.
    fn publishes(&self) -> bool {
        self.right == "publish" && self.publisher.as_deref() == Some(self.computer.as_str())
    }
}

/// Names of layers and computers: they become file names and parts of keys.
fn check_name(what: &str, name: &str) -> Result<()> {
    if arco_core::check_project_name(name).is_err() {
        return Err(format!(
            "layer_config: {what} is lowercase ASCII letters and digits, with - _ or ."
        )
        .into());
    }
    Ok(())
}

fn state_file(service: &Service, vault: &str, layer: &str) -> Result<PathBuf> {
    Ok(holder(service, vault)?
        .join("layers")
        .join(format!("{layer}.json")))
}

/// The folder that holds the folder of a vault.
fn holder<'a>(service: &'a Service, vault: &str) -> Result<&'a Path> {
    let config = service.config.vaults.get(vault).ok_or("unknown vault")?;
    Ok(config.path.parent().ok_or("vault has no parent")?)
}

/// The subscription to `layer` of one of the configured vaults.
fn find(service: &Service, layer: &str) -> Result<Option<Subscription>> {
    for vault in service.config.vaults.keys() {
        let file = state_file(service, vault, layer)?;
        let bytes = match std::fs::read(&file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        let found: Subscription = serde_json::from_slice(&bytes).map_err(|error| {
            format!("layer_config: layers/{layer}.json is not readable: {error}")
        })?;
        if found.vault == *vault {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// The layer that already has `vault` as its copy, if any.
fn layer_of(service: &Service, vault: &str) -> Result<Option<String>> {
    for name in service.config.vaults.keys() {
        let Ok(entries) = std::fs::read_dir(holder(service, name)?.join("layers")) else {
            continue;
        };
        for entry in entries {
            let path = entry?.path();
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            if serde_json::from_slice::<Subscription>(&bytes).is_ok_and(|s| s.vault == vault) {
                return Ok(path.file_stem().map(|s| s.to_string_lossy().into_owned()));
            }
        }
    }
    Ok(None)
}

/// The layer is not here yet and the vault is not the copy of another one.
fn check_free(service: &Service, layer: &str, vault: &str) -> Result<()> {
    if find(service, layer)?.is_some() {
        return Err(format!("already_subscribed: the layer {layer} is already here").into());
    }
    if let Some(other) = layer_of(service, vault)? {
        return Err(
            format!("already_subscribed: this vault is the copy of the layer {other}").into(),
        );
    }
    Ok(())
}

/// Held while a subscription is written: one process at a time, over every folder of states.
/// Taken in the order of the paths, so two processes cannot wait for each other.
fn lock(service: &Service) -> Result<Vec<std::fs::File>> {
    let mut folders = std::collections::BTreeSet::new();
    for vault in service.config.vaults.keys() {
        folders.insert(real(holder(service, vault)?)?.join("layers"));
    }
    folders
        .into_iter()
        .map(|folder| {
            std::fs::create_dir_all(&folder)?;
            let file = std::fs::File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(folder.join(".lock"))?;
            file.lock()?;
            Ok(file)
        })
        .collect()
}

/// The absolute form of `path` with links resolved, also when its last parts do not exist yet.
fn real(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let mut missing = Vec::new();
    let mut at = absolute.as_path();
    loop {
        if let Ok(found) = at.canonicalize() {
            return Ok(missing
                .iter()
                .rev()
                .fold(found, |path, part| path.join(part)));
        }
        missing.push(at.file_name().ok_or("layer_config: unusable path")?);
        at = at.parent().ok_or("layer_config: unusable path")?;
    }
}

/// The folder of a copy as its state records it.
fn directory(holder: &Path, copy: &Path) -> Result<String> {
    let copy = real(copy)?;
    Ok(relative(holder, &copy).unwrap_or_else(|| copy.to_string_lossy().into_owned()))
}

/// `to` as seen from the folder `from`, with `/`; `None` on another drive or share.
fn relative(from: &Path, to: &Path) -> Option<String> {
    let from: Vec<_> = from.components().collect();
    let to: Vec<_> = to.components().collect();
    if from.first() != to.first() {
        return None;
    }
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let parts: Vec<_> = std::iter::repeat_n("..".to_owned(), from.len() - shared)
        .chain(to[shared..].iter().filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        }))
        .collect();
    Some(if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    })
}

struct Request<'a> {
    layer: &'a str,
    root: &'a str,
    right: &'a str,
    computer: &'a str,
    vault: &'a str,
    notebook: &'a str,
    finding: arco_doc::Finding,
}

/// The options of `layer-init` and `layer-subscribe`, each given once, in any order.
fn options<'a>(args: &'a [String], names: &[&str]) -> Result<Vec<&'a str>> {
    let usage = || {
        format!(
            "layer_config: expected LAYER ROOT {}",
            names
                .iter()
                .map(|name| format!("{name} VALUE"))
                .collect::<Vec<_>>()
                .join(" ")
        )
    };
    if args.len() != 2 * names.len() {
        return Err(usage().into());
    }
    names
        .iter()
        .map(|name| {
            args.chunks(2)
                .find(|pair| pair[0] == *name)
                .map(|pair| pair[1].as_str())
                .ok_or_else(|| usage().into())
        })
        .collect()
}

/// `--conditions a,b` and `--names c` of `layer-init`, taken off the other options. Both are
/// optional; a wrong list is refused before anything is written.
fn finding_options(args: &[String]) -> Result<(arco_doc::Finding, Vec<String>)> {
    let mut finding = arco_doc::Finding::default();
    let mut rest = Vec::new();
    for pair in args.chunks(2) {
        let list = match pair[0].as_str() {
            "--conditions" => &mut finding.conditions,
            "--names" => &mut finding.names,
            _ => {
                rest.extend_from_slice(pair);
                continue;
            }
        };
        let option = &pair[0];
        let wrong = |what: &str| format!("layer_config: {option}: {what}, nothing was written");
        let value = pair.get(1).ok_or_else(|| wrong("a list is expected"))?;
        if !list.is_empty() {
            return Err(wrong("given twice").into());
        }
        for name in value.split(',') {
            let allowed = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.');
            if name.is_empty() || !name.chars().all(allowed) {
                return Err(wrong("field names are lower case letters, digits, _ - and .").into());
            }
            if list.iter().any(|other| other == name) {
                return Err(wrong("a field is named twice").into());
            }
            list.push(name.to_owned());
        }
    }
    Ok((finding, rest))
}

/// Every subscription of the configured vaults, with the folder that holds it.
fn subscriptions(service: &Service) -> Result<Vec<(std::path::PathBuf, Subscription)>> {
    let mut holders = BTreeSet::new();
    for name in service.config.vaults.keys() {
        holders.insert(holder(service, name)?.to_path_buf());
    }
    let mut all = Vec::new();
    for holder in holders {
        let entries = match std::fs::read_dir(holder.join("layers")) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let found = serde_json::from_slice(&std::fs::read(&path)?).map_err(|error| {
                format!("layer_config: a subscription is not readable: {error}")
            })?;
            all.push((holder.clone(), found));
        }
    }
    Ok(all)
}

/// Whether `vault` is the copy or the notebook of a layer, and if it is the copy of a layer
/// that another computer publishes, the name of who publishes it.
pub(crate) fn layer_role(service: &Service, vault: &str) -> Result<Option<Option<String>>> {
    let mut layer = None;
    for (_, found) in subscriptions(service)? {
        if found.vault == vault && !found.publishes() {
            return Ok(Some(Some(
                found.publisher.unwrap_or_else(|| "unknown".to_owned()),
            )));
        }
        if found.vault == vault || found.notebook == vault {
            layer = Some(None);
        }
    }
    Ok(layer)
}

/// The rules of findings for `vault`, the copy or the notebook of a layer; `None` for any
/// other vault. They are those of the manifest of the folder, or, before the first
/// generation, those given to `layer-init`.
pub(crate) fn finding_rules(service: &Service, vault: &str) -> Result<Option<arco_doc::Finding>> {
    let mut rules: Option<arco_doc::Finding> = None;
    for (holder, found) in subscriptions(service)? {
        if found.vault != vault && found.notebook != vault {
            continue;
        }
        let manifest = readable_root(&holder.join(&found.root)).join("conoscenza/layer.json");
        let finding = match std::fs::read(&manifest) {
            Ok(bytes) => {
                serde_json::from_slice::<arco_doc::LayerManifest>(&bytes)
                    .map_err(|error| format!("manifest_mismatch: {error}"))?
                    .finding
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => arco_doc::Finding {
                conditions: found.conditions,
                names: found.names,
            },
            Err(error) => return Err(error.into()),
        };
        // A layer that declares nothing changes nothing in who writes in it.
        if finding.conditions.is_empty() && finding.names.is_empty() {
            continue;
        }
        // A notebook of two layers follows the rules of both.
        let all = rules.get_or_insert_default();
        for name in finding.conditions {
            if !all.conditions.contains(&name) {
                all.conditions.push(name);
            }
        }
        all.names.extend(finding.names);
    }
    Ok(rules)
}

pub(super) fn run(
    service: &Service,
    session: &Session,
    mode: &str,
    args: &[String],
) -> Result<Value> {
    match (mode, args) {
        ("layer-show", [layer]) => {
            check_name("a layer", layer)?;
            let found = find(service, layer)?.ok_or_else(|| {
                format!("not_subscribed: the layer {layer} is not in the local configuration")
            })?;
            session.permission(&found.vault)?;
            let mut shown = serde_json::to_value(&found)?;
            // The stored files are for reseeding: the answer gives the two numbers.
            if let Some(base) = &found.base {
                shown["base"] = json!({"generation": base.generation, "index": base.index});
            }
            // Said only when there is something to say: the answer of before stays as it was.
            if !found.allowed.is_empty() {
                shown["allowed"] = json!(found.allowed);
            }
            if !found.ignored.is_empty() {
                shown["ignored"] = json!(found.ignored);
            }
            Ok(shown)
        }
        ("layer-init", [layer, root, rest @ ..]) => {
            let (finding, rest) = finding_options(rest)?;
            let given = options(&rest, &["--vault", "--notebook", "--computer"])
                .map_err(|error| format!("{error} [--conditions A,B] [--names C]"))?;
            subscribe(
                service,
                session,
                Request {
                    layer,
                    root,
                    right: "publish",
                    vault: given[0],
                    notebook: given[1],
                    computer: given[2],
                    finding,
                },
                true,
            )
        }
        ("layer-subscribe", [layer, root, rest @ ..]) => {
            let given = options(rest, &["--right", "--vault", "--notebook", "--computer"])?;
            subscribe(
                service,
                session,
                Request {
                    layer,
                    root,
                    right: given[0],
                    vault: given[1],
                    notebook: given[2],
                    computer: given[3],
                    finding: Default::default(),
                },
                false,
            )
        }
        _ => Err(
            "layer_config: expected layer-show LAYER, layer-sync LAYER, layer-init or layer-subscribe"
                .into(),
        ),
    }
}

/// Records a subscription. `new` is the layer that this computer creates: it is its publisher
/// and its folder has no manifest yet. Every check comes before the first write.
fn subscribe(service: &Service, session: &Session, request: Request, new: bool) -> Result<Value> {
    let Request {
        layer,
        root,
        right,
        computer,
        vault,
        notebook,
        finding,
    } = request;
    check_name("a layer", layer)?;
    check_name("a computer", computer)?;
    if !RIGHTS.contains(&right) {
        return Err("layer_config: the right is read, propose or publish".into());
    }
    for name in [vault, notebook] {
        if !session.permission(name)?.manage {
            return Err("management permission required".into());
        }
    }
    let copy = service.config.vaults.get(vault).ok_or("unknown vault")?;
    if !copy.shared_zone {
        return Err("layer_config: the copy of a layer is a vault with shared_zone".into());
    }
    if vault == notebook
        || service
            .config
            .vaults
            .get(notebook)
            .ok_or("unknown vault")?
            .shared_zone
    {
        return Err("layer_config: the notebook is another vault, without shared_zone".into());
    }
    check_free(service, layer, vault)?;
    if !Path::new(root).is_dir() {
        return Err("layer_config: the folder of the layer does not exist".into());
    }
    let folder = real(Path::new(root))?;
    let state = state_file(service, vault, layer)?;
    // The state and the copy belong to this computer: neither may travel with the layer.
    for local in [&copy.path, &state] {
        if real(local)?.starts_with(&folder) {
            return Err(
                "layer_config: the copy and its state cannot be inside the folder of the layer"
                    .into(),
            );
        }
    }
    if new
        && readable_root(&folder)
            .join("conoscenza/layer.json")
            .exists()
    {
        return Err("layer_config: this folder already holds a layer: use layer-subscribe".into());
    }
    let mounted = service.vault(session, vault)?;
    if !new {
        let context = session_context(&mounted.vault, session.permission(vault)?)?;
        arco_doc::check_import_target(&mounted.vault, &context).map_err(|error| {
            format!("layer_config: a new subscription needs an empty copy: {error}")
        })?;
    }
    service.vault(session, notebook)?;

    let holder = real(holder(service, vault)?)?;
    let subscription = Subscription {
        left: BTreeSet::new(),
        layer: layer.to_owned(),
        root: match relative(&holder, &folder) {
            Some(path) => path,
            None => std::path::absolute(root)?.to_string_lossy().into_owned(),
        },
        right: right.to_owned(),
        computer: computer.to_owned(),
        vault: vault.to_owned(),
        notebook: notebook.to_owned(),
        directory: Some(directory(&holder, &copy.path)?),
        publisher: new.then(|| computer.to_owned()),
        base: None,
        pending: None,
        conditions: finding.conditions,
        names: finding.names,
        rules: None,
        allowed: BTreeSet::new(),
        ignored: BTreeSet::new(),
        accepted: Default::default(),
        leaving: false,
    };
    // Another process may have subscribed while the checks ran: asked again, alone.
    let _locks = lock(service)?;
    check_free(service, layer, vault)?;
    std::fs::create_dir_all(state.parent().ok_or("vault has no parent")?)?;
    let mut file = std::fs::File::create_new(&state)?;
    std::io::Write::write_all(&mut file, &serde_json::to_vec_pretty(&subscription)?)?;
    file.sync_all()?;
    mark(&mounted.vault, &subscription)?;
    Ok(json!(subscription))
}

/// The codes of chapter 12 that a refused alignment answers with.
const REFUSALS: [&str; 10] = [
    "not_subscribed",
    "manifest_missing",
    "format_unsupported",
    "layer_mismatch",
    "manifest_mismatch",
    "publisher_changed",
    "layer_stale",
    "layer_fork",
    "layer_config",
    "vault_busy",
];

/// Where the copy waits to be deleted, beside its folder: the rename is one step, and it
/// fails while another process holds the vault.
const LEAVING: &str = ".layer-leaving";

/// `layer-unsubscribe LAYER [--confirm MARK]`: without the mark it only says what would go.
/// The copy of the layer, the backups and the receipts its alignments left and the local state
/// are removed; the notebook and the folder of the layer are not touched.
pub(super) fn unsubscribe(
    service: &Service,
    session: &Session,
    layer: &str,
    args: &[String],
) -> Result<Value> {
    let confirm = match args {
        [] => None,
        [option, mark] if option == "--confirm" => Some(mark.as_str()),
        _ => {
            return Err(
                "layer_config: expected layer-unsubscribe LAYER [--confirm MARK], \
                        nothing was removed"
                    .into(),
            );
        }
    };
    check_name("a layer", layer)?;
    let _locks = lock(service)?;
    let Some(mut found) = find(service, layer)? else {
        return Ok(json!({"layer":layer,"outcome":"not_subscribed"}));
    };
    let vault = found.vault.clone();
    let permission = session.permission(&vault)?;
    if !permission.manage {
        return Err("management permission required".into());
    }
    if found.publishes() {
        return Err(format!(
            "layer_publisher: {} publishes the layer {layer}: the copy is where it is written, \
             nothing was removed",
            found.computer
        )
        .into());
    }
    let config = service.config.vaults.get(&vault).ok_or("unknown vault")?;
    let holder = holder(service, &vault)?.to_path_buf();
    let copy = real(&config.path)?;
    // Only the folder the subscription names is removed, and only when no other vault is
    // inside it: a configuration that changed since may give the name to another folder.
    let recorded = found.directory.as_ref().map(|d| real(&holder.join(d)));
    if recorded.transpose()?.as_ref() != Some(&copy) {
        return Err(format!(
            "layer_config: {vault} is not the folder this subscription copies into (run \
             layer-sync with the configuration that has it), nothing was removed"
        )
        .into());
    }
    for (name, other) in &service.config.vaults {
        let path = real(&other.path)?;
        if *name != vault && path != copy && path.starts_with(&copy) {
            return Err(format!(
                "layer_config: the vault {name} is inside the copy, nothing was removed"
            )
            .into());
        }
    }
    let mark = blake3::hash(
        json!([
            layer,
            vault,
            found.computer,
            found.directory,
            found.base.as_ref().map(|b| &b.index)
        ])
        .to_string()
        .as_bytes(),
    )
    .to_hex()[..16]
        .to_owned();

    // What the alignments of this layer left beside the copy.
    let receipts = holder.join("receipts").join(&vault);
    let (mut removable, mut backups) = (Vec::new(), Vec::new());
    if let Ok(entries) = std::fs::read_dir(&receipts) {
        for entry in entries {
            let path = entry?.path();
            let Ok(receipt) = serde_json::from_slice::<Value>(&std::fs::read(&path)?) else {
                continue;
            };
            if receipt["layer"] != layer {
                continue;
            }
            if let Some(id) = receipt["backup"].as_str()
                && !id.is_empty()
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                backups.push(service.backups_folder(&vault)?.join(id));
            }
            removable.push(path);
        }
    }
    backups.retain(|path| path.exists());

    if confirm != Some(mark.as_str()) {
        if confirm.is_some() {
            return Err(format!(
                "layer_changed: {layer} is no longer as it was shown, nothing was removed: run \
                 layer-unsubscribe without --confirm again"
            )
            .into());
        }
        let notes = if config.path.join("version").is_file() {
            let mounted = open_copy(service, session, &vault)?;
            let context = session_context(&mounted.vault, permission)?;
            arco_doc::layer_content(&mounted.vault, &context)?
                .notes
                .into_iter()
                .map(|(key, note)| json!({"key":key,"title":note.title}))
                .collect()
        } else {
            Vec::new()
        };
        return Ok(json!({"layer":layer,"outcome":"preview","confirm":mark,
            "interrupted":found.leaving,
            "removes":{"vault":vault,"notes":notes,"backups":backups.len()},
            "keeps":{"notebook":found.notebook,"folder":found.root}}));
    }

    let aside = copy.with_file_name(format!(
        "{}{LEAVING}",
        copy.file_name()
            .ok_or("layer_config: unusable path")?
            .to_string_lossy()
    ));
    let present = copy.join("version").is_file();
    if present {
        // Opened alone first: a vault another process holds is refused before anything changes.
        drop(open_copy(service, session, &vault)?);
        service.unmount(&vault)?;
    }
    if !found.leaving {
        found.leaving = true;
        keep(service, &found)?;
    }
    if aside.exists() {
        std::fs::remove_dir_all(&aside)?;
    }
    // A run stopped before the end may have made the empty vault already: doing it again
    // takes that one away and makes it anew.
    if present {
        rename(&copy, &aside).map_err(|error| format!("vault_busy: {error}"))?;
        std::fs::remove_dir_all(&aside)?;
    }
    for backup in &backups {
        std::fs::remove_dir_all(backup)?;
    }
    for receipt in &removable {
        std::fs::remove_file(receipt)?;
    }
    service.create_empty(&vault)?;
    std::fs::remove_file(state_file(service, &vault, layer)?)?;
    Ok(json!({"layer":layer,"outcome":"unsubscribed",
        "removed":{"vault":vault,"backups":backups.len()},
        "keeps":{"notebook":found.notebook,"folder":found.root}}))
}

/// `layer-sync LAYER [--rollback GENERATION]`: one JSON object, also when it refuses. The
/// second value is false for a refusal.
pub(super) fn sync(service: &Service, session: &Session, args: &[String]) -> Result<(Value, bool)> {
    let (layer, rollback) = match args {
        [layer] => (layer, None),
        [layer, option, number] if option == "--rollback" => (
            layer,
            Some(
                number
                    .parse::<u64>()
                    .map_err(|_| "layer_config: --rollback takes a generation number")?,
            ),
        ),
        _ => return Err("layer_config: expected layer-sync LAYER [--rollback N]".into()),
    };
    let mut answer = json!({"layer":layer,"outcome":"refused","code":null,"message":null,
        "fromGeneration":null,"toGeneration":null,"firstSync":false,"added":[],"changed":[],
        "retired":[],"restored":[],"lostRetirements":[],"droppedNotes":[],"receipt":null});
    match align(service, session, layer, rollback, &mut answer) {
        Ok(()) => {
            // Who publishes reads the new proposals when it aligns (chapter 7).
            if find(service, layer)?.is_some_and(|found| found.publishes()) {
                // The alignment is done: a review that fails says why and changes no result.
                answer["review"] = review(service, session, layer)
                    .unwrap_or_else(|error| json!({"message":error.to_string()}));
            }
            Ok((answer, true))
        }
        Err(error) => {
            let text = error.to_string();
            let Some(code) = REFUSALS
                .iter()
                .find(|code| text.starts_with(&format!("{code}:")))
            else {
                return Err(error);
            };
            answer["code"] = json!(code);
            answer["message"] = json!(text[code.len() + 1..].trim());
            Ok((answer, false))
        }
    }
}

fn align(
    service: &Service,
    session: &Session,
    layer: &str,
    rollback: Option<u64>,
    answer: &mut Value,
) -> Result<()> {
    check_name("a layer", layer)?;
    let mut found = find(service, layer)?.ok_or_else(|| {
        format!("not_subscribed: the layer {layer} is not in the local configuration")
    })?;
    let permission = session.permission(&found.vault)?;
    if !permission.manage {
        return Err("management permission required".into());
    }
    if found.leaving {
        return Err(format!(
            "layer_config: {layer} is being unsubscribed: finish with layer-unsubscribe"
        )
        .into());
    }
    let from = found.base.as_ref().map(|base| base.generation);
    answer["fromGeneration"] = json!(from);
    let vault = found.vault.clone();
    let folder = readable_root(&holder(service, &vault)?.join(&found.root));
    let step = arco_doc::layer_step(
        &folder,
        layer,
        found.base.as_ref(),
        found.publisher.as_deref(),
        rollback,
    )?;
    let mounted = open_copy(service, session, &vault)?;
    let context = session_context(&mounted.vault, permission)?;
    let before = arco_doc::layer_content(&mounted.vault, &context)?;
    let offered = arco_doc::layer_folder_content(&folder)?;
    let (base, publisher) = match step {
        LayerStep::Apply { base, publisher } => (base, publisher),
        // The copy went back under its state (a restored backup): the folder is applied again.
        LayerStep::UpToDate if !before.lacks(&offered).is_empty() => (
            arco_doc::layer_base(&folder)?,
            found.publisher.clone().unwrap_or_default(),
        ),
        LayerStep::UpToDate => {
            mark(&mounted.vault, &found)?;
            answer["outcome"] = json!("up_to_date");
            answer["toGeneration"] = json!(from);
            return Ok(());
        }
    };
    let backup = service.execute(session, "vault_backup", json!({"vault":vault,"keep":true}))?;
    let by = format!("layer-sync {layer}");
    // A note the folder no longer holds leaves the copy. On the publisher it stays: it may be a
    // write not published yet, and only an explicit rollback removes it.
    let mirror = rollback.is_some() || found.computer != publisher;
    let leaving: BTreeSet<String> = before
        .notes
        .keys()
        .filter(|key| {
            mirror && !offered.notes.contains_key(*key) && !offered.retired.contains(*key)
        })
        .cloned()
        .collect();
    arco_doc::apply_layer(&mounted.vault, &context, &folder, &by, &leaving)?;
    mounted.vault.flush()?;
    let after = arco_doc::layer_content(&mounted.vault, &context)?;

    let listed = |content: &LayerContent, keys: &mut dyn Iterator<Item = &String>| -> Vec<Value> {
        keys.map(
            |key| json!({"key":key,"title":content.notes.get(key).and_then(|n| n.title.clone())}),
        )
        .collect()
    };
    answer["added"] = listed(
        &after,
        &mut after.notes.keys().filter(|key| {
            !before.notes.contains_key(*key)
                && (!before.retired.contains(*key) || found.left.contains(*key))
        }),
    )
    .into();
    answer["changed"] = listed(
        &after,
        &mut after.notes.iter().filter_map(|(key, note)| {
            before
                .notes
                .get(key)
                .filter(|old| old.version != note.version)
                .map(|_| key)
        }),
    )
    .into();
    answer["restored"] = listed(
        &after,
        &mut after
            .notes
            .keys()
            .filter(|key| before.retired.contains(*key) && !found.left.contains(*key)),
    )
    .into();
    answer["retired"] = listed(
        &before,
        &mut after
            .retired
            .difference(&before.retired)
            .filter(|key| !leaving.contains(*key)),
    )
    .into();
    answer["lostRetirements"] = listed(
        &offered,
        &mut before
            .retired
            .difference(&offered.retired)
            .filter(|key| !found.left.contains(*key)),
    )
    .into();
    answer["droppedNotes"] = listed(&before, &mut leaving.iter()).into();
    // A key stays here after it comes back, until the publisher itself retires it.
    let left: BTreeSet<String> = found
        .left
        .union(&leaving)
        .filter(|key| !offered.retired.contains(*key))
        .cloned()
        .collect();

    let receipt = json!({"layer":layer,"fromGeneration":from,"toGeneration":base.generation,
        "index":base.index,"rollback":rollback,"backup":backup["id"],
        "lostRetirements":answer["lostRetirements"],"droppedNotes":answer["droppedNotes"]});
    let receipts = holder(service, &vault)?.join("receipts").join(&vault);
    std::fs::create_dir_all(&receipts)?;
    let id = backup["id"].to_string();
    std::fs::write(
        receipts.join(format!("{}.json", id.trim_matches('"'))),
        receipt.to_string(),
    )?;

    answer["outcome"] = json!("applied");
    answer["toGeneration"] = json!(base.generation);
    answer["firstSync"] = json!(found.base.is_none());
    answer["receipt"] = receipt;
    found.left = left;
    found.base = Some(base);
    found.publisher = Some(publisher);
    keep(service, &found)?;
    mark(&mounted.vault, &found)?;
    Ok(())
}

/// Written beside and renamed: a stop leaves the old state, and doing it again is harmless.
fn keep(service: &Service, subscription: &Subscription) -> Result<()> {
    let state = state_file(service, &subscription.vault, &subscription.layer)?;
    let written = state.with_extension("json.new");
    let mut value = serde_json::to_value(subscription)?;
    // A state written by 0.16.0 learns the folder of its copy at its next alignment.
    if subscription.directory.is_none() {
        let copy = service
            .config
            .vaults
            .get(&subscription.vault)
            .ok_or("unknown vault")?;
        let holder = real(holder(service, &subscription.vault)?)?;
        value["directory"] = json!(directory(&holder, &copy.path)?);
    }
    std::fs::write(&written, serde_json::to_vec_pretty(&value)?)?;
    std::fs::rename(&written, &state)?;
    Ok(())
}

fn open_copy(
    service: &Service,
    session: &Session,
    vault: &str,
) -> Result<std::sync::Arc<crate::service::Mounted>> {
    service.vault(session, vault).map_err(|error| {
        if error.to_string().contains("another process") {
            format!("vault_busy: {error}").into()
        } else {
            error
        }
    })
}

/// Where a publication is prepared and where the folder it replaces waits, inside the root
/// of the layer so that a rename never crosses a disk.
const PREPARED: &str = ".layer-publish";
const REPLACED: &str = ".layer-replaced";

/// Where to read the layer of `root` from. Between the two renames of a publication, and
/// after one stopped there, the old generation is whole in `.layer-replaced/conoscenza` and
/// a reader takes it from there: it never finds the layer empty.
pub(super) fn readable_root(root: &Path) -> PathBuf {
    let replaced = root.join(REPLACED);
    if !root.join("conoscenza").is_dir() && replaced.join("conoscenza").is_dir() {
        replaced
    } else {
        root.to_path_buf()
    }
}

/// After a stop between the two renames the old folder goes back to its place.
fn recover(root: &Path) -> Result<()> {
    let folder = root.join("conoscenza");
    let replaced = root.join(REPLACED);
    let old = replaced.join("conoscenza");
    if old.is_dir() && !folder.is_dir() {
        rename(&old, &folder)?;
    }
    if replaced.is_dir() {
        std::fs::remove_dir_all(&replaced)?;
    }
    let prepared = root.join(PREPARED);
    if prepared.exists() {
        std::fs::remove_dir_all(&prepared)?;
    }
    Ok(())
}

/// A rename that waits a moment for a scanner that still holds a file.
fn rename(from: &Path, to: &Path) -> Result<()> {
    for _ in 0..20 {
        if std::fs::rename(from, to).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(std::fs::rename(from, to)?)
}

fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// `layer-propose LAYER KEY…` (block G9, chapter 7): the chosen notes of the notebook go to
/// `proposals/<computer>/<id>/` of the folder, with `proposal.json`. Each computer writes
/// only under its own name. The id comes from the notes, so proposing them again is not a
/// second proposal.
pub(super) fn propose(
    service: &Service,
    session: &Session,
    layer: &str,
    keys: &[String],
) -> Result<Value> {
    check_name("a layer", layer)?;
    let found = find(service, layer)?.ok_or_else(|| {
        format!("not_subscribed: the layer {layer} is not in the local configuration")
    })?;
    if !session.permission(&found.vault)?.manage {
        return Err("management permission required".into());
    }
    if !matches!(found.right.as_str(), "propose" | "publish") {
        return Err("layer_config: the right read does not allow to propose".into());
    }
    let Some(base) = &found.base else {
        return Err("layer_config: nothing to propose against: layer-sync first".into());
    };
    let root = holder(service, &found.vault)?.join(&found.root);
    if !root.is_dir() {
        return Err("manifest_missing: the folder of the layer does not exist".into());
    }
    let notebook = &found.notebook;
    let mounted = open_copy(service, session, notebook)?;
    let context = session_context(&mounted.vault, session.permission(notebook)?)?;
    let manifest: arco_doc::LayerManifest = serde_json::from_str(&base.manifest)?;
    if mounted.vault.project()?.as_deref() != Some(manifest.project.as_str()) {
        return Err(format!(
            "layer_config: the notebook {notebook} has not the project {} of the layer",
            manifest.project
        )
        .into());
    }
    let declared = service
        .config
        .vaults
        .get(notebook)
        .ok_or("unknown vault")?
        .declared_secrets()?;
    let rules = finding_rules(service, notebook)?.unwrap_or_default();

    let own = root.join("proposals").join(&found.computer);
    let prepared = own.join(".new");
    if prepared.exists() {
        std::fs::remove_dir_all(&prepared)?;
    }
    std::fs::create_dir_all(&prepared)?;
    let written = (|| -> Result<Value> {
        let keys = arco_doc::export_notes(
            &mounted.vault,
            &context,
            &prepared,
            keys,
            &declared,
            &rules.names,
        )?;
        let layer_folder = readable_root(&root).join("conoscenza/arco");
        let published = notes_of(&layer_folder)?;
        let mine = notes_of(&prepared.join("conoscenza/arco"))?;
        let mut notes = Vec::new();
        for key in keys {
            let (digest, state) = mine.get(&key).ok_or("the note was not exported")?;
            let action = match (state, published.get(&key)) {
                (NoteState::Retired, Some((_, NoteState::Retired))) => None,
                (NoteState::Retired, _) => Some("retire"),
                (NoteState::Restored, Some((_, NoteState::Retired))) => Some("restore"),
                (_, Some((other, _))) if other == digest => None,
                // The mark the publisher added is not a change of who proposes.
                (NoteState::Live, Some((_, NoteState::Live)))
                    if bare_note(&layer_folder, &key)?
                        == bare_note(&prepared.join("conoscenza/arco"), &key)? =>
                {
                    None
                }
                (_, Some((_, NoteState::Retired)) | None) => Some("add"),
                (_, Some(_)) => Some("change"),
            };
            let action = action.ok_or_else(|| {
                format!("layer_config: nothing to propose, the layer already holds {key}")
            })?;
            notes.push(json!({"key":key,"action":action,"blake3":digest}));
        }
        let identity = serde_json::to_vec(&json!([layer, found.computer, notes]))?;
        let id = blake3::hash(&identity).to_hex()[..16].to_owned();
        let place = own.join(&id);
        // Already there: the first one stays as it was.
        if place.join("proposal.json").is_file() {
            return Ok(json!({"notice":"layer_already_proposed","layer":layer,"proposalId":id}));
        }
        let proposal = json!({"proposalFormat":1,"layer":layer,"proposalId":id,
            "proposer":found.computer,"basedOn":base.generation,
            "createdAt":crate::log::utc_now().1,"notes":notes});
        std::fs::write(
            prepared.join("proposal.json"),
            serde_json::to_vec_pretty(&proposal)?,
        )?;
        // What is left of an interrupted proposal of the same notes.
        if place.exists() {
            std::fs::remove_dir_all(&place)?;
        }
        rename(&prepared, &place)?;
        Ok(
            json!({"notice":"layer_proposed","layer":layer,"proposalId":id,"notes":proposal["notes"]}),
        )
    })();
    if prepared.exists() {
        std::fs::remove_dir_all(&prepared)?;
    }
    written
}

/// `layer-allow LAYER COMPUTER` (chapter 7): without signatures the list is of declared
/// names, written by the operator of the publisher.
pub(super) fn allow(
    service: &Service,
    session: &Session,
    layer: &str,
    computer: &str,
) -> Result<Value> {
    check_name("a layer", layer)?;
    check_name("a computer", computer)?;
    let mut found = publisher_of(service, session, layer)?;
    found.allowed.insert(computer.to_owned());
    found.ignored.remove(computer);
    keep(service, &found)?;
    Ok(json!({"layer":layer,"allowed":found.allowed}))
}

fn publisher_of(service: &Service, session: &Session, layer: &str) -> Result<Subscription> {
    let found = find(service, layer)?.ok_or_else(|| {
        format!("not_subscribed: the layer {layer} is not in the local configuration")
    })?;
    if !session.permission(&found.vault)?.manage {
        return Err("management permission required".into());
    }
    if !found.publishes() {
        return Err(format!(
            "not_publisher: {} does not publish the layer {layer}, nothing was written",
            found.computer
        )
        .into());
    }
    Ok(found)
}

/// Adds `entries` to `outcomes/<computer>/<id>.json` of the folder; `proposal` is
/// `<computer>/<id>`.
fn outcome(root: &Path, proposal: &str, entries: Vec<Value>) -> Result<()> {
    let file = root.join("outcomes").join(format!("{proposal}.json"));
    let mut notes = match std::fs::read(&file) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes)?["notes"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error.into()),
    };
    notes.retain(|note| entries.iter().all(|entry| entry["key"] != note["key"]));
    notes.extend(entries);
    let id = proposal.rsplit('/').next().unwrap_or(proposal);
    std::fs::create_dir_all(file.parent().ok_or("outcome has no parent")?)?;
    let fresh = file.with_extension("json.new");
    std::fs::write(
        &fresh,
        serde_json::to_vec_pretty(&json!({"outcomesFormat":1,"proposalId":id,"notes":notes}))?,
    )?;
    rename(&fresh, &file)
}

/// The folders of `under`, by name.
fn folders(under: &Path) -> Result<Vec<String>> {
    let entries = match std::fs::read_dir(under) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir() && check_name("a proposal", &name).is_ok() {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// `layer-review LAYER` (block G10, chapter 7): every proposal without an outcome takes its
/// road. A new finding with its whole proof, measured by who proposes it, enters the copy of
/// the publisher and so the next generation; anything else waits for a person.
pub(super) fn review(service: &Service, session: &Session, layer: &str) -> Result<Value> {
    check_name("a layer", layer)?;
    let mut found = publisher_of(service, session, layer)?;
    let root = holder(service, &found.vault)?.join(&found.root);
    if !root.is_dir() {
        return Err("manifest_missing: the folder of the layer does not exist".into());
    }
    let vault = found.vault.clone();
    let mounted = open_copy(service, session, &vault)?;
    let context = session_context(&mounted.vault, session.permission(&vault)?)?;
    let rules = finding_rules(service, &vault)?.unwrap_or_default();
    let declared = service
        .config
        .vaults
        .get(&vault)
        .ok_or("unknown vault")?
        .declared_secrets()?;
    let project = mounted.vault.project()?.ok_or("the vault has no project")?;
    let mut held = arco_doc::layer_content(&mounted.vault, &context)?;
    let (mut accepted, mut waiting, mut ignored, mut broken) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut backed_up = false;
    let proposals = root.join("proposals");
    for computer in folders(&proposals)? {
        for id in folders(&proposals.join(&computer))? {
            let proposal = format!("{computer}/{id}");
            if found.accepted.contains_key(&proposal)
                || root
                    .join("outcomes")
                    .join(format!("{proposal}.json"))
                    .is_file()
            {
                continue;
            }
            if computer != found.computer && !found.allowed.contains(&computer) {
                found.ignored.insert(computer.clone());
                ignored.push(json!({"proposalId":id,"proposer":computer,
                    "code":"proposer_not_allowed"}));
                continue;
            }
            let place = proposals.join(&proposal);
            // A proposal that does not agree with itself does not stop the others.
            let read = read_proposal(&place, layer, &computer);
            let (notes, entries) = match read {
                Ok(read) => read,
                Err(error) => {
                    broken.push(json!({"proposalId":id,"proposer":computer,
                        "message":error.to_string()}));
                    continue;
                }
            };
            let mut enters = BTreeSet::new();
            let mut waits = Vec::new();
            for (key, action) in notes {
                let code =
                    if held.retired.contains(&key) && matches!(action.as_str(), "add" | "change") {
                        Some("key_retired")
                    } else if action != "add" || held.notes.contains_key(&key) {
                        Some("review")
                    } else {
                        let entry = entries.get(&key).ok_or("a proposed note has no file")?;
                        road(&project, &key, entry, &computer, &rules, &declared)
                    };
                match code {
                    Some(code) => {
                        waiting.push(json!({"proposalId":id,"proposer":computer,"key":key,
                            "code":code}));
                        waits.push(json!({"key":key,"outcome":"waiting","code":code}));
                    }
                    None => {
                        enters.insert(key);
                    }
                }
            }
            if !enters.is_empty() {
                if !backed_up {
                    service.execute(session, "vault_backup", json!({"vault":vault,"keep":true}))?;
                    backed_up = true;
                }
                let by = format!("layer-review {layer}");
                let mark = approval_mark("automatic", None);
                arco_doc::apply_proposed(&mounted.vault, &context, &place, &by, &enters, &mark)?;
                mounted.vault.flush()?;
                held = arco_doc::layer_content(&mounted.vault, &context)?;
                for key in &enters {
                    accepted.push(json!({"proposalId":id,"proposer":computer,"key":key}));
                }
                found
                    .accepted
                    .entry(proposal.clone())
                    .or_default()
                    .extend(enters);
                keep(service, &found)?;
            }
            if !waits.is_empty() {
                outcome(&root, &proposal, waits)?;
            }
        }
    }
    keep(service, &found)?;
    let pending = pending(&root, layer, &found)?;
    Ok(
        json!({"layer":layer,"accepted":accepted,"waiting":waiting,"ignored":ignored,
        "broken":broken,"pending":pending}),
    )
}

/// The notes of a proposal, each with its action, and their files by key.
type Proposal = (
    Vec<(String, String)>,
    std::collections::BTreeMap<String, Value>,
);

/// The notes of a proposal with their action, and their files; an error when it does not
/// agree with its `proposal.json`.
fn read_proposal(place: &Path, layer: &str, computer: &str) -> Result<Proposal> {
    let header: Value = serde_json::from_slice(&std::fs::read(place.join("proposal.json"))?)?;
    if header["proposer"] != computer || header["layer"] != layer {
        return Err("proposal.json names another computer or layer".into());
    }
    let digests = notes_of(&place.join("conoscenza/arco"))?;
    let listed = header["notes"]
        .as_array()
        .ok_or("proposal.json has no notes")?;
    let mut notes = Vec::new();
    for note in listed {
        let key = note["key"].as_str().ok_or("a note without a key")?;
        let action = note["action"].as_str().ok_or("a note without an action")?;
        if digests.get(key).map(|(digest, _)| digest.as_str()) != note["blake3"].as_str() {
            return Err("a note is not the one proposal.json names".into());
        }
        notes.push((key.to_owned(), action.to_owned()));
    }
    Ok((notes, arco_doc::folder_notes(place)?))
}

/// The entries of `outcomes/<computer>/<id>.json`: none when the file is not there.
fn outcomes(root: &Path, proposal: &str) -> Result<Vec<Value>> {
    let file = root.join("outcomes").join(format!("{proposal}.json"));
    match std::fs::read(&file) {
        Ok(bytes) => Ok(serde_json::from_slice::<Value>(&bytes)?["notes"]
            .as_array()
            .cloned()
            .unwrap_or_default()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

/// What a person reads of a note to decide.
fn shown(entry: Option<&Value>) -> Value {
    entry.map_or(Value::Null, |entry| {
        if entry["stato"] == "ritirata" {
            return json!({"retired":true});
        }
        json!({"title":entry["titolo"],"text":entry["testo"],"fields":entry["campi"]["valori"]})
    })
}

/// The notes that wait for a person, with their content and, when the last generation holds
/// them, what they would replace.
fn pending(root: &Path, layer: &str, found: &Subscription) -> Result<Vec<Value>> {
    let held = arco_doc::folder_notes(&readable_root(root))?;
    let proposals = root.join("proposals");
    let mut pending = Vec::new();
    for computer in folders(&proposals)? {
        for id in folders(&proposals.join(&computer))? {
            let proposal = format!("{computer}/{id}");
            let waits: Vec<Value> = outcomes(root, &proposal)?
                .into_iter()
                .filter(|note| note["outcome"] == "waiting")
                .filter(|note| {
                    let key = note["key"].as_str().unwrap_or_default();
                    !found
                        .accepted
                        .get(&proposal)
                        .is_some_and(|keys| keys.contains(key))
                })
                .collect();
            if waits.is_empty() {
                continue;
            }
            // A broken one is said by the review that first meets it.
            let Ok((notes, entries)) = read_proposal(&proposals.join(&proposal), layer, &computer)
            else {
                continue;
            };
            for wait in waits {
                let key = wait["key"].as_str().unwrap_or_default();
                let action = notes.iter().find(|(named, _)| named == key);
                pending.push(json!({"proposalId":id,"proposer":computer,"key":key,
                    "code":wait["code"],"action":action.map(|(_, action)| action),
                    "note":shown(entries.get(key)),"before":shown(held.get(key))}));
            }
        }
    }
    Ok(pending)
}

/// The fields of an approval: `by` is the declared name of who approves.
fn approval_mark(approval: &str, by: Option<&str>) -> serde_json::Map<String, Value> {
    let [name, who, when] = arco_doc::APPROVAL_FIELDS;
    let mut mark = serde_json::Map::from_iter([(name.to_owned(), json!(approval))]);
    if let Some(by) = by {
        mark.insert(who.to_owned(), json!(by));
        mark.insert(when.to_owned(), json!(crate::log::utc_now().1));
    }
    mark
}

/// The names and reasons given on the command line end up in the shared folder: they pass the
/// same checks as the notes. The text itself is not repeated in the refusal.
fn check_said<const N: usize>(
    service: &Service,
    vault: &str,
    said: [(&str, Option<&str>); N],
) -> Result<()> {
    let declared = service
        .config
        .vaults
        .get(vault)
        .ok_or("unknown vault")?
        .declared_secrets()?;
    for (option, text) in said {
        if let Some(kind) = text.and_then(|text| arco_doc::forbidden_text(text, &declared)) {
            return Err(format!(
                "layer_config: {option} holds forbidden content ({kind}), nothing was written"
            )
            .into());
        }
    }
    Ok(())
}

/// `layer-review LAYER --accept|--reject PROPOSAL KEY` and `--approve KEY` (block G11): one
/// note at a time, decided by a person of the publisher under a declared name.
pub(super) fn decide(
    service: &Service,
    session: &Session,
    layer: &str,
    gesture: &[String],
) -> Result<Value> {
    const FORM: &str = "layer_config: expected layer-review LAYER [--accept PROPOSAL KEY --by \
         NAME | --reject PROPOSAL KEY --reason TEXT --by NAME | --approve KEY --by NAME]";
    check_name("a layer", layer)?;
    let gesture: Vec<&str> = gesture.iter().map(String::as_str).collect();
    let (proposal_id, key, reason, by) = match gesture[..] {
        ["--accept", id, key, "--by", by] => (Some(id), key, None, by),
        ["--reject", id, key, "--reason", reason, "--by", by] => (Some(id), key, Some(reason), by),
        ["--approve", key, "--by", by] => (None, key, None, by),
        _ => return Err(FORM.into()),
    };
    if by.trim().is_empty() || reason.is_some_and(|reason| reason.trim().is_empty()) {
        return Err(FORM.into());
    }
    let mut found = publisher_of(service, session, layer)?;
    let root = holder(service, &found.vault)?.join(&found.root);
    let vault = found.vault.clone();
    let mounted = open_copy(service, session, &vault)?;
    let context = session_context(&mounted.vault, session.permission(&vault)?)?;
    check_said(service, &vault, [("--by", Some(by)), ("--reason", reason)])?;
    let by_line = format!("layer-review {layer} {by}");

    let Some(id) = proposal_id else {
        let rules = finding_rules(service, &vault)?.unwrap_or_default();
        let declared = service
            .config
            .vaults
            .get(&vault)
            .ok_or("unknown vault")?
            .declared_secrets()?;
        let prepared = holder(service, &vault)?.join("layers/.approve");
        if prepared.exists() {
            std::fs::remove_dir_all(&prepared)?;
        }
        std::fs::create_dir_all(&prepared)?;
        let approved = (|| -> Result<String> {
            let asked = [key.to_owned()];
            let keys = arco_doc::export_notes(
                &mounted.vault,
                &context,
                &prepared,
                &asked,
                &declared,
                &rules.names,
            )?;
            let project = mounted.vault.project()?.ok_or("the vault has no project")?;
            let key = keys.first().ok_or("the note was not exported")?.clone();
            let entry = arco_doc::folder_notes(&prepared)?;
            if arco_doc::key_kind(&arco_doc::local_document_key(&project, &key))
                != arco_doc::KeyKind::Finding
                || entry
                    .get(&key)
                    .is_none_or(|entry| entry["stato"] == "ritirata")
            {
                return Err("layer_config: only a finding that is there can be approved".into());
            }
            service.execute(session, "vault_backup", json!({"vault":vault,"keep":true}))?;
            let keys = BTreeSet::from([key.clone()]);
            let mark = approval_mark("approved", Some(by));
            arco_doc::apply_proposed(&mounted.vault, &context, &prepared, &by_line, &keys, &mark)?;
            mounted.vault.flush()?;
            Ok(key)
        })();
        let _ = std::fs::remove_dir_all(&prepared);
        return Ok(json!({"layer":layer,"key":approved?,"outcome":"approved","by":by}));
    };

    check_name("a proposal", id)?;
    let proposals = root.join("proposals");
    let mut computers = folders(&proposals)?;
    computers.retain(|computer| proposals.join(computer).join(id).is_dir());
    // Only what the review put to wait is decided, and only once.
    let waiting = computers.into_iter().find_map(|computer| {
        let proposal = format!("{computer}/{id}");
        let waits = outcomes(&root, &proposal).ok()?.into_iter().any(|note| {
            note["key"] == key
                && note["outcome"] == "waiting"
                && !found
                    .accepted
                    .get(&proposal)
                    .is_some_and(|keys| keys.contains(key))
        });
        waits.then_some((computer, proposal))
    });
    let Some((computer, proposal)) = waiting else {
        return Err(format!("layer_config: no waiting note {key} in the proposal {id}").into());
    };
    if let Some(reason) = reason {
        outcome(
            &root,
            &proposal,
            vec![json!({"key":key,"outcome":"rejected","reason":reason,"by":by})],
        )?;
        return Ok(
            json!({"layer":layer,"proposalId":id,"key":key,"outcome":"rejected",
            "reason":reason,"by":by}),
        );
    }
    let place = proposals.join(&proposal);
    read_proposal(&place, layer, &computer)?;
    let project = mounted.vault.project()?.ok_or("the vault has no project")?;
    if let Some(entry) = arco_doc::folder_notes(&place)?.get(key) {
        check_entry(&project, key, entry, false)?;
    }
    service.execute(session, "vault_backup", json!({"vault":vault,"keep":true}))?;
    let keys = BTreeSet::from([key.to_owned()]);
    let mark = approval_mark("approved", Some(by));
    arco_doc::apply_proposed(&mounted.vault, &context, &place, &by_line, &keys, &mark)?;
    mounted.vault.flush()?;
    // The outcome says accepted with the generation, so at the publication.
    found.accepted.entry(proposal).or_default().extend(keys);
    keep(service, &found)?;
    Ok(json!({"layer":layer,"proposalId":id,"key":key,"outcome":"accepted","by":by}))
}

/// `layer-status LAYER`: the proposals of this computer and what was said of each note.
/// `sent` is a note nobody has answered: an outcome is never deduced from an absence.
pub(super) fn status(service: &Service, session: &Session, layer: &str) -> Result<Value> {
    check_name("a layer", layer)?;
    let found = find(service, layer)?.ok_or_else(|| {
        format!("not_subscribed: the layer {layer} is not in the local configuration")
    })?;
    session.permission(&found.vault)?;
    let root = readable_root(&holder(service, &found.vault)?.join(&found.root));
    let own = root.join("proposals").join(&found.computer);
    let mut proposals = Vec::new();
    for id in folders(&own)? {
        let answered = outcomes(&root, &format!("{}/{id}", found.computer))?;
        let header: Value =
            serde_json::from_slice(&std::fs::read(own.join(&id).join("proposal.json"))?)?;
        let notes: Vec<Value> = header["notes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|note| {
                let mut shown = answered
                    .iter()
                    .find(|answer| answer["key"] == note["key"])
                    .cloned()
                    .unwrap_or_else(|| json!({"key":note["key"],"outcome":"sent"}));
                shown["action"] = note["action"].clone();
                shown
            })
            .collect();
        proposals.push(json!({"proposalId":id,"createdAt":header["createdAt"],"notes":notes}));
    }
    Ok(json!({"layer":layer,"proposals":proposals}))
}

fn reserved(fields: &std::collections::BTreeMap<String, Value>) -> bool {
    arco_doc::APPROVAL_FIELDS
        .iter()
        .any(|name| fields.contains_key(*name))
}

/// What a note of a folder must be to enter the layer: no key drawn like a finding, and no
/// approval except the one the program writes on a finding.
fn check_entry(project: &str, key: &str, entry: &Value, approved_finding: bool) -> Result<()> {
    if entry["stato"] == "ritirata" {
        return Ok(());
    }
    let name = arco_doc::local_document_key(project, key);
    let kind = arco_doc::key_kind(&name);
    if kind == arco_doc::KeyKind::Disguised {
        return Err(format!(
            "key_rule: note {name:?}: it reads like a finding without being one: retire it and write it again as finding/<name>"
        )
        .into());
    }
    let marked = arco_doc::APPROVAL_FIELDS
        .iter()
        .any(|field| entry["campi"]["valori"].get(field).is_some());
    if marked && !(approved_finding && kind == arco_doc::KeyKind::Finding) {
        return Err(format!(
            "approval_reserved: note {name:?} carries an approval that the program did not give: write it again without"
        )
        .into());
    }
    Ok(())
}

/// The road of a new note: `None` is the automatic one, otherwise the code it waits with.
fn road(
    project: &str,
    key: &str,
    entry: &Value,
    proposer: &str,
    rules: &arco_doc::Finding,
    declared: &[arco_doc::DeclaredSecret],
) -> Option<&'static str> {
    let name = arco_doc::local_document_key(project, key);
    let fields: std::collections::BTreeMap<String, Value> = entry["campi"]["valori"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    if reserved(&fields) {
        return Some("approval_reserved");
    }
    match arco_doc::key_kind(&name) {
        arco_doc::KeyKind::Finding => {}
        arco_doc::KeyKind::Other => return Some("review"),
        arco_doc::KeyKind::Disguised => return Some("key_rule"),
    }
    let proved = ["command", "log_digest", "measured_at", "machine"]
        .iter()
        .all(|field| {
            fields.get(*field).is_some_and(|value| {
                !value.is_null() && value.as_str().is_none_or(|text| !text.trim().is_empty())
            })
        });
    if !proved {
        return Some("evidence_missing");
    }
    let title = entry["titolo"].as_str().unwrap_or_default();
    let text = entry["testo"].as_str().unwrap_or_default();
    let in_order = arco_doc::check_finding(rules, &name, title, text, &fields, declared).is_ok();
    let own = fields["machine"].as_str() == Some(proposer);
    (!in_order || !own).then_some("review")
}

#[derive(PartialEq)]
enum NoteState {
    Live,
    Restored,
    Retired,
}

/// The notes of a knowledge folder: the digest of the index and the state of the file.
fn notes_of(folder: &Path) -> Result<std::collections::BTreeMap<String, (String, NoteState)>> {
    let index: Value = serde_json::from_slice(&std::fs::read(folder.join("indice.json"))?)?;
    let mut notes = std::collections::BTreeMap::new();
    for node in index["nodi"].as_array().into_iter().flatten() {
        let part = |name: &str| node[name].as_str().ok_or("indice.json: a broken entry");
        let entry: Value = serde_json::from_slice(&std::fs::read(folder.join(part("file")?))?)?;
        let state = if entry["stato"] == "ritirata" {
            NoteState::Retired
        } else if entry["ripristinata"] == true {
            NoteState::Restored
        } else {
            NoteState::Live
        };
        notes.insert(
            part("chiave")?.to_owned(),
            (part("blake3")?.to_owned(), state),
        );
    }
    Ok(notes)
}

/// The file of a note without the mark of approval.
fn bare_note(folder: &Path, key: &str) -> Result<Value> {
    let index: Value = serde_json::from_slice(&std::fs::read(folder.join("indice.json"))?)?;
    let file = index["nodi"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|node| node["chiave"] == key)
        .and_then(|node| node["file"].as_str())
        .ok_or("indice.json: a broken entry")?;
    let mut entry: Value = serde_json::from_slice(&std::fs::read(folder.join(file))?)?;
    if let Some(values) = entry["campi"]["valori"].as_object_mut() {
        for name in arco_doc::APPROVAL_FIELDS {
            values.remove(name);
        }
    }
    Ok(entry)
}

/// `layer-rules LAYER [--conditions A,B] [--names C] --by NAME [--confirm MARK]`: of the
/// publisher, from the next generation. Without `--confirm` it says what would change and
/// changes nothing; a list `-` empties it. The mark is of the rules it was shown against, so
/// of two changes prepared together one enters and the other is told.
pub(super) fn rules(
    service: &Service,
    session: &Session,
    layer: &str,
    args: &[String],
) -> Result<Value> {
    const FORM: &str = "layer_config: expected layer-rules LAYER [--conditions A,B] [--names C] \
         --by NAME [--confirm MARK], nothing was written";
    check_name("a layer", layer)?;
    let (mut conditions, mut names, mut by, mut confirm) = (None, None, None, None);
    for pair in args.chunks(2) {
        let [option, value] = pair else {
            return Err(FORM.into());
        };
        let list = |value: &String| -> Result<Vec<String>> {
            if value == "-" {
                return Ok(Vec::new());
            }
            let (finding, _) = finding_options(&["--names".to_owned(), value.clone()])?;
            Ok(finding.names)
        };
        let replaced = match option.as_str() {
            "--conditions" => conditions.replace(list(value)?).is_some(),
            "--names" => names.replace(list(value)?).is_some(),
            "--by" => by.replace(value.trim()).is_some(),
            "--confirm" => confirm.replace(value.as_str()).is_some(),
            _ => return Err(FORM.into()),
        };
        if replaced {
            return Err(FORM.into());
        }
    }
    let Some(by) = by.filter(|by| !by.is_empty()) else {
        return Err(FORM.into());
    };
    if conditions.is_none() && names.is_none() {
        return Err(FORM.into());
    }
    let vault = publisher_of(service, session, layer)?.vault;
    check_said(service, &vault, [("--by", Some(by))])?;
    // The open copy is one process at a time: the state read under it is not changed by another.
    let mounted = open_copy(service, session, &vault)?;
    let mut found = publisher_of(service, session, layer)?;
    let root = holder(service, &vault)?.join(&found.root);
    let manifest = match std::fs::read(readable_root(&root).join("conoscenza/layer.json")) {
        Ok(bytes) => serde_json::from_slice::<arco_doc::LayerManifest>(&bytes)
            .map_err(|error| format!("manifest_mismatch: {error}"))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(
                "layer_config: the layer is not published yet: its rules are those of layer-init"
                    .into(),
            );
        }
        Err(error) => return Err(error.into()),
    };
    let before = match &found.rules {
        Some(rules) => rules.finding.clone(),
        None => manifest.finding.clone(),
    };
    let mut after = before.clone();
    if let Some(conditions) = conditions {
        after.conditions = conditions;
    }
    if let Some(names) = names {
        after.names = names;
    }
    let shown = json!({"generation":manifest.generation,"before":before,"after":after});
    let mark = blake3::hash(shown.to_string().as_bytes()).to_hex()[..16].to_owned();
    if confirm.is_some_and(|given| given != mark) {
        return Err(format!(
            "rules_changed: the rules of {layer} are no longer those this change was shown \
             against, nothing was written: run layer-rules without --confirm again"
        )
        .into());
    }
    if before.conditions == after.conditions && before.names == after.names {
        return Ok(json!({"layer":layer,"outcome":"unchanged","rules":before}));
    }
    let context = session_context(&mounted.vault, session.permission(&vault)?)?;
    let declared = service
        .config
        .vaults
        .get(&vault)
        .ok_or("unknown vault")?
        .declared_secrets()?;
    let project = mounted.vault.project()?.ok_or("the vault has no project")?;
    // The notes as they would be published, read under the rules they were written with.
    let prepared = holder(service, &vault)?.join("layers/.rules");
    if prepared.exists() {
        std::fs::remove_dir_all(&prepared)?;
    }
    std::fs::create_dir_all(&prepared)?;
    let written = arco_doc::export_knowledge_with_operational(
        &mounted.vault,
        &context,
        &prepared,
        false,
        None,
        true,
        &declared,
        &found.left,
        &before.names,
    )
    .and_then(|_| arco_doc::folder_notes(&prepared));
    let _ = std::fs::remove_dir_all(&prepared);
    let mut out_of_rule = Vec::new();
    for (key, entry) in written? {
        if entry["stato"] == "ritirata" {
            continue;
        }
        let name = arco_doc::local_document_key(&project, &key);
        if arco_doc::key_kind(&name) != arco_doc::KeyKind::Finding {
            continue;
        }
        let fields: std::collections::BTreeMap<String, Value> = entry["campi"]["valori"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let title = entry["titolo"].as_str().unwrap_or_default();
        let text = entry["testo"].as_str().unwrap_or_default();
        let check = |rules: &arco_doc::Finding| {
            arco_doc::check_finding(rules, &name, title, text, &fields, &declared)
        };
        if check(&before).is_ok()
            && let Err(error) = check(&after)
        {
            out_of_rule.push(json!({"key":name,"reason":error.to_string()}));
        }
    }
    let mut answer = json!({"layer":layer,"before":before,"after":after,"outOfRule":out_of_rule});
    if confirm.is_none() {
        answer["outcome"] = json!("not_applied");
        answer["confirm"] = json!(mark);
        return Ok(answer);
    }
    let change = arco_doc::RulesChange {
        by: by.to_owned(),
        at: crate::log::utc_now().1,
    };
    answer["outcome"] = json!("applied_at_next_publication");
    answer["change"] = serde_json::to_value(&change)?;
    found.rules = Some(NewRules {
        finding: after,
        change,
    });
    keep(service, &found)?;
    Ok(answer)
}

/// `layer-publish LAYER`: the state of the copy of the publisher becomes the next generation
/// of the folder, whole or not at all. The answer is the notice of chapter 10.
pub(super) fn publish(service: &Service, session: &Session, layer: &str) -> Result<Value> {
    check_name("a layer", layer)?;
    let mut found = find(service, layer)?.ok_or_else(|| {
        format!("not_subscribed: the layer {layer} is not in the local configuration")
    })?;
    let permission = session.permission(&found.vault)?;
    if !permission.manage {
        return Err("management permission required".into());
    }
    if !found.publishes() {
        return Err(format!(
            "not_publisher: {} does not publish the layer {layer}, nothing was written",
            found.computer
        )
        .into());
    }
    let vault = found.vault.clone();
    let root = holder(service, &vault)?.join(&found.root);
    if !root.is_dir() {
        return Err("manifest_missing: the folder of the layer does not exist".into());
    }
    // Opened before the folder is read: one publication at a time.
    let mounted = open_copy(service, session, &vault)?;
    let context = session_context(&mounted.vault, permission)?;
    recover(&root)?;
    // Set when the manifest of the folder was put back by hand (chapter 5).
    let mut behind = None;
    let manifest = if root.join("conoscenza/layer.json").is_file() {
        match arco_doc::check_layer(&root, Some(layer)) {
            Ok(manifest) => Some(manifest),
            Err(error) => {
                behind = found.base.clone();
                let held = behind
                    .as_ref()
                    .and_then(|base| arco_doc::layer_manifest_behind(&root, layer, base));
                Some(held.ok_or(error)?)
            }
        }
    } else {
        None
    };
    // A publication of ours that stopped before its state was written.
    if let (Some(pending), Some(manifest)) = (&found.pending, &manifest)
        && pending.generation == manifest.generation
        && pending.index == manifest.index
    {
        found.base = Some(arco_doc::layer_base(&root)?);
        found.pending = None;
        keep(service, &found)?;
    }
    arco_doc::publish_position(
        manifest.as_ref(),
        &root,
        found.base.as_ref(),
        &found.computer,
    )?;
    if manifest.is_some() {
        let held = arco_doc::layer_content(&mounted.vault, &context)?;
        let lacking = held.lacks(&arco_doc::layer_folder_content(&root)?);
        if !lacking.is_empty() {
            return Err(format!(
                "publish_behind: the copy no longer holds {} notes or retirements of the folder: layer-sync, then publish again",
                lacking.len()
            )
            .into());
        }
    }

    let finding = match &found.rules {
        Some(rules) => rules.finding.clone(),
        None => finding_rules(service, &vault)?.unwrap_or_default(),
    };
    let change = found.rules.as_ref().map(|rules| rules.change.clone());
    let prepared = root.join(PREPARED);
    std::fs::create_dir_all(&prepared)?;
    let written = (|| -> Result<arco_doc::LayerManifest> {
        if root.join("conoscenza").is_dir() {
            copy_folder(&root.join("conoscenza"), &prepared.join("conoscenza"))?;
        }
        if let Some(base) = &behind {
            std::fs::write(prepared.join("conoscenza/layer.json"), &base.manifest)?;
        }
        let declared = service
            .config
            .vaults
            .get(&vault)
            .ok_or("unknown vault")?
            .declared_secrets()?;
        arco_doc::export_knowledge_with_operational(
            &mounted.vault,
            &context,
            &prepared,
            false,
            None,
            true,
            &declared,
            &found.left,
            &finding.names,
        )?;
        // The first generation has no approval the program could have given.
        if let Some(project) = mounted.vault.project()? {
            for (key, entry) in arco_doc::folder_notes(&prepared)? {
                check_entry(&project, &key, &entry, manifest.is_some())?;
            }
        }
        arco_doc::stamp_layer(
            &prepared,
            &arco_doc::LayerStamp {
                layer: layer.to_owned(),
                publisher: found.computer.clone(),
                published_at: crate::log::utc_now().1,
                successor: None,
                finding: finding.clone(),
                change,
            },
        )
    })();
    let manifest = match written {
        Ok(manifest) => manifest,
        Err(error) => {
            std::fs::remove_dir_all(&prepared)?;
            return Err(error);
        }
    };
    let base = arco_doc::layer_base(&prepared)?;
    found.pending = Some(Pending {
        generation: manifest.generation,
        index: manifest.index.clone(),
    });
    keep(service, &found)?;
    let (folder, replaced) = (root.join("conoscenza"), root.join(REPLACED));
    let old = replaced.join("conoscenza");
    if folder.is_dir() {
        std::fs::create_dir_all(&replaced)?;
        rename(&folder, &old)?;
    }
    // For the test of a publisher killed exactly here; release builds do not have it.
    #[cfg(debug_assertions)]
    if std::env::var_os("ARCO_TEST_STOP_PUBLISH").is_some() {
        std::process::abort();
    }
    if let Err(error) = rename(&prepared.join("conoscenza"), &folder) {
        rename(&old, &folder)?;
        return Err(error);
    }
    found.base = Some(base);
    found.pending = None;
    found.rules = None;
    keep(service, &found)?;
    for (proposal, keys) in std::mem::take(&mut found.accepted) {
        let entries = keys
            .iter()
            .map(|key| json!({"key":key,"outcome":"accepted","generation":manifest.generation}))
            .collect();
        outcome(&root, &proposal, entries)?;
    }
    keep(service, &found)?;
    // The generation is out: what is left over goes now or at the next publication.
    let _ = std::fs::remove_dir_all(&replaced);
    let _ = std::fs::remove_dir_all(&prepared);
    Ok(
        json!({"notice":"layer_published","layer":layer,"generation":manifest.generation,
        "index":manifest.index}),
    )
}
