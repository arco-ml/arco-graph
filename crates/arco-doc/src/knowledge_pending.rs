//! Operational relation intents projected into the existing portable E1/E2 shape.
use crate::knowledge::{ExportData, attributes, canonical, collect_knowledge_on, write_knowledge};
use crate::knowledge_import::{number, properties_from_entry, text};
use crate::knowledge_text::write_knowledge_text;
use crate::{KnowledgeExport, KnowledgeProblem, Result};
use arco_core::{KnowledgeCitation, KnowledgeReference, Vault};
use arco_proto::{BranchId, ReadContext};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SupersededCitation {
    pub esito: &'static str,
    pub da: String,
    pub predicato: String,
    pub a: String,
    pub documento: String,
    pub blake3_citato: String,
    pub chiave_attiva: String,
    pub blake3_attivo: String,
    pub versione_citata_disponibile: bool,
}

pub(crate) fn superseded(
    vault: Option<&Vault>,
    context: &ReadContext,
    branch: BranchId,
    project: &str,
    entries: &BTreeMap<String, Value>,
) -> Result<Vec<SupersededCitation>> {
    let view = vault
        .map(|v| v.snapshot_for(branch, None, context))
        .transpose()?;
    let mut notes = vec![];
    for (source, entry) in entries {
        for edge in entry["archi"].as_array().into_iter().flatten() {
            let c = &edge["citazione"];
            let (Some(key), Some(wanted)) = (c["documento"].as_str(), c["blake3"].as_str()) else {
                continue;
            };
            let active = if let Some(doc) = entries
                .get(key)
                .filter(|e| e["tipo"] == crate::knowledge::DOCUMENT)
            {
                Some(text(doc, "blake3", key)?.to_owned())
            } else if let Some(view) = &view
                && let Some(doc) =
                    view.corpus_document(&crate::knowledge::local_document_key(project, key))?
            {
                view.node(doc.uid)?
                    .map(|n| blake3::Hash::from_bytes(n.raw_blob_id).to_hex().to_string())
            } else {
                None
            };
            if let Some(active) = active.filter(|h| h != wanted) {
                notes.push(SupersededCitation {
                    esito: "versione_superata",
                    da: source.clone(),
                    predicato: text(edge, "predicato", source)?.into(),
                    a: text(edge, "a", source)?.into(),
                    documento: key.into(),
                    blake3_citato: wanted.into(),
                    chiave_attiva: key.into(),
                    blake3_attivo: active,
                    versione_citata_disponibile: if let Some(vault) = vault {
                        resolve_citation(vault, context, branch, project, c)?.is_some()
                    } else {
                        false
                    },
                });
            }
        }
    }
    notes.sort_by(|a, b| {
        (&a.da, &a.predicato, &a.a, &a.documento).cmp(&(&b.da, &b.predicato, &b.a, &b.documento))
    });
    notes.dedup();
    Ok(notes)
}
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) fn value(reference: &KnowledgeReference) -> Result<Value> {
    let mut value = json!({"predicato":reference.predicate,"a":reference.target,
        "stato":reference.properties.status,"costo":reference.properties.weight_cost,
        "confidenza":reference.properties.confidence,"attributi":attributes(&reference.properties.attrs_json)});
    if let Some(c) = &reference.citation {
        value["citazione"] = json!({"documento":c.document,"righe":[c.first,c.last]});
        if let Some(hash) = c.blake3 {
            value["citazione"]["blake3"] =
                json!(blake3::Hash::from_bytes(hash).to_hex().to_string());
        }
    }
    Ok(value)
}

/// A legacy unbound intent can acquire its first explicit content hash. Other
/// fields (including an approval and its line range) must remain unchanged.
pub(crate) fn same_intent(old: &Value, new: &Value) -> bool {
    let mut enriched = new.clone();
    if old["citazione"].is_object()
        && old["citazione"]["blake3"].is_null()
        && let Some(c) = enriched.get_mut("citazione").and_then(Value::as_object_mut)
    {
        c.remove("blake3");
    }
    canonical(old) == canonical(&enriched)
}

pub(crate) fn reference(source: &str, edge: &Value) -> Result<KnowledgeReference> {
    let citation = if edge["citazione"].is_null() {
        None
    } else {
        let c = &edge["citazione"];
        Some(KnowledgeCitation {
            document: text(c, "documento", source)?.into(),
            first: u32::try_from(number(&c["righe"][0], "first", source)?)?,
            last: u32::try_from(number(&c["righe"][1], "last", source)?)?,
            blake3: crate::knowledge_import::citation_hash(c)?,
        })
    };
    Ok(KnowledgeReference {
        source: source.into(),
        predicate: text(edge, "predicato", source)?.into(),
        target: text(edge, "a", source)?.into(),
        properties: properties_from_entry(source, edge)?,
        citation,
    })
}

