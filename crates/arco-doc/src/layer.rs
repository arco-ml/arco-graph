//! The manifest (`conoscenza/layer.json`) and the chain (`conoscenza/layer-chain.json`) of a
//! distributed layer: written by its publisher over an exported folder, checked by whoever
//! receives it. Contract: chapters 3 and 4 of the distributed layers contract.
//!
//! Only what a folder says about itself is checked here. What needs the base of a copy
//! (`layer_stale`, `layer_fork`) belongs to the alignment.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::knowledge::{FOLDER, FORMAT_LAYER, canonical};

const MANIFEST: &str = "conoscenza/layer.json";
const CHAIN: &str = "conoscenza/layer-chain.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    #[serde(default)]
    pub conditions: Vec<String>,
    #[serde(default)]
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerManifest {
    pub layer_format: u64,
    pub layer: String,
    pub project: String,
    pub publisher: String,
    pub identity: String,
    pub generation: u64,
    pub index: String,
    pub chain: String,
    pub published_at: String,
    #[serde(default)]
    pub finding: Finding,
    /// Who changed the rules of findings last with `layer-rules`, and when.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finding_changed: Option<RulesChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub successor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesChange {
    pub by: String,
    pub at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainEntry {
    pub generation: u64,
    pub index: String,
    pub publisher: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub successor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takeover: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerChain {
    pub chain_format: u64,
    pub layer: String,
    pub generations: Vec<ChainEntry>,
}

/// What the publisher says about the generation it writes.
#[derive(Debug, Clone)]
pub struct LayerStamp {
    pub layer: String,
    pub publisher: String,
    pub published_at: String,
    pub successor: Option<String>,
    /// The rules of findings of a new layer, or the new ones of `change`; otherwise later
    /// generations keep those of the manifest.
    pub finding: Finding,
    pub change: Option<RulesChange>,
}

/// A refusal with the stable code of chapter 12.
fn refuse(code: &str, text: impl std::fmt::Display) -> Box<dyn std::error::Error + Send + Sync> {
    format!("{code}: {text}").into()
}

fn digest(bytes: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(bytes).to_hex())
}

fn index_path(root: &Path) -> std::path::PathBuf {
    root.join(FOLDER).join("indice.json")
}

fn read(root: &Path, file: &str, missing: &str) -> crate::Result<Vec<u8>> {
    std::fs::read(root.join(file)).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            refuse(missing, format!("{file} is missing"))
        } else {
            format!("{file}: {error}").into()
        }
    })
}

/// Manifest and chain agree with each other. The index is not looked at: an export that
/// follows a publication rewrites it, and the next publication starts from here.
fn read_manifest_and_chain(root: &Path) -> crate::Result<(LayerManifest, LayerChain)> {
    let bytes = read(root, MANIFEST, "manifest_missing")?;
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|error| refuse("manifest_mismatch", format!("{MANIFEST}: {error}")))?;
    // The format is read first: a manifest of a later one may hold anything.
    if value["layerFormat"] != 1 {
        return Err(refuse("format_unsupported", "layerFormat is not 1"));
    }
    let manifest: LayerManifest = serde_json::from_value(value)
        .map_err(|error| refuse("manifest_mismatch", format!("{MANIFEST}: {error}")))?;
    let bytes = read(root, CHAIN, "manifest_mismatch")?;
    if digest(&bytes) != manifest.chain {
        return Err(refuse(
            "manifest_mismatch",
            format!("{CHAIN} does not match the chain of the manifest"),
        ));
    }
    let chain: LayerChain = serde_json::from_slice(&bytes)
        .map_err(|error| refuse("manifest_mismatch", format!("{CHAIN}: {error}")))?;
    if chain.chain_format != 1 {
        return Err(refuse("format_unsupported", "chainFormat is not 1"));
    }
    if chain.layer != manifest.layer {
        return Err(refuse("manifest_mismatch", "the chain names another layer"));
    }
    let last = chain.generations.last();
    if !last.is_some_and(|last| {
        last.generation == manifest.generation
            && last.index == manifest.index
            && last.publisher == manifest.publisher
            && last.successor == manifest.successor
    }) {
        return Err(refuse(
            "manifest_mismatch",
            "the last entry of the chain is not the manifest",
        ));
    }
    check_generations(&chain)?;
    Ok((manifest, chain))
}

