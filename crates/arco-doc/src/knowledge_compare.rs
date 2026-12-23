//! K5a: a common comparison for E1 and E2, against machine-local operational digests.
use crate::KnowledgeImport;
use crate::Result;
use crate::knowledge::{attributes, canonical, entity_key, put_original};
use crate::knowledge_import::{
    External, original, properties_from_entry, read_knowledge, validate_entries,
};
use crate::knowledge_text::read_knowledge_text;
use arco_core::{KnowledgeAlignment, Vault};
use arco_proto::ReadContext;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeOutcome {
    Nuovo,
    Uguale,
    CambiatoNelFile,
    CambiatoNelVault,
    Conflitto,
}

#[derive(Debug, Clone, Serialize)]
pub struct ComparisonRow {
    pub chiave: String,
    pub esito: KnowledgeOutcome,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeProblem {
    pub chiave: Option<String>,
    pub motivo: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeComparison {
    pub progetto: String,
    pub cartella: &'static str,
    pub prova: bool,
    /// Fingerprints of the comparison inputs (visible keyed entries, not storage files).
    pub digest_vault: String,
    pub digest_base: String,
    pub nodi: Vec<ComparisonRow>,
    pub conflitti: usize,
    pub riferimenti_esterni: Vec<External>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problemi: Vec<KnowledgeProblem>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub versioni_superate: Vec<crate::SupersededCitation>,
    /// E-8a9a: the vault's and the folder's version of every key that diverged.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conflict_versions: Vec<Value>,
}

impl KnowledgeComparison {
    /// Human-readable counterpart of the same structured comparison, without another read.
    pub fn human_text(&self) -> String {
        let mut out = format!(
            "Progetto {}: {} nodi, {} conflitti.\n",
            self.progetto,
            self.nodi.len(),
            self.conflitti
        );
        for row in &self.nodi {
            let state = match row.esito {
                KnowledgeOutcome::Nuovo => "nuovo",
                KnowledgeOutcome::Uguale => "uguale",
                KnowledgeOutcome::CambiatoNelFile => "cambiato nel file",
                KnowledgeOutcome::CambiatoNelVault => "cambiato nel vault (conservato)",
                KnowledgeOutcome::Conflitto => "conflitto (non sovrascritto)",
            };
            out.push_str(&format!("{}: {state}\n", row.chiave));
        }
        for version in &self.versioni_superate {
            out.push_str(&format!("{} --{}--> {}: versione superata; chiave attiva {} (versione citata disponibile: {})\n",
                version.da,version.predicato,version.a,version.chiave_attiva,version.versione_citata_disponibile));
        }
        for problem in &self.problemi {
            out.push_str(&format!(
                "{}: {}\n",
                problem.chiave.as_deref().unwrap_or("Importazione"),
                problem.motivo
            ));
        }
        for edge in &self.riferimenti_esterni {
            out.push_str(&format!(
                "Riferimento esterno: {} --{}--> {}\n",
                edge.da, edge.predicato, edge.a
            ));
        }
        out
    }
}

pub(crate) fn outcome(
    base: Option<&[u8; 32]>,
    file: &[u8; 32],
    vault: Option<&[u8; 32]>,
) -> KnowledgeOutcome {
    match vault {
        None if base == Some(file) => KnowledgeOutcome::CambiatoNelVault,
        None if base.is_some() => KnowledgeOutcome::Conflitto,
        None => KnowledgeOutcome::Nuovo,
        Some(v) if v == file => KnowledgeOutcome::Uguale,
        Some(v) if Some(v) == base => KnowledgeOutcome::CambiatoNelFile,
        Some(_) if Some(file) == base => KnowledgeOutcome::CambiatoNelVault,
        Some(_) => KnowledgeOutcome::Conflitto,
    }
}

pub(crate) fn digests(entries: &BTreeMap<String, Value>) -> KnowledgeAlignment {
    entries
        .iter()
        .map(|(key, value)| {
            (
                key.clone(),
                *blake3::hash(canonical(value).as_bytes()).as_bytes(),
            )
        })
        .collect()
}

fn fingerprint(entries: &KnowledgeAlignment) -> String {
    let mut hash = blake3::Hasher::new();
    for (key, digest) in entries {
        hash.update(&(key.len() as u64).to_le_bytes());
        hash.update(key.as_bytes());
        hash.update(digest);
    }
    hash.finalize().to_hex().to_string()
}

pub(crate) fn folder(text: bool) -> &'static str {
    if text {
        "conoscenza/testo"
    } else {
        "conoscenza/arco"
    }
}

pub(crate) fn read(repo: &Path, text: bool) -> Result<(Value, BTreeMap<String, Value>)> {
    let (index, mut entries) = if text {
        read_knowledge_text(repo)
    } else {
        read_knowledge(repo)
    }?;
    normalize(&mut entries)?;
    Ok((index, entries))
}

/// The folder of a layer (`arco-conoscenza/3`), with the same checks and normal form.
pub(crate) fn read_layer(repo: &Path) -> Result<(Value, BTreeMap<String, Value>)> {
    let (index, mut entries) = crate::knowledge_import::read_layer_knowledge(repo)?;
    normalize(&mut entries)?;
    Ok((index, entries))
}

fn normalize(entries: &mut BTreeMap<String, Value>) -> Result<()> {
    // Relations and document links are sets. Reordering them in a text editor is not
    // a content change. Do not normalize original bytes (or their hashes) here.
    for (key, entry) in entries {
        let bytes = original(entry, key)?; // Check the original hash before changing its representation.
        put_original(entry, bytes);
        if entry["archi"].is_null() {
            entry["archi"] = Value::Array(vec![]);
        }
        let edges = entry
            .get_mut("archi")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| format!("\"{key}\": archi must be an array"))?;
        for edge in edges.iter_mut() {
            for name in ["predicato", "a"] {
                let normalized =
                    arco_core::canonical_label(crate::knowledge_import::text(edge, name, key)?);
                edge[name] = Value::String(normalized);
            }
            if let Some(document) = edge
                .get("citazione")
                .and_then(|c| c.get("documento"))
                .and_then(Value::as_str)
            {
                let normalized = arco_core::canonical_label(document);
                edge["citazione"]["documento"] = Value::String(normalized);
            }
            let props = properties_from_entry(key, edge)?;
            arco_core::validate_edge_properties(&props, !edge["citazione"].is_null())?;
            // The core stores costs as f32. Fingerprint what will actually be exported,
            // not the editor's f64 spelling (e.g. 0.3 versus its stored f32 value).
            edge["costo"] = serde_json::to_value(props.weight_cost)?;
            edge["attributi"] = attributes(&props.attrs_json);
        }
        edges.sort_by_cached_key(|e| {
            (
                e["predicato"].as_str().unwrap_or_default().to_owned(),
                e["a"].as_str().unwrap_or_default().to_owned(),
                canonical(e),
            )
        });
        edges.dedup_by(|a, b| canonical(a) == canonical(b));
        let mut logical = BTreeSet::new();
        for edge in edges {
            if !logical.insert((edge["predicato"].to_string(), edge["a"].to_string())) {
                return Err(format!("\"{key}\": conflicting duplicate edge").into());
            }
        }
        if let Some(links) = entry.get_mut("riferimenti").and_then(Value::as_object_mut) {
            if let Some(aliases) = links.get_mut("alias").and_then(Value::as_array_mut) {
                aliases.sort_by_cached_key(canonical);
                aliases.dedup();
            }
            if let Some(refs) = links.get_mut("a").and_then(Value::as_array_mut) {
                refs.sort_by_cached_key(|r| {
                    (
                        usize::from(r.get("documento").is_none()),
                        r["documento"]
                            .as_str()
                            .or(r["alias"].as_str())
                            .unwrap_or_default()
                            .to_owned(),
                        r["riga"].as_u64().unwrap_or_default(),
                        canonical(r),
                    )
                });
                refs.dedup();
            }
            if links.len() == 2
                && ["alias", "a"].iter().all(|k| {
                    links
                        .get(*k)
                        .and_then(Value::as_array)
                        .is_some_and(Vec::is_empty)
                })
            {
                entry.as_object_mut().unwrap().remove("riferimenti");
            }
        }
    }
    Ok(())
}