/// Bind missing legacy pins at their first known content, preferring an already
/// recorded intent/citation over a newer active document with the same key.
pub(crate) fn bind_hashes(
    vault: Option<&Vault>,
    context: &ReadContext,
    branch: BranchId,
    project: &str,
    entries: &mut BTreeMap<String, Value>,
    references: &[KnowledgeReference],
) -> Result<()> {
    let provided: BTreeMap<_, _> = entries
        .iter()
        .filter(|(_, e)| e["tipo"] == crate::knowledge::DOCUMENT)
        .map(|(key, e)| {
            Ok((
                key.clone(),
                *blake3::hash(&crate::knowledge_import::original(e, key)?).as_bytes(),
            ))
        })
        .collect::<Result<_>>()?;
    let view = vault
        .map(|v| v.snapshot_for(branch, None, context))
        .transpose()?;
    let identities = view
        .as_ref()
        .map(|v| crate::knowledge_apply::identities(v, project))
        .transpose()?;
    for (key, entry) in entries {
        for edge in entry
            .get_mut("archi")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if edge["citazione"].is_null() {
                continue;
            }
            let mut hash = crate::knowledge_import::citation_hash(&edge["citazione"])?;
            let document = text(&edge["citazione"], "documento", key)?.to_owned();
            if hash.is_none() {
                hash = references
                    .iter()
                    .find(|r| {
                        r.source == *key
                            && edge["predicato"] == r.predicate
                            && edge["a"] == r.target
                            && r.citation.as_ref().is_some_and(|c| c.document == document)
                    })
                    .and_then(|r| r.citation.as_ref().and_then(|c| c.blake3));
            }
            if hash.is_none()
                && let (Some(view), Some((uids, _, native))) = (&view, &identities)
                && let (Some(source), Some(target)) =
                    (uids.get(key), edge["a"].as_str().and_then(|k| uids.get(k)))
                && let Some(old) = native.edges.iter().find(|e| {
                    e.source == *source && e.target == *target && edge["predicato"] == e.predicate
                })
                && let Some(c) = &old.citation
                && let Some(version) = view.cited_document_version(c)?
                && crate::knowledge::document_key(project, &version.key) == document
            {
                hash = Some(version.blake3);
            }
            let unbound = references.iter().any(|r| {
                r.source == *key
                    && edge["predicato"] == r.predicate
                    && edge["a"] == r.target
                    && r.citation
                        .as_ref()
                        .is_some_and(|c| c.document == document && c.blake3.is_none())
            });
            if hash.is_none() && !unbound {
                hash = provided.get(&document).copied();
            }
            if hash.is_none()
                && !unbound
                && let Some(view) = &view
                && let Some(doc) =
                    view.corpus_document(&crate::knowledge::local_document_key(project, &document))?
                && let Some(node) = view.node(doc.uid)?
            {
                hash = Some(node.raw_blob_id);
            }
            if let Some(hash) = hash {
                edge["citazione"]["blake3"] =
                    json!(blake3::Hash::from_bytes(hash).to_hex().to_string());
            }
        }
    }
    Ok(())
}

pub(crate) fn resolve_citation(
    vault: &Vault,
    context: &ReadContext,
    branch: BranchId,
    project: &str,
    citation: &Value,
) -> Result<Option<arco_core::DocumentVersion>> {
    let key =
        crate::knowledge::local_document_key(project, text(citation, "documento", "citation")?);
    let view = vault.snapshot_for(branch, None, context)?;
    let Some(hash) = crate::knowledge_import::citation_hash(citation)? else {
        return Ok(None);
    };
    Ok(view.corpus_document_version(&key, &hash)?)
}

/// Shared bytes/edges that can exist with the available endpoints. Operational
/// intents are compared separately; an unavailable endpoint never creates a node.
pub(crate) fn projection(
    entry: &Value,
    available: &std::collections::BTreeSet<String>,
    versions: &std::collections::BTreeSet<(String, String)>,
) -> Value {
    let mut copy = entry.clone();
    if let Some(edges) = copy.get_mut("archi").and_then(Value::as_array_mut) {
        edges.retain(|e| {
            e["a"].as_str().is_some_and(|k| available.contains(k))
                && (e["citazione"].is_null()
                    || e["citazione"]["documento"]
                        .as_str()
                        .zip(e["citazione"]["blake3"].as_str())
                        .is_some_and(|(key, hash)| versions.contains(&(key.into(), hash.into()))))
        });
    }
    copy
}