/// The manifest the publisher wrote last, if all that happened to the folder under `root` is
/// that `layer.json` went back to an earlier generation of the same chain: chain and index are
/// still the ones of `base`. Publishing then starts from there and no generation is rewritten.
pub fn layer_manifest_behind(root: &Path, layer: &str, base: &LayerBase) -> Option<LayerManifest> {
    let found: LayerManifest =
        serde_json::from_slice(&std::fs::read(root.join(MANIFEST)).ok()?).ok()?;
    let held: LayerManifest = serde_json::from_str(&base.manifest).ok()?;
    let mut chain: LayerChain = serde_json::from_str(&base.chain).ok()?;
    if std::fs::read(root.join(CHAIN)).ok()? != base.chain.as_bytes()
        || digest(&std::fs::read(index_path(root)).ok()?) != base.index
        || held.layer != layer
        || found.layer != layer
        || found.generation >= held.generation
    {
        return None;
    }
    chain.generations.truncate(found.generation as usize);
    let earlier = canonical(&serde_json::to_value(&chain).ok()?);
    if found.chain != digest(earlier.as_bytes()) {
        return None;
    }
    crate::knowledge_import::read_layer_knowledge(root).ok()?;
    Some(held)
}

/// Generations go up by one from the first, and the publisher changes only as declared.
/// `takeover: "adopt"` needs the local command of an operator, which does not exist yet.
fn check_generations(chain: &LayerChain) -> crate::Result<()> {
    for (position, entry) in chain.generations.iter().enumerate() {
        if entry.generation != position as u64 + 1 {
            return Err(refuse(
                "manifest_mismatch",
                "the chain does not hold one entry for every generation from 1",
            ));
        }
        let previous = position.checked_sub(1).map(|at| &chain.generations[at]);
        let changed = previous.is_some_and(|previous| previous.publisher != entry.publisher);
        let declared = previous.and_then(|previous| previous.successor.as_deref());
        let justified = match entry.takeover.as_deref() {
            None => !changed && declared.is_none(),
            Some("transfer") => changed && declared == Some(entry.publisher.as_str()),
            Some(_) => false,
        };
        if !justified {
            return Err(refuse(
                "publisher_changed",
                format!(
                    "generation {} of \"{}\" is not justified by the chain",
                    entry.generation, entry.publisher
                ),
            ));
        }
    }
    Ok(())
}

/// The state a copy applied or published last, with the files as they were received.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerBase {
    pub generation: u64,
    pub index: String,
    pub manifest: String,
    pub chain: String,
}

/// What a copy must do with the folder it was given.
#[derive(Debug)]
pub enum LayerStep {
    UpToDate,
    /// Apply the folder, then keep `base` and expect `publisher`.
    Apply {
        base: LayerBase,
        publisher: String,
    },
}

/// Before publishing (chapter 5): the folder must be at the base of who publishes.
pub fn publish_position(
    manifest: Option<&LayerManifest>,
    root: &Path,
    base: Option<&LayerBase>,
    computer: &str,
) -> crate::Result<()> {
    let (manifest, base) = match (manifest, base) {
        (None, None) => return Ok(()),
        (None, Some(_)) => {
            return Err(refuse(
                "manifest_missing",
                "the folder has no manifest and this computer already published or applied one",
            ));
        }
        (Some(_), None) => {
            return Err(refuse(
                "publish_behind",
                "the folder is ahead of this computer: layer-sync, then publish again",
            ));
        }
        (Some(manifest), Some(base)) => (manifest, base),
    };
    let both = format!(
        "the folder is at generation {} ({}), this computer at {} ({})",
        manifest.generation, manifest.index, base.generation, base.index
    );
    if manifest.generation == base.generation && manifest.index == base.index {
        if manifest.successor.as_deref().is_some_and(|s| s != computer) {
            return Err(refuse("not_publisher", "the layer was transferred"));
        }
        return Ok(());
    }
    let entry = |chain: &LayerChain, generation: u64| {
        chain
            .generations
            .iter()
            .find(|entry| entry.generation == generation)
            .map(|entry| (entry.index.clone(), entry.publisher.clone()))
    };
    let held: LayerChain = serde_json::from_str(&base.chain)?;
    let (_, chain) = read_manifest_and_chain(root)?;
    if manifest.generation > base.generation
        && entry(&chain, base.generation) == entry(&held, base.generation)
    {
        return Err(refuse(
            "publish_behind",
            format!("{both}: layer-sync, then publish again"),
        ));
    }
    if manifest.generation < base.generation
        && entry(&held, manifest.generation) == entry(&chain, manifest.generation)
    {
        return Err(refuse(
            "publish_behind",
            format!("{both}: the folder went back, it needs layer-reseed"),
        ));
    }
    Err(refuse("layer_fork", both))
}