pub(crate) fn current(
    vault: &Vault,
    context: &ReadContext,
    project: &str,
    references: &[arco_core::KnowledgeReference],
) -> Result<(KnowledgeAlignment, BTreeSet<String>)> {
    match vault.project()? {
        Some(p) if p != project => {
            return Err("the vault and the folder have different projects".into());
        }
        None if vault.nodes_besides("arco-graph/")? == 0 => {
            return Ok((BTreeMap::new(), BTreeSet::new()));
        }
        _ => {}
    }
    let (data, problems) = crate::knowledge_pending::collect(vault, context, true, 0, references)?;
    if let Some(p) = problems.first() {
        return Err(p.motivo.clone().into());
    }
    let entries = data
        .files
        .into_iter()
        .map(|(key, (_, value))| (key, value))
        .collect();
    Ok((digests(&entries), data.known_keys))
}

fn external(
    project: &str,
    entries: &BTreeMap<String, Value>,
    mut known: BTreeSet<String>,
) -> Vec<External> {
    known.extend(entries.keys().cloned());
    // Corpus entities are recreated by their documents, not separate files.
    for entry in entries.values() {
        for claim in entry["affermazioni"].as_array().into_iter().flatten() {
            for name in ["soggetto", "oggetto"] {
                if let (Some(kind), Some(name)) =
                    (claim[name]["tipo"].as_str(), claim[name]["nome"].as_str())
                {
                    known.insert(entity_key(project, kind, name));
                }
            }
        }
        if let (Some(kind), Some(name)) = (
            entry["campi"]["soggetto"]["tipo"].as_str(),
            entry["campi"]["soggetto"]["nome"].as_str(),
        ) {
            known.insert(entity_key(project, kind, name));
        }
    }
    let mut missing = BTreeSet::new();
    for (key, entry) in entries {
        for edge in entry["archi"].as_array().into_iter().flatten() {
            if let Some(pred) = edge["predicato"].as_str() {
                for to in [edge["a"].as_str(), edge["citazione"]["documento"].as_str()]
                    .into_iter()
                    .flatten()
                    .filter(|to| !known.contains(*to))
                {
                    missing.insert(External {
                        da: key.clone(),
                        predicato: pred.into(),
                        a: to.into(),
                    });
                }
            }
        }
    }
    missing.into_iter().collect()
}