pub(crate) fn known_versions(
    vault: &Vault,
    context: &ReadContext,
    branch: BranchId,
    project: &str,
    entries: &BTreeMap<String, Value>,
    provided: bool,
) -> Result<std::collections::BTreeSet<(String, String)>> {
    let mut versions = std::collections::BTreeSet::new();
    for entry in entries.values() {
        for edge in entry["archi"].as_array().into_iter().flatten() {
            let c = &edge["citazione"];
            if let (Some(key), Some(hash)) = (c["documento"].as_str(), c["blake3"].as_str())
                && (resolve_citation(vault, context, branch, project, c)?.is_some()
                    || (provided
                        && entries.get(key).is_some_and(|d| {
                            d["tipo"] == crate::knowledge::DOCUMENT && d["blake3"] == hash
                        })))
            {
                versions.insert((key.into(), hash.into()));
            }
        }
    }
    Ok(versions)
}

pub(crate) fn remaining(
    vault: &Vault,
    context: &ReadContext,
    project: &str,
    intents: Vec<KnowledgeReference>,
) -> Result<Vec<KnowledgeReference>> {
    let view = vault.snapshot_for(0, None, context)?;
    let (uids, _, native) = crate::knowledge_apply::identities(&view, project)?;
    let mut pending = vec![];
    for reference in intents {
        let matched = if let (Some(source), Some(target)) =
            (uids.get(&reference.source), uids.get(&reference.target))
        {
            if let Some(e) = native.edges.iter().find(|e| {
                e.source == *source && e.target == *target && e.predicate == reference.predicate
            }) {
                crate::knowledge_apply::same_properties(&e.properties, &reference.properties)
                    && match (&e.citation, &reference.citation) {
                        (None, None) => true,
                        (Some(actual), Some(wanted)) => {
                            view.cited_document_version(actual)?.is_some_and(|v| {
                                crate::knowledge::document_key(project, &v.key) == wanted.document
                                    && wanted.blake3 == Some(v.blake3)
                                    && actual.lines.first == wanted.first
                                    && actual.lines.last == wanted.last
                            })
                        }
                        _ => false,
                    }
            } else {
                false
            }
        } else {
            false
        };
        if !matched {
            pending.push(reference);
        }
    }
    pending.sort_by(|a, b| {
        (&a.source, &a.predicate, &a.target).cmp(&(&b.source, &b.predicate, &b.target))
    });
    Ok(pending)
}

pub(crate) fn validate_citation(
    vault: Option<&Vault>,
    context: &ReadContext,
    branch: BranchId,
    project: &str,
    relation: &KnowledgeReference,
    planned: &BTreeMap<String, Value>,
) -> Result<()> {
    let Some(c) = &relation.citation else {
        return Ok(());
    };
    if c.blake3.is_none() {
        return Ok(());
    }
    let wanted = c.blake3;
    let provided = planned.get(&c.document);
    if provided.is_some_and(|e| e["tipo"] != crate::knowledge::DOCUMENT) {
        return Err("pending citation source is not a document".into());
    }
    let bytes = if let Some(entry) = provided.filter(|e| {
        wanted.is_none_or(|h| e["blake3"] == blake3::Hash::from_bytes(h).to_hex().to_string())
    }) {
        if entry["tipo"] != crate::knowledge::DOCUMENT {
            return Err("pending citation source is not a document".into());
        }
        Some(crate::knowledge_import::original(entry, &c.document)?)
    } else if let Some(vault) = vault {
        let view = vault.snapshot_for(branch, None, context)?;
        if let Some(pin) = resolve_citation(
            vault,
            context,
            branch,
            project,
            &value(relation)?["citazione"],
        )? {
            vault
                .snapshot_for(pin.branch, Some(pin.revision), context)?
                .original(pin.uid)?
        } else {
            if view.node_by_key(&c.document)?.is_some() {
                return Err("pending citation source is not a document".into());
            }
            None
        }
    } else {
        None
    };
    if let Some(bytes) = bytes {
        let lines = std::str::from_utf8(&bytes)
            .map_err(|_| "source document must be UTF-8")?
            .lines()
            .count();
        if c.first == 0 || c.last < c.first || c.last as usize > lines {
            return Err("pending citation line range is outside the document".into());
        }
    }
    Ok(())
}

pub(crate) fn overlay(
    entries: &mut BTreeMap<String, Value>,
    references: &[KnowledgeReference],
) -> Result<Vec<KnowledgeProblem>> {
    let mut problems = vec![];
    for relation in references {
        let Some(entry) = entries.get_mut(&relation.source) else {
            continue;
        };
        let proposed = value(relation)?;
        let edges = entry["archi"].as_array_mut().ok_or("entry needs archi")?;
        if let Some(actual) = edges
            .iter()
            .find(|e| e["predicato"] == relation.predicate && e["a"] == relation.target)
        {
            if !same_intent(&proposed, actual) {
                problems.push(KnowledgeProblem {
                    chiave: Some(relation.source.clone()),
                    motivo: format!(
                        "pending reference conflicts with current edge {} -> {}",
                        relation.predicate, relation.target
                    ),
                });
            }
        } else {
            edges.push(proposed);
            edges.sort_by_cached_key(|e| {
                (
                    e["predicato"].as_str().unwrap_or_default().to_owned(),
                    e["a"].as_str().unwrap_or_default().to_owned(),
                    canonical(e),
                )
            });
        }
    }
    Ok(problems)
}