/// The files a copy keeps of what it just published or applied.
pub fn layer_base(root: &Path) -> crate::Result<LayerBase> {
    let (manifest, _) = read_manifest_and_chain(root)?;
    Ok(LayerBase {
        generation: manifest.generation,
        index: manifest.index,
        manifest: String::from_utf8(read(root, MANIFEST, "manifest_missing")?)?,
        chain: String::from_utf8(read(root, CHAIN, "manifest_mismatch")?)?,
    })
}

/// The table of chapter 4: a folder that passes [`check_layer`], against what the copy has.
/// `rollback` is the explicit choice of a state that does not descend from the base.
pub fn layer_step(
    root: &Path,
    layer: &str,
    base: Option<&LayerBase>,
    expected: Option<&str>,
    rollback: Option<u64>,
) -> crate::Result<LayerStep> {
    let manifest = check_layer(root, Some(layer))?;
    let (_, chain) = read_manifest_and_chain(root)?;
    let apply = |publisher: &str| -> crate::Result<LayerStep> {
        Ok(LayerStep::Apply {
            base: LayerBase {
                generation: manifest.generation,
                index: manifest.index.clone(),
                manifest: String::from_utf8(read(root, MANIFEST, "manifest_missing")?)?,
                chain: String::from_utf8(read(root, CHAIN, "manifest_mismatch")?)?,
            },
            publisher: publisher.to_owned(),
        })
    };
    let named = manifest.successor.as_deref().unwrap_or(&manifest.publisher);
    let Some(base) = base else {
        return apply(named);
    };
    if base.generation == manifest.generation && base.index == manifest.index {
        return Ok(LayerStep::UpToDate);
    }
    let held: LayerChain = serde_json::from_str(&base.chain)?;
    let entry = |chain: &LayerChain, generation: u64| {
        chain
            .generations
            .iter()
            .find(|entry| entry.generation == generation)
            .map(|entry| (entry.index.clone(), entry.publisher.clone()))
    };
    let chosen = rollback == Some(manifest.generation);
    let descends = manifest.generation > base.generation
        && entry(&chain, base.generation) == entry(&held, base.generation);
    if descends {
        for at in chain.generations.iter().skip(base.generation as usize) {
            if at.takeover.as_deref() == Some("transfer") {
                check_handover(root, &chain.generations[at.generation as usize - 2])?;
            }
        }
        return apply(named);
    }
    let older = manifest.generation < base.generation
        && entry(&held, manifest.generation) == entry(&chain, manifest.generation);
    // Going back on the own line of the copy does not change the expected publisher.
    if older {
        if chosen {
            return apply(expected.unwrap_or(named));
        }
        return Err(refuse(
            "layer_stale",
            format!(
                "the folder is at generation {}, this copy at {}",
                manifest.generation, base.generation
            ),
        ));
    }
    if !chosen {
        return Err(refuse(
            "layer_fork",
            format!(
                "the folder does not descend from generation {} of this copy",
                base.generation
            ),
        ));
    }
    if expected.is_some_and(|expected| expected != manifest.publisher) {
        return Err(refuse(
            "publisher_changed",
            format!(
                "the other branch is published by \"{}\" at generation {}",
                manifest.publisher, manifest.generation
            ),
        ));
    }
    apply(named)
}

/// A transfer is proven by the manifest of the generation that named the successor.
fn check_handover(root: &Path, entry: &ChainEntry) -> crate::Result<()> {
    let file = format!("conoscenza/layer-handover-{}.json", entry.generation);
    let proof = std::fs::read(root.join(&file))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<LayerManifest>(&bytes).ok());
    if proof.is_some_and(|manifest| {
        manifest.generation == entry.generation
            && manifest.index == entry.index
            && manifest.publisher == entry.publisher
            && manifest.successor == entry.successor
    }) {
        return Ok(());
    }
    Err(refuse(
        "publisher_changed",
        format!(
            "{file} does not prove the transfer of generation {} from \"{}\"",
            entry.generation, entry.publisher
        ),
    ))
}

