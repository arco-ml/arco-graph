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
            Ok(shown)
        }
        ("layer-init", [layer, root, rest @ ..]) => {
            let given = options(rest, &["--vault", "--notebook", "--computer"])?;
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
        Ok(()) => Ok((answer, true)),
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
    let manifest = if root.join("conoscenza/layer.json").is_file() {
        Some(arco_doc::check_layer(&root, Some(layer))?)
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

    let prepared = root.join(PREPARED);
    std::fs::create_dir_all(&prepared)?;
    let written = (|| -> Result<arco_doc::LayerManifest> {
        if root.join("conoscenza").is_dir() {
            copy_folder(&root.join("conoscenza"), &prepared.join("conoscenza"))?;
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
        )?;
        arco_doc::stamp_layer(
            &prepared,
            &arco_doc::LayerStamp {
                layer: layer.to_owned(),
                publisher: found.computer.clone(),
                published_at: crate::log::utc_now().1,
                successor: None,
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
    keep(service, &found)?;
    // The generation is out: what is left over goes now or at the next publication.
    let _ = std::fs::remove_dir_all(&replaced);
    let _ = std::fs::remove_dir_all(&prepared);
    Ok(
        json!({"notice":"layer_published","layer":layer,"generation":manifest.generation,
        "index":manifest.index}),
    )
}