pub(crate) fn compare(
    project: &str,
    text: bool,
    entries: &BTreeMap<String, Value>,
    base: &KnowledgeAlignment,
    now: &KnowledgeAlignment,
    known: BTreeSet<String>,
) -> KnowledgeComparison {
    let incoming = digests(entries);
    let rows: Vec<_> = incoming
        .iter()
        .map(|(key, digest)| ComparisonRow {
            chiave: key.clone(),
            esito: outcome(base.get(key), digest, now.get(key)),
        })
        .collect();
    KnowledgeComparison {
        progetto: project.into(),
        cartella: folder(text),
        prova: true,
        digest_vault: fingerprint(now),
        digest_base: fingerprint(base),
        conflitti: rows
            .iter()
            .filter(|r| r.esito == KnowledgeOutcome::Conflitto)
            .count(),
        nodi: rows,
        riferimenti_esterni: external(project, entries, known),
        problemi: Vec::new(),
        versioni_superate: vec![],
        conflict_versions: vec![],
    }
}

/// A read-only comparison. Missing operational state is not manufactured by reading it.
pub fn compare_knowledge(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    text: bool,
    operational: Option<&Vault>,
) -> Result<KnowledgeComparison> {
    if operational.is_some_and(|op| std::ptr::eq(vault, op)) {
        return Err("the operational vault must differ from the shared vault".into());
    }
    let (index, entries) = read(repo, text)?;
    let project = index["progetto"]
        .as_str()
        .ok_or("indice.json needs progetto")?;
    let base = operational
        .map(|v| v.knowledge_state(project))
        .transpose()?
        .unwrap_or_default();
    let choice = Default::default();
    let plan =
        crate::knowledge_apply::plan(vault, context, 0, &index, &entries, &base, text, &choice)?;
    Ok(plan.comparison)
}

/// A missing shared vault is an empty comparison input, not a reason to create a database.
pub fn compare_knowledge_missing(
    repo: &Path,
    text: bool,
    operational: Option<&Vault>,
) -> Result<KnowledgeComparison> {
    compare_knowledge_missing_for(
        repo,
        text,
        operational,
        &ReadContext {
            max_ring: arco_proto::AccessRing::Operational,
            allowed_scopes: vec![],
        },
    )
}

/// Missing-vault comparison with the real session's classification ceiling.
pub fn compare_knowledge_missing_for(
    repo: &Path,
    text: bool,
    operational: Option<&Vault>,
    context: &ReadContext,
) -> Result<KnowledgeComparison> {
    let (index, mut entries) = read(repo, text)?;
    let project = index["progetto"]
        .as_str()
        .ok_or("indice.json needs progetto")?;
    arco_core::check_project_name(project)?;
    let base = operational
        .map(|v| v.knowledge_state(project))
        .transpose()?
        .unwrap_or_default();
    crate::knowledge_pending::bind_hashes(
        None,
        context,
        0,
        project,
        &mut entries,
        &base.references,
    )?;
    validate_entries(None, context, &index, &entries)?;
    let mut result = compare(
        project,
        text,
        &entries,
        &base.alignment,
        &BTreeMap::new(),
        BTreeSet::new(),
    );
    result.versioni_superate =
        crate::knowledge_pending::superseded(None, context, 0, project, &entries)?;
    Ok(result)
}

/// Compatibility SDK result. Use sync_knowledge to retain a structured report on
/// conflicts or a failure to confirm the operational base after the shared merge.
pub fn import_knowledge_with_alignment(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    text: bool,
    operational: &Vault,
    by: &str,
) -> Result<KnowledgeImport> {
    let report = crate::sync_knowledge(vault, context, repo, text, operational, by)?;
    if report.confronto.conflitti > 0 || report.errore.is_some() {
        return Err(format!(
            "knowledge synchronization incomplete; applied={}, conflicts={}, problem={:?}",
            report.applicato, report.confronto.conflitti, report.errore
        )
        .into());
    }
    Ok(report.risultato)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_previously_known_node_missing_from_the_vault_is_not_a_new_node_to_resurrect() {
        let base = [1; 32];
        assert_eq!(
            outcome(Some(&base), &base, None),
            KnowledgeOutcome::CambiatoNelVault
        );
        assert_eq!(
            outcome(Some(&base), &[2; 32], None),
            KnowledgeOutcome::Conflitto
        );
        assert_eq!(outcome(None, &base, None), KnowledgeOutcome::Nuovo);
    }
}