/// The whole folder under `root`: format, manifest, chain, index and every file it names.
/// `layer` is the name the reader expects, if it expects one.
pub fn check_layer(root: &Path, layer: Option<&str>) -> crate::Result<LayerManifest> {
    let (manifest, _) = read_manifest_and_chain(root)?;
    if layer.is_some_and(|layer| layer != manifest.layer) {
        return Err(refuse(
            "layer_mismatch",
            format!("the folder holds the layer \"{}\"", manifest.layer),
        ));
    }
    let bytes = std::fs::read(index_path(root)).map_err(|error| {
        refuse(
            "manifest_mismatch",
            format!("{FOLDER}/indice.json: {error}"),
        )
    })?;
    if digest(&bytes) != manifest.index {
        return Err(refuse(
            "manifest_mismatch",
            format!("{FOLDER}/indice.json does not match the index of the manifest"),
        ));
    }
    let index: Value = serde_json::from_slice(&bytes).map_err(|error| {
        refuse(
            "manifest_mismatch",
            format!("{FOLDER}/indice.json: {error}"),
        )
    })?;
    if index["formato"] != FORMAT_LAYER {
        return Err(refuse(
            "format_unsupported",
            format!("the folder is not {FORMAT_LAYER}"),
        ));
    }
    if index["progetto"] != manifest.project.as_str() {
        return Err(refuse(
            "manifest_mismatch",
            "the index names another project",
        ));
    }
    crate::knowledge_import::read_layer_knowledge(root)
        .map_err(|error| refuse("manifest_mismatch", error))?;
    Ok(manifest)
}

/// Writes the next generation over the folder exported under `root`: the index declares the
/// layer format, the chain gains one entry, the manifest names both.
pub fn stamp_layer(root: &Path, stamp: &LayerStamp) -> crate::Result<LayerManifest> {
    for (name, value) in [("layer", &stamp.layer), ("publisher", &stamp.publisher)] {
        if value.trim().is_empty() {
            return Err(format!("the {name} of a layer cannot be empty").into());
        }
    }
    // A folder that cannot be imported is not published.
    crate::knowledge_import::read_layer_knowledge(root)?;
    let mut index: Value = serde_json::from_slice(&std::fs::read(index_path(root))?)?;
    let project = index["progetto"]
        .as_str()
        .ok_or("indice.json has no progetto")?
        .to_owned();

    let previous = if root.join(MANIFEST).exists() || root.join(CHAIN).exists() {
        let (manifest, chain) = read_manifest_and_chain(root)?;
        if manifest.layer != stamp.layer {
            return Err(refuse(
                "layer_mismatch",
                format!("the folder holds the layer \"{}\"", manifest.layer),
            ));
        }
        Some((manifest, chain))
    } else {
        None
    };
    let (finding, finding_changed, mut chain) = match previous {
        Some((manifest, chain)) => match &stamp.change {
            Some(change) => (stamp.finding.clone(), Some(change.clone()), chain),
            None => (manifest.finding, manifest.finding_changed, chain),
        },
        None => (
            stamp.finding.clone(),
            stamp.change.clone(),
            LayerChain {
                chain_format: 1,
                layer: stamp.layer.clone(),
                generations: Vec::new(),
            },
        ),
    };
    let last = chain.generations.last();
    let takeover = last
        .filter(|last| last.successor.as_deref() == Some(stamp.publisher.as_str()))
        .filter(|last| last.publisher != stamp.publisher)
        .map(|_| "transfer".to_owned());

    index["formato"] = json!(FORMAT_LAYER);
    let index = canonical(&index).into_bytes();
    chain.generations.push(ChainEntry {
        generation: chain.generations.len() as u64 + 1,
        index: digest(&index),
        publisher: stamp.publisher.clone(),
        successor: stamp.successor.clone(),
        takeover,
    });
    // Nothing is written if the new entry would not be accepted by who receives it.
    check_generations(&chain)?;
    let chain_bytes = canonical(&serde_json::to_value(&chain)?).into_bytes();
    let manifest = LayerManifest {
        layer_format: 1,
        layer: stamp.layer.clone(),
        project,
        publisher: stamp.publisher.clone(),
        identity: "unverified".into(),
        generation: chain.generations.len() as u64,
        index: digest(&index),
        chain: digest(&chain_bytes),
        published_at: stamp.published_at.clone(),
        finding,
        finding_changed,
        successor: stamp.successor.clone(),
    };
    let manifest_bytes = canonical(&serde_json::to_value(&manifest)?).into_bytes();
    // The manifest goes last: until it is in place the folder is refused, never half read.
    replace(&index_path(root), &index)?;
    replace(&root.join(CHAIN), &chain_bytes)?;
    replace(&root.join(MANIFEST), &manifest_bytes)?;
    Ok(manifest)
}

fn replace(path: &Path, bytes: &[u8]) -> crate::Result<()> {
    let fresh = path.with_extension("json.new");
    std::fs::write(&fresh, bytes)?;
    std::fs::rename(&fresh, path)?;
    Ok(())
}