pub(crate) fn collect(
    vault: &Vault,
    context: &ReadContext,
    names: bool,
    branch: BranchId,
    references: &[KnowledgeReference],
) -> Result<(ExportData, Vec<KnowledgeProblem>)> {
    let mut data = if branch == 0 {
        crate::knowledge::collect_knowledge(vault, context, names)?
    } else {
        collect_knowledge_on(vault, context, names, branch)?
    };
    let mut entries = data
        .files
        .iter()
        .map(|(key, (_, v))| (key.clone(), v.clone()))
        .collect();
    let problems = overlay(&mut entries, references)?;
    bind_hashes(
        Some(vault),
        context,
        branch,
        data.report.progetto.as_str(),
        &mut entries,
        references,
    )?;
    for (key, value) in entries {
        data.files.get_mut(&key).ok_or("missing collected entry")?.1 = value;
    }
    data.report.archi = data
        .files
        .values()
        .map(|(_, v)| v["archi"].as_array().map_or(0, Vec::len))
        .sum();
    let entries = data
        .files
        .iter()
        .map(|(key, (_, v))| (key.clone(), v.clone()))
        .collect();
    data.report.versioni_superate = superseded(
        Some(vault),
        context,
        branch,
        &data.report.progetto,
        &entries,
    )?;
    Ok((data, problems))
}

/// Explicit operational overlay. Without it the legacy export still reports only
/// materialized shared data; an absent operational state is never manufactured.
#[allow(clippy::too_many_arguments)]
pub fn export_knowledge_with_operational(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    is_text: bool,
    operational: Option<&Vault>,
    names: bool,
    declared: &[crate::DeclaredSecret],
    // Keys a copy of a layer took out of itself: their retirement is local, so the folder
    // carries neither it nor the mark of their return.
    unseen: &std::collections::BTreeSet<String>,
    // G8: fields of the layer that hold proper names.
    proper: &[String],
) -> Result<KnowledgeExport> {
    if operational.is_some_and(|op| std::ptr::eq(vault, op)) {
        return Err("the operational vault must differ from the shared vault".into());
    }
    let project = vault.project()?.ok_or("the vault has no project")?;
    let state = operational
        .map(|op| op.knowledge_state(&project))
        .transpose()?
        .unwrap_or_default();
    let (mut data, problems) = collect(vault, context, names, 0, &state.references)?;
    data.declared = declared.to_vec();
    data.proper = proper.to_vec();
    data.retired.retain(|(key, _)| !unseen.contains(key));
    data.restored.retain(|key| !unseen.contains(key));
    if let Some(p) = problems.first() {
        return Err(format!("{}: {}", p.chiave.as_deref().unwrap_or("import"), p.motivo).into());
    }
    if is_text {
        write_knowledge_text(data, repo)
    } else {
        write_knowledge(data, repo)
    }
}

/// G9: writes under `repo`, in the format of the shared folder, only the notes `asked` of
/// `vault`. A note is named by its key in the folder or by the key of its document. The
/// forbidden texts are looked for in these notes only. Returns their keys in the folder.
pub fn export_notes(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    asked: &[String],
    declared: &[crate::DeclaredSecret],
    proper: &[String],
) -> Result<Vec<String>> {
    let project = vault.project()?.ok_or("the vault has no project")?;
    let (mut data, problems) = collect(vault, context, false, 0, &[])?;
    let mut keys = std::collections::BTreeSet::new();
    for name in asked {
        let document = crate::document_key(&project, name);
        let held = [name, &document].into_iter().find(|key| {
            data.files.contains_key(*key) || data.retired.iter().any(|(k, _)| k == *key)
        });
        keys.insert(
            held.ok_or_else(|| format!("layer_config: no note {name} in the notebook"))?
                .clone(),
        );
    }
    if let Some(p) = problems
        .iter()
        .find(|p| p.chiave.as_ref().is_some_and(|key| keys.contains(key)))
    {
        return Err(format!("{}: {}", p.chiave.as_deref().unwrap_or_default(), p.motivo).into());
    }
    data.files.retain(|key, _| keys.contains(key));
    data.retired.retain(|(key, _)| keys.contains(key));
    data.restored.retain(|key| keys.contains(key));
    data.sequences.clear();
    data.declared = declared.to_vec();
    data.proper = proper.to_vec();
    write_knowledge(data, repo)?;
    Ok(keys.into_iter().collect())
}
