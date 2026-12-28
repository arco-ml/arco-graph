//! K5b2: one read-only plan, then a waiting branch and a guarded merge.
use crate::knowledge_compare::ComparisonRow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use arco_core::{Expected, GraphSnapshot, KnowledgeState, NativeSnapshot, Vault};
use arco_proto::{
    AccessRing, BranchId, BranchPolicy, BranchState, Endpoint, EpistemicStatus, GraphBatch,
    LineRange, NewEdge, ReadContext, ScopeId, SourcedBatch, SourcedEdge, Uid,
};
use serde::Serialize;
use serde_json::Value;

use crate::knowledge::{
    DOCUMENT, RESERVED, attributes, canonical, collect_knowledge_on, document_key, entity_key,
    local_document_key,
};
use crate::knowledge_compare::{KnowledgeProblem, compare, current, digests, folder, read};
use crate::knowledge_import::{
    External, STAGING, document_from_entry, native_from_entry, number, parsed,
    properties_from_entry, text, validate_entries,
};
use crate::{KnowledgeComparison, KnowledgeImport, KnowledgeOutcome, Result};

#[derive(Debug, Serialize)]
pub struct KnowledgeSync {
    #[serde(flatten)]
    pub risultato: KnowledgeImport,
    pub confronto: KnowledgeComparison,
    pub applicato: bool,
    pub base_confermata: bool,
    /// True when a storage error prevents determining whether the shared operation committed.
    pub esito_incerto: bool,
    pub ramo_attesa: Option<BranchId>,
    /// One waiting branch `conflitto/<key>` for each key that diverged on both sides (S5).
    pub rami_conflitto: Vec<ConflictBranch>,
    pub riferimenti_conservati: Option<usize>,
    pub errore: Option<String>,
    pub testo: String,
}

#[derive(Debug, Serialize)]
pub struct ConflictBranch {
    pub chiave: String,
    pub ramo: BranchId,
}

/// Note of a conflict branch that holds the whole incoming version.
const CONFLICT_READY: &str = "Versione in arrivo completa";
/// Outcome of a conflict branch this module could not prepare: it is not a choice of the user.
const CONFLICT_FAILED: &str = "Ramo di conflitto non preparato";

fn conflict_name(key: &str) -> String {
    format!("conflitto/{key}")
}

/// Ties a conflict branch to the exact incoming version it was made for.
/// The node a key of the folder names here, retired or not: a keyed node, or a document.
fn known_uid(view: &GraphSnapshot<'_>, project: &str, key: &str) -> Result<Option<Uid>> {
    if let Some(uid) = view.node_by_key(key)? {
        return Ok(Some(uid));
    }
    let name = local_document_key(project, key);
    if name.starts_with(RESERVED) || document_key(project, &name) != key {
        return Ok(None);
    }
    Ok(view.document_uid(&name)?)
}

fn retirement(key: &str) -> Value {
    serde_json::json!({"chiave": key, "stato": crate::knowledge::RETIRED})
}

/// The retirement as a folder holds it, with when it was made.
fn retirement_at(key: &str, when: &Value) -> Value {
    let mut entry = retirement(key);
    entry["quando"] = when.clone();
    entry
}

/// Beside the alignment of a retired key: which retirement was answered.
fn answered_key(key: &str) -> String {
    format!("~ritiro/{key}")
}

fn answered_digest(when: &Value) -> [u8; 32] {
    *blake3::hash(when.to_string().as_bytes()).as_bytes()
}

fn retirement_digest(key: &str) -> [u8; 32] {
    *blake3::hash(canonical(&retirement(key)).as_bytes()).as_bytes()
}

fn conflict_premise(key: &str, entry: &Value) -> String {
    let one = BTreeMap::from([(key.to_owned(), entry.clone())]);
    format!("versione in arrivo {:?}", digests(&one).get(key))
}

struct Sequence {
    name: String,
    last: u64,
    rows: Vec<(u64, String)>,
}

/// E-8a9a: how an import treats a key that diverged, as git would.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportMode {
    /// Nothing is written while a conflict has no choice; it waits on `conflitto/<key>` (K7).
    #[default]
    Merge,
    /// Apply what has no conflict and keep the vault's version of the rest.
    Ours,
    /// Take the folder's version of every conflict.
    Theirs,
    /// Write on a waiting branch only: review it with `branch_control`, then merge or discard.
    Branch,
}

#[derive(Clone, Debug, Default)]
pub struct ImportChoice {
    pub mode: ImportMode,
    /// `merge` only: the choice for one key, `true` takes the folder.
    pub takes: BTreeMap<String, bool>,
}

impl ImportChoice {
    fn theirs(&self, key: &str) -> Option<bool> {
        match self.mode {
            ImportMode::Merge => self.takes.get(key).copied(),
            ImportMode::Ours => Some(false),
            ImportMode::Theirs | ImportMode::Branch => Some(true),
        }
    }
}

pub(crate) struct ImportPlan {
    pub comparison: KnowledgeComparison,
    scopes: BTreeMap<String, ScopeId>,
    selected: BTreeSet<String>,
    sequences: Vec<Sequence>,
    needs_write: bool,
    edge_entries: BTreeMap<String, Value>,
    entries: BTreeMap<String, Value>,
    /// Keys that diverged on both sides, with nothing else blocking them.
    diverged: Vec<String>,
    /// Keys whose incoming version was already discarded: the vault's version stands.
    kept: BTreeSet<String>,
    /// K7: nodes to retire: unchanged here since the last alignment, retired in the folder.
    retire: BTreeMap<String, Uid>,
    /// Retirements that diverged: they wait on a conflict branch like any diverged key.
    retire_waiting: BTreeMap<String, Uid>,
    stamps: BTreeMap<String, Value>,
    /// Retired here by an import, back in the folder: restored before being written.
    revive: BTreeMap<String, Uid>,
    /// The same, when it takes a choice: restored on the conflict branch only.
    revive_waiting: BTreeMap<String, Uid>,
    /// Retirements this vault now agrees with, or answered: the next alignment records them.
    retired_seen: BTreeMap<String, Value>,
    /// Edges that wait with a restored node, on its conflict branch: node, source, edges.
    with_node: BTreeMap<String, BTreeMap<String, Vec<Value>>>,
    /// Keys changed only here whose conflict is on edges: their branch adds those and no more.
    edges_only: BTreeMap<String, Vec<Value>>,
}

fn accepted(outcome: KnowledgeOutcome) -> bool {
    matches!(
        outcome,
        KnowledgeOutcome::Nuovo | KnowledgeOutcome::Uguale | KnowledgeOutcome::CambiatoNelFile
    )
}

fn changed(outcome: KnowledgeOutcome) -> bool {
    matches!(
        outcome,
        KnowledgeOutcome::Nuovo | KnowledgeOutcome::CambiatoNelFile
    )
}

pub(crate) fn same_properties(
    a: &arco_proto::EdgeProperties,
    b: &arco_proto::EdgeProperties,
) -> bool {
    a.status == b.status
        && a.confidence == b.confidence
        && a.weight_cost == b.weight_cost
        && canonical(&attributes(&a.attrs_json)) == canonical(&attributes(&b.attrs_json))
}

fn conflict(comparison: &mut KnowledgeComparison, key: &str, reason: &str) {
    if !comparison.nodi.iter().any(|r| r.chiave == key) {
        comparison
            .nodi
            .push(crate::knowledge_compare::ComparisonRow {
                chiave: key.into(),
                esito: KnowledgeOutcome::Conflitto,
            });
    }
    if let Some(row) = comparison.nodi.iter_mut().find(|r| r.chiave == key) {
        row.esito = KnowledgeOutcome::Conflitto;
        if !comparison
            .problemi
            .iter()
            .any(|p| p.chiave.as_deref() == Some(key) && p.motivo == reason)
        {
            comparison.problemi.push(KnowledgeProblem {
                chiave: Some(key.into()),
                motivo: reason.into(),
            });
        }
    }
}

type IdentityView = (BTreeMap<String, Uid>, BTreeMap<Uid, String>, NativeSnapshot);

pub(crate) fn identities(view: &GraphSnapshot<'_>, project: &str) -> Result<IdentityView> {
    let native = view.native_snapshot()?;
    let mut keys = native.keys.clone();
    for doc in view.corpus_documents()? {
        if doc.key.starts_with(RESERVED) {
            continue;
        }
        keys.insert(doc.uid, document_key(project, &doc.key));
        for claim in &doc.claims {
            for (uid, named) in [
                (claim.subject_uid, &claim.subject),
                (claim.object_uid, &claim.object),
            ] {
                keys.entry(uid)
                    .or_insert_with(|| entity_key(project, &named.kind, &named.name));
            }
        }
        if let Some((uid, fields)) = view.document_subject(doc.uid)? {
            keys.entry(uid)
                .or_insert_with(|| entity_key(project, &fields.subject.kind, &fields.subject.name));
        }
    }
    let mut by_key = BTreeMap::new();
    for (uid, key) in &keys {
        if by_key
            .insert(key.clone(), *uid)
            .is_some_and(|old| old != *uid)
        {
            return Err("visible nodes have an ambiguous stable key".into());
        }
    }
    Ok((by_key, keys, native))
}

fn document_content(vault: &Vault, project: &str, key: &str, entry: &Value) -> Result<String> {
    let name = text(entry, "scope", key)?;
    let scope = if name == "global" {
        0
    } else {
        vault.find_scope(name)?.ok_or("unknown document scope")?
    };
    let mut write = document_from_entry(project, key, entry, scope)?;
    let mut links = write.links.take().unwrap_or_default();
    links.aliases.sort();
    links.aliases.dedup();
    links.references.sort();
    links.references.dedup();
    Ok(format!("{:?}|{:?}|{:?}", write.input, write.fields, links))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan(
    vault: &Vault,
    context: &ReadContext,
    branch: BranchId,
    index: &Value,
    entries: &BTreeMap<String, Value>,
    state: &KnowledgeState,
    is_text: bool,
    choice: &ImportChoice,
) -> Result<ImportPlan> {
    let project = text(index, "progetto", "indice.json")?;
    let mut normalized = entries.clone();
    crate::knowledge_pending::bind_hashes(
        Some(vault),
        context,
        branch,
        project,
        &mut normalized,
        &state.references,
    )?;
    let entries = &normalized;
    let scopes = validate_entries(Some(vault), context, index, entries)?;
    let (now, known) = if vault.project()?.is_none() && vault.nodes_besides(RESERVED)? == 0 {
        (BTreeMap::new(), BTreeSet::new())
    } else {
        if vault.project()?.as_deref() != Some(project) {
            return Err("the vault and the folder have different projects".into());
        }
        let data = collect_knowledge_on(vault, context, true, branch)?;
        (
            data.files
                .into_iter()
                .map(|(key, (_, value))| (key, value))
                .collect(),
            data.known_keys,
        )
    };
    let actual_now = now.clone();
    let mut now = now;
    let pending_problems = crate::knowledge_pending::overlay(&mut now, &state.references)?;
    crate::knowledge_pending::bind_hashes(
        Some(vault),
        context,
        branch,
        project,
        &mut now,
        &state.references,
    )?;
    let mut comparison = compare(
        project,
        is_text,
        entries,
        &state.alignment,
        &digests(&now),
        known,
    );
    let mut kept = BTreeSet::new();
    if comparison
        .nodi
        .iter()
        .any(|r| r.esito == KnowledgeOutcome::Conflitto)
    {
        let discarded: BTreeSet<_> = vault
            .branches_for(context)?
            .into_iter()
            .filter(|b| b.state == BranchState::Discarded && b.outcome_note != CONFLICT_FAILED)
            .map(|b| (b.name, b.premise))
            .collect();
        for row in comparison
            .nodi
            .iter_mut()
            .filter(|r| r.esito == KnowledgeOutcome::Conflitto)
        {
            if now.contains_key(&row.chiave)
                && let Some(entry) = entries.get(&row.chiave)
                && discarded.contains(&(
                    conflict_name(&row.chiave),
                    conflict_premise(&row.chiave, entry),
                ))
            {
                row.esito = KnowledgeOutcome::CambiatoNelVault;
                kept.insert(row.chiave.clone());
            }
        }
    }
    for problem in pending_problems {
        if let Some(key) = &problem.chiave {
            conflict(&mut comparison, key, &problem.motivo);
        } else {
            comparison.problemi.push(problem);
        }
    }
    if branch == 0 {
        for stopped in vault
            .branches_for(context)?
            .into_iter()
            .filter(|b| b.name == STAGING && b.state == BranchState::Active)
        {
            comparison.problemi.push(KnowledgeProblem { chiave: None,
                motivo: format!("an earlier import stopped halfway: branch {}, discard it with branch_control discard", stopped.branch_id) });
        }
    }
    let view = vault.snapshot_for(branch, None, context)?;
    let (uids, keys, native) = identities(&view, project)?;
    // Recovery after a shared merge whose operational confirmation failed: if
    // every materializable byte/edge already agrees, only local intents remain.
    let available: BTreeSet<_> = uids.keys().cloned().collect();
    let current_versions =
        crate::knowledge_pending::known_versions(vault, context, branch, project, entries, false)?;
    let blocked: BTreeSet<_> = comparison
        .problemi
        .iter()
        .filter_map(|p| p.chiave.clone())
        .collect();
    for row in comparison
        .nodi
        .iter_mut()
        .filter(|r| r.esito == KnowledgeOutcome::Conflitto)
    {
        if let Some(incoming) = entries.get(&row.chiave)
            && !blocked.contains(&row.chiave)
            && actual_now.get(&row.chiave).is_some_and(|actual| {
                canonical(actual)
                    == canonical(&crate::knowledge_pending::projection(
                        incoming,
                        &available,
                        &current_versions,
                    ))
            })
        {
            row.esito = KnowledgeOutcome::Uguale;
        }
    }
    // A node retired by the last alignment that the folder holds again: the folder changed.
    // A node the folder marks as restored, retired here without that retirement being the
    // common base: both sides made a gesture, so it is asked, never settled in silence.
    let mut revive = BTreeMap::new();
    let mut revive_waiting = BTreeMap::new();
    let marked: BTreeSet<&str> = index["ripristinate"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|key| key.as_str())
        .collect();
    let refused: BTreeSet<_> = vault
        .branches_for(context)?
        .into_iter()
        .filter(|b| b.state == BranchState::Discarded && b.outcome_note != CONFLICT_FAILED)
        .map(|b| (b.name, b.premise))
        .collect();
    for row in &mut comparison.nodi {
        let Some(entry) = entries.get(&row.chiave) else {
            continue;
        };
        if now.contains_key(&row.chiave) {
            continue;
        }
        let Some(uid) = known_uid(&view, project, &row.chiave)? else {
            continue;
        };
        if view.retired_node(uid)?.is_none() {
            continue;
        }
        if state.alignment.get(&row.chiave) == Some(&retirement_digest(&row.chiave)) {
            row.esito = KnowledgeOutcome::CambiatoNelFile;
            revive.insert(row.chiave.clone(), uid);
        } else if marked.contains(row.chiave.as_str()) {
            if refused.contains(&(
                conflict_name(&row.chiave),
                conflict_premise(&row.chiave, entry),
            )) {
                row.esito = KnowledgeOutcome::CambiatoNelVault;
                kept.insert(row.chiave.clone());
            } else {
                row.esito = KnowledgeOutcome::Conflitto;
                revive_waiting.insert(row.chiave.clone(), uid);
            }
        }
    }
    // E-8a9a: the choices, before every check below, so that what protects the vault still
    // applies to what was chosen.
    let mut chosen = BTreeSet::new();
    let mut versions = Vec::new();
    for row in &mut comparison.nodi {
        let diverged = row.esito == KnowledgeOutcome::Conflitto || kept.contains(&row.chiave);
        let (Some(mine), Some(theirs)) = (now.get(&row.chiave), entries.get(&row.chiave)) else {
            continue;
        };
        if !diverged || blocked.contains(&row.chiave) {
            continue;
        }
        versions.push(serde_json::json!({"key": row.chiave, "mine": mine, "theirs": theirs}));
        match choice.theirs(&row.chiave) {
            Some(true) => {
                row.esito = KnowledgeOutcome::CambiatoNelFile;
                kept.remove(&row.chiave);
            }
            Some(false) => {
                row.esito = KnowledgeOutcome::CambiatoNelVault;
                kept.insert(row.chiave.clone());
            }
            None => continue,
        }
        chosen.insert(row.chiave.clone());
    }
    // A node restored elsewhere and retired here has no version of mine: the choice is the same.
    for (key, uid) in revive_waiting.clone() {
        let Some(row) = comparison.nodi.iter_mut().find(|row| row.chiave == key) else {
            continue;
        };
        versions.push(
            serde_json::json!({"key": key, "mine": retirement(&key), "theirs": entries[&key]}),
        );
        match choice.theirs(&key) {
            Some(true) => {
                row.esito = KnowledgeOutcome::CambiatoNelFile;
                revive_waiting.remove(&key);
                revive.insert(key.clone(), uid);
            }
            Some(false) => {
                row.esito = KnowledgeOutcome::CambiatoNelVault;
                revive_waiting.remove(&key);
                kept.insert(key.clone());
            }
            None => continue,
        }
        chosen.insert(key);
    }
    comparison.conflict_versions = versions;
    // Operational approvals are immutable even before the relation can materialize.
    for relation in state
        .references
        .iter()
        .filter(|r| r.properties.status == EpistemicStatus::Approved)
    {
        if let Some(entry) = entries.get(&relation.source) {
            let old = crate::knowledge_pending::value(relation)?;
            let intact = entry["archi"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|e| crate::knowledge_pending::same_intent(&old, e));
            if !intact {
                conflict(
                    &mut comparison,
                    &relation.source,
                    "cannot remove or replace a pending Approved relation",
                );
            }
        }
    }
    let new_keys: Vec<_> = comparison
        .nodi
        .iter()
        .filter(|r| {
            changed(r.esito)
                && entries[&r.chiave]["tipo"] != DOCUMENT
                && !now.contains_key(&r.chiave)
                && !revive.contains_key(&r.chiave)
        })
        .map(|r| r.chiave.clone())
        .collect();
    if let Err(e) = vault.check_new_node_keys_on(branch, &new_keys) {
        let mut named = false;
        for key in &new_keys {
            if let Err(reason) = vault.check_new_node_keys_on(branch, std::slice::from_ref(key)) {
                conflict(&mut comparison, key, &reason.to_string());
                named = true;
            }
        }
        if !named {
            comparison.problemi.push(KnowledgeProblem {
                chiave: None,
                motivo: e.to_string(),
            });
        }
    }
    let mut revised_docs = BTreeSet::new();
    for row in &comparison.nodi {
        if !changed(row.esito) {
            continue;
        }
        let incoming = &entries[&row.chiave];
        if let Some(previous) = now.get(&row.chiave) {
            if (previous["tipo"] == DOCUMENT) != (incoming["tipo"] == DOCUMENT) {
                continue; // Recorded below, without converting a document into a native node.
            }
            if incoming["tipo"] == DOCUMENT
                && document_content(vault, project, &row.chiave, incoming)?
                    != document_content(vault, project, &row.chiave, previous)?
            {
                revised_docs.insert(row.chiave.clone());
            }
        }
    }
    let conversions: Vec<_> = comparison
        .nodi
        .iter()
        .filter(|r| changed(r.esito))
        .filter(|r| {
            now.get(&r.chiave).is_some_and(|old| {
                (old["tipo"] == DOCUMENT) != (entries[&r.chiave]["tipo"] == DOCUMENT)
            })
        })
        .map(|r| r.chiave.clone())
        .collect();
    for key in conversions {
        conflict(
            &mut comparison,
            &key,
            "a document/native identity cannot be converted in place",
        );
    }
    for relation in state
        .references
        .iter()
        .filter(|r| r.properties.status == EpistemicStatus::Approved)
    {
        for key in [
            Some(relation.source.as_str()),
            Some(relation.target.as_str()),
        ]
        .into_iter()
        .flatten()
        {
            if revised_docs.contains(key) {
                conflict(
                    &mut comparison,
                    key,
                    "document revision would replace a pending Approved identity or citation",
                );
            }
        }
    }
    // A partial folder must not hide an existing relation merely because a document
    // gets a new UID. A source excluded from this import cannot authorize its rewrite.
    for edge in &native.edges {
        let source_accepted = keys.get(&edge.source).is_some_and(|source| {
            comparison
                .nodi
                .iter()
                .any(|r| r.chiave == *source && accepted(r.esito))
        });
        if source_accepted {
            continue;
        }
        for uid in [Some(edge.source), Some(edge.target)].into_iter().flatten() {
            if let Some(key) = keys.get(&uid).filter(|key| revised_docs.contains(*key)) {
                conflict(
                    &mut comparison,
                    key,
                    "document revision depends on an existing edge whose source is absent or changed in the vault",
                );
            }
        }
    }
    for edge in &native.edges {
        if edge.properties.status != EpistemicStatus::Approved {
            continue;
        }
        for uid in [Some(edge.source), Some(edge.target)].into_iter().flatten() {
            if let Some(key) = keys.get(&uid).filter(|key| revised_docs.contains(*key)) {
                conflict(
                    &mut comparison,
                    key,
                    "document revision would replace a pinned Approved identity or citation",
                );
            }
        }
        let Some(source) = keys.get(&edge.source) else {
            continue;
        };
        if !comparison
            .nodi
            .iter()
            .any(|r| r.chiave == *source && changed(r.esito))
        {
            continue;
        }
        let Some(target) = keys.get(&edge.target) else {
            continue;
        };
        let desired = entries[source]["archi"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|e| e["predicato"] == edge.predicate && e["a"] == *target);
        let intact = if let Some(proposed) = desired {
            let properties = properties_from_entry(source, proposed)?;
            let citation = match (&edge.citation, &proposed["citazione"]) {
                (None, Value::Null) => true,
                (Some(old), Value::Object(c)) => {
                    view.cited_document_version(old)?.is_some_and(|version| {
                        c.get("documento").and_then(Value::as_str)
                            == Some(document_key(project, &version.key).as_str())
                            && crate::knowledge_import::citation_hash(&proposed["citazione"])
                                .ok()
                                .flatten()
                                == Some(version.blake3)
                    }) && c.get("righe").and_then(Value::as_array).is_some_and(|r| {
                        r.as_slice() == [Value::from(old.lines.first), Value::from(old.lines.last)]
                    })
                }
                _ => false,
            };
            same_properties(&properties, &edge.properties) && citation
        } else {
            false
        };
        if !intact {
            conflict(
                &mut comparison,
                source,
                "cannot remove or replace Approved edge properties or citation",
            );
        }
    }
    // A proposed citation cannot be silently attached to the old bytes of a rejected source.
    loop {
        let rejected: BTreeSet<_> = comparison
            .nodi
            .iter()
            .filter(|r| !accepted(r.esito))
            .map(|r| r.chiave.clone())
            .collect();
        let mut dependent = BTreeSet::new();
        for row in comparison.nodi.iter().filter(|r| accepted(r.esito)) {
            for edge in entries[&row.chiave]["archi"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if crate::knowledge_import::citation_hash(&edge["citazione"])?.is_some() {
                    continue;
                }
                if let Some(cited) = edge["citazione"]["documento"]
                    .as_str()
                    .filter(|k| rejected.contains(*k))
                    && let (Some(proposed), Some(old)) = (entries.get(cited), now.get(cited))
                    && proposed["tipo"] == DOCUMENT
                    && old["tipo"] == DOCUMENT
                    && document_content(vault, project, cited, proposed)?
                        != document_content(vault, project, cited, old)?
                {
                    dependent.insert(row.chiave.clone());
                }
            }
        }
        if dependent.is_empty() {
            break;
        }
        for key in dependent {
            conflict(
                &mut comparison,
                &key,
                "citation depends on a document version that will not be applied",
            );
        }
    }
    let mut sequences = Vec::new();
    let mut metadata_changed = false;
    for metadata in index["sequenze"].as_array().into_iter().flatten() {
        let name = text(metadata, "nome", "indice.json")?;
        let last = number(&metadata["ultimo"], "ultimo", name)?;
        let mut rows = Vec::new();
        let mut owners = Vec::new();
        for row in comparison.nodi.iter().filter(|r| accepted(r.esito)) {
            let entry = &entries[&row.chiave];
            if entry["sequenza"]["nome"] == name {
                rows.push((
                    number(&entry["sequenza"]["numero"], "numero", &row.chiave)?,
                    local_document_key(project, &row.chiave),
                ));
                owners.push(row.chiave.clone());
            }
        }
        match vault.sequence_extension_needed(branch, name, last, &rows) {
            Ok(needed) => {
                metadata_changed |= needed;
                sequences.push(Sequence {
                    name: name.into(),
                    last,
                    rows,
                });
            }
            Err(error) => {
                if owners.is_empty() {
                    comparison.problemi.push(KnowledgeProblem {
                        chiave: None,
                        motivo: error.to_string(),
                    });
                }
                for key in owners {
                    conflict(&mut comparison, &key, &error.to_string());
                }
            }
        }
    }
    comparison.conflitti = comparison
        .nodi
        .iter()
        .filter(|r| r.esito == KnowledgeOutcome::Conflitto)
        .count();
    let selected: BTreeSet<_> = comparison
        .nodi
        .iter()
        .filter(|r| changed(r.esito))
        .map(|r| r.chiave.clone())
        .collect();
    let mut edge_entries: BTreeMap<_, _> = comparison
        .nodi
        .iter()
        .filter(|r| accepted(r.esito))
        .map(|r| (r.chiave.clone(), entries[&r.chiave].clone()))
        .collect();
    for relation in &state.references {
        if let Some(entry) = now.get(&relation.source) {
            edge_entries
                .entry(relation.source.clone())
                .or_insert_with(|| entry.clone());
        }
    }
    let mut invalid_citations = vec![];
    for (key, entry) in &edge_entries {
        for edge in entry["archi"].as_array().into_iter().flatten() {
            let relation = crate::knowledge_pending::reference(key, edge)?;
            if let Err(e) = crate::knowledge_pending::validate_citation(
                Some(vault),
                context,
                branch,
                project,
                &relation,
                &edge_entries,
            ) {
                invalid_citations.push((key.clone(), e.to_string()));
            }
        }
    }
    for (key, reason) in invalid_citations {
        conflict(&mut comparison, &key, &reason);
    }
    comparison.nodi.sort_by(|a, b| a.chiave.cmp(&b.chiave));
    comparison.conflitti = comparison
        .nodi
        .iter()
        .filter(|r| r.esito == KnowledgeOutcome::Conflitto)
        .count();
    let mut future = available;
    future.extend(
        comparison
            .nodi
            .iter()
            .filter(|r| accepted(r.esito))
            .map(|r| r.chiave.clone()),
    );
    let future_versions = crate::knowledge_pending::known_versions(
        vault,
        context,
        branch,
        project,
        &edge_entries,
        true,
    )?;
    let graph_changed = selected.iter().any(|key| {
        actual_now.get(key).is_none_or(|actual| {
            canonical(actual)
                != canonical(&crate::knowledge_pending::projection(
                    &entries[key],
                    &future,
                    &future_versions,
                ))
        })
    }) || state.references.iter().any(|r| {
        future.contains(&r.source)
            && future.contains(&r.target)
            && edge_entries.get(&r.source).is_some_and(|entry| {
                entry["archi"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|e| e["predicato"] == r.predicate && e["a"] == r.target)
            })
            && r.citation.as_ref().is_none_or(|c| {
                c.blake3.is_some_and(|h| {
                    future_versions.contains(&(
                        c.document.clone(),
                        blake3::Hash::from_bytes(h).to_hex().to_string(),
                    ))
                })
            })
            && actual_now.get(&r.source).is_some_and(|actual| {
                !actual["archi"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|e| e["predicato"] == r.predicate && e["a"] == r.target)
            })
    });
    let needs_write = graph_changed || metadata_changed;
    let mut logical_future = now.clone();
    for row in comparison.nodi.iter().filter(|r| accepted(r.esito)) {
        logical_future.insert(row.chiave.clone(), entries[&row.chiave].clone());
    }
    comparison.versioni_superate = crate::knowledge_pending::superseded(
        Some(vault),
        context,
        branch,
        project,
        &logical_future,
    )?;
    // K7, last: a retirement is applied only to a node left as it was at the last alignment,
    // with every edge that points to it already dropped by its own source. A key this vault
    // never had is not reserved; a missing file says nothing.
    let mut retire = BTreeMap::new();
    let mut retire_waiting = BTreeMap::new();
    let mut retired_seen = BTreeMap::new();
    // Retired in the folder, alive here by choice (discarded, or brought back by hand).
    let mut stays = BTreeSet::new();
    let stamps: BTreeMap<String, Value> = index["ritirate"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| key.starts_with(&format!("{project}:")))
        .map(|(key, when)| (key.clone(), when.clone()))
        .collect();
    let wanted: Vec<String> = stamps.keys().cloned().collect();
    if !wanted.is_empty() {
        let discarded: BTreeSet<_> = vault
            .branches_for(context)?
            .into_iter()
            .filter(|b| b.state == BranchState::Discarded && b.outcome_note != CONFLICT_FAILED)
            .map(|b| (b.name, b.premise))
            .collect();
        let now_digests = digests(&now);
        for key in &wanted {
            let found = known_uid(&view, project, key)?;
            let mut outcome = KnowledgeOutcome::Uguale;
            let mut row_uid = None;
            if let Some(uid) = found
                && view.node(uid)?.is_some()
            {
                row_uid = Some(uid);
                if choice.theirs(key).is_none()
                    && discarded.contains(&(
                        conflict_name(key),
                        conflict_premise(key, &retirement_at(key, &stamps[key])),
                    ))
                {
                    outcome = KnowledgeOutcome::CambiatoNelVault;
                } else {
                    outcome = KnowledgeOutcome::CambiatoNelFile;
                    if !now_digests.contains_key(key)
                        || now_digests.get(key) != state.alignment.get(key)
                    {
                        outcome = KnowledgeOutcome::Conflitto;
                    }
                    for edge in native
                        .edges
                        .iter()
                        .filter(|e| e.target == uid || e.source == uid)
                    {
                        if edge.properties.status == EpistemicStatus::Approved {
                            comparison.problemi.push(KnowledgeProblem {
                                chiave: Some(key.clone()),
                                motivo: "cannot retire a node with an Approved edge".into(),
                            });
                            outcome = KnowledgeOutcome::Conflitto;
                        }
                        if edge.source == uid {
                            continue;
                        }
                        let dropped = keys.get(&edge.source).is_some_and(|source| {
                            comparison
                                .nodi
                                .iter()
                                .any(|r| r.chiave == *source && accepted(r.esito))
                                && entries.get(source).is_some_and(|entry| {
                                    !entry["archi"]
                                        .as_array()
                                        .into_iter()
                                        .flatten()
                                        .any(|e| e["a"] == key.as_str())
                                })
                        });
                        let together = keys
                            .get(&edge.source)
                            .is_some_and(|source| wanted.contains(source));
                        if !dropped && !together {
                            outcome = KnowledgeOutcome::Conflitto;
                        }
                    }
                }
            }
            // Brought back here after a retirement: never retired again unasked. If the last
            // alignment already had the retirement, the node is back by choice and stays.
            if let Some(uid) = row_uid {
                if state.alignment.get(key) == Some(&retirement_digest(key))
                    && state.alignment.get(&answered_key(key))
                        == Some(&answered_digest(&stamps[key]))
                {
                    outcome = KnowledgeOutcome::CambiatoNelVault;
                } else if outcome == KnowledgeOutcome::CambiatoNelFile && view.was_retired(uid)? {
                    outcome = KnowledgeOutcome::Conflitto;
                }
            }
            if outcome == KnowledgeOutcome::Conflitto
                && !comparison
                    .problemi
                    .iter()
                    .any(|p| p.chiave.as_deref() == Some(key.as_str()))
            {
                match choice.theirs(key) {
                    Some(true) => outcome = KnowledgeOutcome::CambiatoNelFile,
                    Some(false) => {
                        outcome = KnowledgeOutcome::CambiatoNelVault;
                        kept.insert(key.clone());
                    }
                    None => {}
                }
                if choice.theirs(key).is_some() {
                    chosen.insert(key.clone());
                }
            }
            if row_uid.is_some() && outcome == KnowledgeOutcome::CambiatoNelVault {
                stays.insert(key.clone());
            }
            let answered = outcome == KnowledgeOutcome::CambiatoNelFile
                || outcome == KnowledgeOutcome::CambiatoNelVault
                || (found.is_some() && row_uid.is_none());
            if answered {
                retired_seen.insert(key.clone(), stamps[key].clone());
            }
            if let Some(uid) = row_uid {
                match outcome {
                    KnowledgeOutcome::CambiatoNelFile => {
                        retire.insert(key.clone(), uid);
                    }
                    KnowledgeOutcome::Conflitto => {
                        retire_waiting.insert(key.clone(), uid);
                    }
                    _ => {}
                }
            }
            comparison.nodi.push(ComparisonRow {
                chiave: key.clone(),
                esito: outcome,
            });
        }
        comparison.nodi.sort_by(|a, b| a.chiave.cmp(&b.chiave));
        comparison.conflitti = comparison
            .nodi
            .iter()
            .filter(|r| r.esito == KnowledgeOutcome::Conflitto)
            .count();
    }
    // K7: an edge the folder holds toward a node retired here at some time is never left out
    // in silence: it comes back with the node, waits with it, or its source is asked about.
    let mut with_node: BTreeMap<String, BTreeMap<String, Vec<Value>>> = BTreeMap::new();
    let mut brought_back = false;
    let mut edges_only = BTreeMap::new();
    for row in &mut comparison.nodi {
        let from_vault = row.esito == KnowledgeOutcome::CambiatoNelVault;
        if (!from_vault && row.esito != KnowledgeOutcome::CambiatoNelFile)
            || kept.contains(&row.chiave)
            || retire.contains_key(&row.chiave)
        {
            continue;
        }
        let (Some(mine), Some(theirs)) = (now.get(&row.chiave), entries.get(&row.chiave)) else {
            continue;
        };
        // The source dropped its edge only because the other side retired the target: a
        // node that stays here keeps the edges that point to it.
        if !from_vault {
            let same = |a: &Value, b: &Value| a["predicato"] == b["predicato"] && a["a"] == b["a"];
            let theirs_edges = theirs["archi"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            let spared: Vec<Value> = mine["archi"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|e| {
                    e["a"].as_str().is_some_and(|to| stays.contains(to))
                        && !theirs_edges.iter().any(|other| same(e, other))
                })
                .cloned()
                .collect();
            if !spared.is_empty() {
                edge_entries
                    .get_mut(&row.chiave)
                    .and_then(|entry| entry["archi"].as_array_mut())
                    .ok_or("archi must be an array")?
                    .extend(spared);
                kept.insert(row.chiave.clone());
            }
        }
        let held: BTreeSet<(String, String)> = mine["archi"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| (e["predicato"].to_string(), e["a"].to_string()))
            .collect();
        let mut missing = Vec::new();
        let mut targets = BTreeSet::new();
        let mut rest = theirs.clone();
        if let Some(edges) = rest.get_mut("archi").and_then(Value::as_array_mut) {
            let mut left = Vec::new();
            for edge in edges.drain(..) {
                let pair = (edge["predicato"].to_string(), edge["a"].to_string());
                let to = edge["a"].as_str().unwrap_or_default().to_owned();
                let lost = !held.contains(&pair)
                    && match known_uid(&view, project, &to)? {
                        Some(uid) => {
                            view.was_retired(uid)?
                                && !retire.contains_key(&to)
                                // Retired and staying so: nothing to bring back.
                                && (view.retired_node(uid)?.is_none()
                                    || revive.contains_key(&to)
                                    || revive_waiting.contains_key(&to))
                        }
                        None => false,
                    };
                if lost {
                    missing.push(edge);
                    targets.insert(to);
                } else {
                    left.push(edge);
                }
            }
            *edges = left;
        }
        if missing.is_empty() {
            continue;
        }
        let only_these = canonical(&rest) == canonical(mine);
        let waits = targets.iter().all(|to| revive_waiting.contains_key(to));
        let comes = targets.iter().all(|to| revive.contains_key(to));
        if only_these && waits {
            for edge in missing {
                let to = edge["a"].as_str().unwrap_or_default().to_owned();
                with_node
                    .entry(to)
                    .or_default()
                    .entry(row.chiave.clone())
                    .or_default()
                    .push(edge);
            }
        } else if !from_vault {
            // The folder's file is applied whole, edges included.
        } else if only_these && comes {
            let entry = edge_entries
                .entry(row.chiave.clone())
                .or_insert_with(|| serde_json::json!({"archi": []}));
            entry["archi"]
                .as_array_mut()
                .ok_or("archi must be an array")?
                .extend(missing);
            brought_back = true;
        } else if refused.contains(&(
            conflict_name(&row.chiave),
            conflict_premise(&row.chiave, theirs),
        )) {
            kept.insert(row.chiave.clone());
        } else {
            // E-8a9a: a mode answers this conflict too, as it does the others.
            comparison
                .conflict_versions
                .push(serde_json::json!({"key": row.chiave, "mine": mine, "theirs": theirs}));
            match choice.theirs(&row.chiave) {
                // The row changed only here: theirs brings the edges, the node stays mine.
                Some(true) => {
                    for edge in missing {
                        let to = edge["a"].as_str().unwrap_or_default().to_owned();
                        if revive_waiting.contains_key(&to) {
                            with_node
                                .entry(to)
                                .or_default()
                                .entry(row.chiave.clone())
                                .or_default()
                                .push(edge);
                        } else {
                            edge_entries
                                .entry(row.chiave.clone())
                                .or_insert_with(|| serde_json::json!({"archi": []}))["archi"]
                                .as_array_mut()
                                .ok_or("archi must be an array")?
                                .push(edge);
                        }
                    }
                    brought_back = true;
                    chosen.insert(row.chiave.clone());
                }
                Some(false) => {
                    kept.insert(row.chiave.clone());
                    chosen.insert(row.chiave.clone());
                }
                None => {
                    row.esito = KnowledgeOutcome::Conflitto;
                    edges_only.insert(row.chiave.clone(), missing);
                }
            }
        }
    }
    comparison.conflitti = comparison
        .nodi
        .iter()
        .filter(|r| r.esito == KnowledgeOutcome::Conflitto)
        .count();
    let needs_write = needs_write || !retire.is_empty() || brought_back;
    for key in choice.takes.keys().filter(|key| !chosen.contains(*key)) {
        comparison.problemi.push(KnowledgeProblem {
            chiave: Some(key.clone()),
            motivo: "--take names no conflict that can be chosen".into(),
        });
    }
    let diverged = comparison
        .nodi
        .iter()
        .filter(|r| {
            r.esito == KnowledgeOutcome::Conflitto
                && (now.contains_key(&r.chiave) || revive_waiting.contains_key(&r.chiave))
                && (entries.contains_key(&r.chiave) || retire_waiting.contains_key(&r.chiave))
                && !comparison
                    .problemi
                    .iter()
                    .any(|p| p.chiave.as_deref() == Some(r.chiave.as_str()))
        })
        .map(|r| r.chiave.clone())
        .collect();
    Ok(ImportPlan {
        diverged,
        kept,
        comparison,
        scopes,
        selected,
        sequences,
        needs_write,
        edge_entries,
        entries: normalized,
        retire,
        retire_waiting,
        stamps,
        revive,
        revive_waiting,
        retired_seen,
        with_node,
        edges_only,
    })
}

fn empty(project: &str, is_text: bool) -> KnowledgeImport {
    KnowledgeImport {
        progetto: project.into(),
        cartella: folder(is_text),
        documenti: 0,
        nodi: 0,
        archi: 0,
        sequenze: 0,
        archi_esterni: vec![],
    }
}

fn stage(
    vault: &Vault,
    context: &ReadContext,
    branch: BranchId,
    project: &str,
    entries: &BTreeMap<String, Value>,
    plan: &ImportPlan,
    is_text: bool,
) -> Result<KnowledgeImport> {
    let mut done = empty(project, is_text);
    // A retired document the folder holds again is put back first, so it is revised in place.
    for key in plan
        .selected
        .iter()
        .filter(|key| entries[*key]["tipo"] == DOCUMENT)
    {
        if let Some(&uid) = plan.revive.get(key) {
            vault.restore_bare_node_on(branch, uid)?;
        }
    }
    let before = vault.snapshot_for(branch, None, context)?;
    let (_, old_keys, old_native) = identities(&before, project)?;
    for key in plan
        .selected
        .iter()
        .filter(|key| entries[*key]["tipo"] == DOCUMENT)
    {
        let entry = &entries[key];
        let mut write =
            document_from_entry(project, key, entry, plan.scopes[text(entry, "scope", key)?])?;
        write.expected = Some(
            before
                .corpus_document(&write.input.key)?
                .map_or(Expected::Absent, |d| Expected::Version(d.uid)),
        );
        let written = vault
            .transact_guarded_for(branch, Some(context), vec![], vec![write])?
            .pop()
            .ok_or("missing staged document")?;
        let status = parsed(&entry["stato"], "stato", key)?;
        let horizon = u8::try_from(number(&entry["orizzonte"], "orizzonte", key)?)?;
        let node = vault
            .snapshot_for(branch, None, context)?
            .node(written.document.uid)?
            .ok_or("missing staged document node")?;
        let cognition_changed = (node.status, node.horizon) != (status, horizon);
        if cognition_changed {
            vault.update_node_cognition(
                branch,
                written.document.uid,
                Some(status),
                Some(horizon),
                context,
            )?;
        }
        done.documenti += usize::from(written.written || cognition_changed);
    }
    for key in plan
        .selected
        .iter()
        .filter(|key| entries[*key]["tipo"] != DOCUMENT)
    {
        let entry = &entries[key];
        let input = native_from_entry(key, entry, plan.scopes[text(entry, "scope", key)?])?;
        if let Some(&uid) = plan.revive.get(key) {
            vault.restore_bare_node_on(branch, uid)?;
        }
        let view = vault.snapshot_for(branch, None, context)?;
        if let Some(uid) = view.node_by_key(key)? {
            let expected = view.node(uid)?.ok_or("missing native node")?;
            let commit = vault.revise_keyed_node(branch, input, &expected, context)?;
            done.nodi += usize::from(commit.revision != view.revision());
        } else {
            vault.graph_put_batch_on(
                branch,
                GraphBatch {
                    nodes: vec![input],
                    edges: vec![],
                },
            )?;
            done.nodi += 1;
        }
    }
    for sequence in &plan.sequences {
        let before = vault.snapshot_for(branch, None, context)?.revision();
        let after = vault.extend_sequence(branch, &sequence.name, sequence.last, &sequence.rows)?;
        done.sequenze += usize::from(after != before);
    }
    let view = vault.snapshot_for(branch, None, context)?;
    let (uids, _, _) = identities(&view, project)?;
    let mut desired = BTreeSet::new();
    for (key, entry) in &plan.edge_entries {
        let source = *uids.get(key).ok_or("missing edge source")?;
        for edge in entry["archi"].as_array().into_iter().flatten() {
            let predicate = text(edge, "predicato", key)?;
            let to = text(edge, "a", key)?;
            let Some(&target) = uids.get(to) else {
                done.archi_esterni.push(External {
                    da: key.clone(),
                    predicato: predicate.into(),
                    a: to.into(),
                });
                continue;
            };
            desired.insert((key.clone(), predicate.to_owned(), to.to_owned()));
            let properties = properties_from_entry(key, edge)?;
            let old = old_native
                .edges
                .iter()
                .find(|e| e.source == source && e.target == target && e.predicate == predicate);
            let citation = if edge["citazione"].is_null() {
                None
            } else {
                let cited = text(&edge["citazione"], "documento", key)?;
                let mut pinned = None;
                if let Some(old) = old.and_then(|e| e.citation.as_ref())
                    && let Some(version) = view.cited_document_version(old)?
                    && document_key(project, &version.key) == cited
                    && crate::knowledge_import::citation_hash(&edge["citazione"])?
                        == Some(version.blake3)
                {
                    pinned = Some(version);
                }
                let pin = if let Some(pin) = pinned {
                    Some(pin)
                } else {
                    crate::knowledge_pending::resolve_citation(
                        vault,
                        context,
                        branch,
                        project,
                        &edge["citazione"],
                    )?
                };
                let Some(pin) = pin else {
                    done.archi_esterni.push(External {
                        da: key.clone(),
                        predicato: predicate.into(),
                        a: cited.into(),
                    });
                    continue;
                };
                let range = edge["citazione"]["righe"]
                    .as_array()
                    .ok_or("missing citation lines")?;
                Some((
                    pin,
                    LineRange {
                        first: u32::try_from(number(&range[0], "first", key)?)?,
                        last: u32::try_from(number(&range[1], "last", key)?)?,
                    },
                ))
            };
            if old.is_some_and(|old| {
                same_properties(&old.properties, &properties)
                    && match (&old.citation, &citation) {
                        (None, None) => true,
                        (Some(old), Some((doc, lines))) => {
                            old.document == doc.uid && old.lines == *lines
                        }
                        _ => false,
                    }
            }) {
                continue;
            }
            let relation = NewEdge {
                source: Endpoint::Existing(source),
                predicate: predicate.into(),
                target: Endpoint::Existing(target),
                properties,
            };
            if let Some((pin, lines)) = citation {
                vault.graph_put_pinned_batch_on(
                    branch,
                    SourcedBatch {
                        document: pin.uid,
                        nodes: vec![],
                        edges: vec![SourcedEdge {
                            edge: relation,
                            lines,
                        }],
                    },
                    pin,
                    context,
                )?;
            } else {
                vault.graph_put_batch_on(
                    branch,
                    GraphBatch {
                        nodes: vec![],
                        edges: vec![relation],
                    },
                )?;
            }
            done.archi += 1;
        }
    }
    for old in &old_native.edges {
        let (Some(source), Some(target)) = (old_keys.get(&old.source), old_keys.get(&old.target))
        else {
            continue;
        };
        if !plan.selected.contains(source)
            || desired.contains(&(source.clone(), old.predicate.clone(), target.clone()))
        {
            continue;
        }
        if old.properties.status == EpistemicStatus::Approved {
            return Err("cannot remove an Approved edge".into());
        }
        if view.node(old.source)?.is_some() && view.node(old.target)?.is_some() {
            vault.remove_edge_on(branch, old.source, &old.predicate, old.target)?;
            done.archi += 1;
        }
    }
    for &uid in plan.retire.values() {
        vault.delete_node_on(branch, uid)?;
        done.nodi += 1;
    }
    done.archi_esterni.sort();
    done.archi_esterni.dedup();
    Ok(done)
}

/// S5: the incoming version of one diverged key waits on its own branch; main is not touched.
/// `branch_control merge` takes the file, `discard` keeps the vault. An identical waiting branch
/// is reused.
#[allow(clippy::too_many_arguments)]
fn conflict_branch(
    vault: &Vault,
    context: &ReadContext,
    project: &str,
    key: &str,
    plan: &ImportPlan,
    is_text: bool,
) -> Result<BranchId> {
    let retiring = plan.retire_waiting.get(key).copied();
    let entry = match retiring {
        Some(_) => retirement_at(key, &plan.stamps[key]),
        None => plan.entries[key].clone(),
    };
    let name = conflict_name(key);
    let premise = conflict_premise(key, &entry);
    if let Some(waiting) = vault.branches_for(context)?.into_iter().find(|b| {
        b.state == BranchState::Active
            && b.outcome_note == CONFLICT_READY
            && b.name == name
            && b.premise == premise
    }) {
        return Ok(waiting.branch_id);
    }
    let policy = BranchPolicy {
        ring: context.max_ring.min(AccessRing::Operational),
        scopes: context.allowed_scopes.clone(),
    };
    let branch = vault
        .fork_for_session(0, &name, &premise, None, Some(policy), context)?
        .branch_id;
    if let Some(uid) = retiring {
        let prepared = vault
            .delete_node_on(branch, uid)
            .and_then(|_| vault.note_branch(branch, CONFLICT_READY));
        if let Err(e) = prepared {
            let discarded = vault.discard(branch, CONFLICT_FAILED);
            return Err(format!(
                "conflict branch for {key} not prepared: {e}; discard: {discarded:?}"
            )
            .into());
        }
        return Ok(branch);
    }
    let edges_only = plan.edges_only.get(key);
    let own = match edges_only {
        Some(edges) => serde_json::json!({"archi": edges}),
        None => entry.clone(),
    };
    let mut own_edges = BTreeMap::from([(key.to_owned(), own)]);
    for (source, edges) in plan.with_node.get(key).into_iter().flatten() {
        own_edges.insert(source.clone(), serde_json::json!({"archi": edges}));
    }
    let one = ImportPlan {
        comparison: plan.comparison.clone(),
        scopes: plan.scopes.clone(),
        selected: edges_only
            .is_none()
            .then(|| key.to_owned())
            .into_iter()
            .collect(),
        sequences: vec![],
        needs_write: true,
        edge_entries: own_edges,
        entries: plan.entries.clone(),
        diverged: vec![],
        kept: BTreeSet::new(),
        retire: BTreeMap::new(),
        retire_waiting: BTreeMap::new(),
        stamps: BTreeMap::new(),
        revive: plan
            .revive_waiting
            .get_key_value(key)
            .map(|(key, uid)| (key.clone(), *uid))
            .into_iter()
            .collect(),
        revive_waiting: BTreeMap::new(),
        retired_seen: BTreeMap::new(),
        with_node: BTreeMap::new(),
        edges_only: BTreeMap::new(),
    };
    let prepared = stage(
        vault,
        context,
        branch,
        project,
        &plan.entries,
        &one,
        is_text,
    )
    .and_then(|_| Ok(vault.note_branch(branch, CONFLICT_READY)?));
    if let Err(e) = prepared {
        let discarded = vault.discard(branch, CONFLICT_FAILED);
        return Err(
            format!("conflict branch for {key} not prepared: {e}; discard: {discarded:?}").into(),
        );
    }
    Ok(branch)
}

/// Apply only incoming-only changes. Divergent vault data and conflicts are never overwritten.
/// A report remains available when a merge/base confirmation fails after staging or writing.
pub fn sync_knowledge(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    is_text: bool,
    operational: &Vault,
    by: &str,
) -> Result<KnowledgeSync> {
    let choice = ImportChoice::default();
    sync_knowledge_with(vault, context, repo, is_text, operational, by, &choice)
}

/// `sync_knowledge` with the mode and the choices of E-8a9a.
pub fn sync_knowledge_with(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    is_text: bool,
    operational: &Vault,
    by: &str,
    choice: &ImportChoice,
) -> Result<KnowledgeSync> {
    if std::ptr::eq(vault, operational) {
        return Err("the operational vault must differ from the shared vault".into());
    }
    let (index, entries) = read(repo, is_text)?;
    let project = text(&index, "progetto", "indice.json")?;
    let base = operational.knowledge_state(project)?;
    let kept = Some(operational);
    align(
        vault,
        context,
        index,
        entries,
        base,
        kept,
        is_text,
        by,
        choice,
        &BTreeSet::new(),
    )
}

/// A note of a copy: its title, when it has one, and what tells a version from another.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerNote {
    pub title: Option<String>,
    pub version: Option<[u8; 32]>,
}

/// What a copy holds: the live notes of its project and the retired keys.
#[derive(Debug, Default)]
pub struct LayerContent {
    pub notes: BTreeMap<String, LayerNote>,
    pub retired: BTreeSet<String>,
    /// Retired once and brought back.
    pub restored: BTreeSet<String>,
}

impl LayerContent {
    /// What `folder` holds and this copy lost: a note that is here neither live nor retired,
    /// or a retirement that is not here and was not undone by a restore.
    pub fn lacks(&self, folder: &LayerContent) -> Vec<String> {
        let notes = folder
            .notes
            .keys()
            .filter(|key| !self.notes.contains_key(*key) && !self.retired.contains(*key));
        let retirements = folder
            .retired
            .iter()
            .filter(|key| !self.retired.contains(*key) && !self.restored.contains(*key));
        notes.chain(retirements).cloned().collect()
    }
}

fn title(entry: &Value) -> Option<String> {
    entry["titolo"].as_str().map(str::to_owned)
}

pub fn layer_content(vault: &Vault, context: &ReadContext) -> Result<LayerContent> {
    if vault.project()?.is_none() {
        return Ok(LayerContent::default());
    }
    let data = collect_knowledge_on(vault, context, true, 0)?;
    let retired: BTreeSet<_> = data.retired.into_iter().map(|(key, _)| key).collect();
    let restored: BTreeSet<_> = data.restored.into_iter().collect();
    let entries: BTreeMap<_, _> = data
        .files
        .into_iter()
        .filter(|(key, _)| !retired.contains(key))
        .map(|(key, (_, entry))| (key, entry))
        .collect();
    let versions = digests(&entries);
    Ok(LayerContent {
        notes: entries
            .iter()
            .map(|(key, entry)| {
                let note = LayerNote {
                    title: title(entry),
                    version: versions.get(key).copied(),
                };
                (key.clone(), note)
            })
            .collect(),
        retired,
        restored,
    })
}

/// What the folder of a layer holds: the live notes, with their titles, and the retired keys.
pub fn layer_folder_content(repo: &Path) -> Result<LayerContent> {
    let (index, entries) = crate::knowledge_compare::read_layer(repo)?;
    Ok(LayerContent {
        notes: entries
            .iter()
            .map(|(key, entry)| {
                let note = LayerNote {
                    title: title(entry),
                    version: None,
                };
                (key.clone(), note)
            })
            .collect(),
        retired: index["ritirate"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, _)| key.clone())
            .collect(),
        restored: BTreeSet::new(),
    })
}

/// G5: brings the copy of a layer to the state of its folder. A copy follows the publisher,
/// so what the folder says wins: the common base given to the alignment is what the copy
/// holds now, and every difference is a change of the folder. No notebook is read or written.
/// `leaving` are the notes of the copy the folder no longer holds: they are retired in the same
/// merge, so search and reads stop showing them and their history keeps the content.
pub fn apply_layer(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    by: &str,
    leaving: &BTreeSet<String>,
) -> Result<()> {
    apply(vault, context, repo, by, leaving, None)
}

/// G10: the notes `keys` of a proposal enter the copy of the publisher. The proposal folder
/// holds only some notes of the layer, so nothing else of the copy is looked at.
pub fn apply_proposed(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    by: &str,
    keys: &BTreeSet<String>,
    // The mark the findings among them get.
    approval: &serde_json::Map<String, Value>,
) -> Result<()> {
    let only = Some((keys, approval));
    apply(vault, context, repo, by, &BTreeSet::new(), only)
}

fn apply(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    by: &str,
    leaving: &BTreeSet<String>,
    // `None` for the whole folder of a layer.
    only: Option<(&BTreeSet<String>, &serde_json::Map<String, Value>)>,
) -> Result<()> {
    // An alignment stopped halfway (kill, power) leaves its waiting branch: the copy is a
    // mirror and this process holds its vault, so the branch is thrown away.
    for stopped in vault
        .branches_for(context)?
        .into_iter()
        .filter(|b| b.name == STAGING && b.state == BranchState::Active)
    {
        vault.discard(stopped.branch_id, "Allineamento dello strato interrotto")?;
    }
    let (index, mut entries) = crate::knowledge_compare::read_layer(repo)?;
    let project = text(&index, "progetto", "indice.json")?.to_owned();
    if let Some((keys, approval)) = only {
        entries.retain(|key, _| keys.contains(key));
        for (key, entry) in &mut entries {
            let finding = crate::key_kind(&crate::local_document_key(&project, key))
                == crate::KeyKind::Finding;
            if finding && entry["stato"] != "ritirata" {
                for (name, value) in approval {
                    entry["campi"]["valori"][name] = value.clone();
                }
            }
        }
    }
    let (alignment, _) = current(vault, context, &project, &[])?;
    let mut base = KnowledgeState {
        alignment,
        ..KnowledgeState::default()
    };
    // A key the folder holds again is no longer a retirement this copy only remembers.
    let mut remembered = vault.layer_retired()?;
    remembered.retain(|(key, _)| !entries.contains_key(key));
    if only.is_none() {
        vault.set_layer_retired(&remembered)?;
    }
    let retirements = index["ritirate"].clone();
    let held = layer_content(vault, context)?;
    for key in held.retired.iter().filter(|key| entries.contains_key(*key)) {
        base.alignment.insert(key.clone(), retirement_digest(key));
    }
    let choice = ImportChoice {
        mode: ImportMode::Theirs,
        takes: BTreeMap::new(),
    };
    let done = align(
        vault, context, index, entries, base, None, false, by, &choice, leaving,
    )?;
    match done.errore {
        None if only.is_none() => remember(vault, context, &project, &retirements),
        None => Ok(()),
        Some(error) => Err(format!(
            "{error}: {}",
            done.confronto
                .problemi
                .iter()
                .map(|p| format!("{} {}", p.chiave.as_deref().unwrap_or(""), p.motivo))
                .collect::<Vec<_>>()
                .join("; ")
        )
        .into()),
    }
}

/// Records the retirements of the folder for the keys this copy has no node or document of.
fn remember(
    vault: &Vault,
    context: &ReadContext,
    project: &str,
    retirements: &Value,
) -> Result<()> {
    let view = vault.snapshot_for(0, None, context)?;
    let prefix = format!("{project}:");
    let mut never_held = Vec::new();
    for (key, when) in retirements.as_object().into_iter().flatten() {
        if key.starts_with(&prefix) && known_uid(&view, project, key)?.is_none() {
            never_held.push((key.clone(), when.as_i64().unwrap_or_default()));
        }
    }
    never_held.sort();
    vault.set_layer_retired(&never_held)?;
    Ok(())
}

/// Adds to what `plan` retires the notes of `keys` that are still live on `branch`.
fn leave(
    vault: &Vault,
    context: &ReadContext,
    branch: BranchId,
    project: &str,
    keys: &BTreeSet<String>,
    plan: &mut ImportPlan,
) -> Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    let view = vault.snapshot_for(branch, None, context)?;
    for key in keys {
        if let Some(uid) = known_uid(&view, project, key)?
            && view.node(uid)?.is_some()
        {
            plan.retire.insert(key.clone(), uid);
            plan.needs_write = true;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn align(
    vault: &Vault,
    context: &ReadContext,
    index: Value,
    entries: BTreeMap<String, Value>,
    base: KnowledgeState,
    operational: Option<&Vault>,
    is_text: bool,
    by: &str,
    choice: &ImportChoice,
    leaving: &BTreeSet<String>,
) -> Result<KnowledgeSync> {
    let project = text(&index, "progetto", "indice.json")?;
    let mut prepared = plan(vault, context, 0, &index, &entries, &base, is_text, choice)?;
    let aside = choice.mode == ImportMode::Branch;
    leave(vault, context, 0, project, leaving, &mut prepared)?;
    if aside && vault.project()?.is_none() {
        return Err("branch mode needs a vault that already has its project".into());
    }
    // One waiting branch per folder content: the same import again finds it.
    let name = if aside {
        let digest = blake3::hash(format!("{:?}", digests(&entries)).as_bytes());
        format!("import/{}", &digest.to_hex()[..12])
    } else {
        STAGING.to_owned()
    };
    let ready = aside
        .then(|| vault.branches_for(context))
        .transpose()?
        .into_iter()
        .flatten()
        .find(|b| b.state == BranchState::Active && b.name == name)
        .map(|b| b.branch_id);
    // A pin captured in the first read is intent, not the next active head.
    let entries = prepared.entries.clone();
    let mut done = empty(project, is_text);
    let mut applied = false;
    let mut error = None;
    let mut uncertain = false;
    let mut waiting = None;
    let mut branches = vec![];
    if prepared.comparison.conflitti > 0 {
        let mut message = String::from("knowledge conflicts found; no merge attempted");
        for key in &prepared.diverged {
            match conflict_branch(vault, context, project, key, &prepared, is_text) {
                Ok(branch) => branches.push(ConflictBranch {
                    chiave: key.clone(),
                    ramo: branch,
                }),
                Err(e) => message.push_str(&format!("; {e}")),
            }
        }
        if !branches.is_empty()
            && let Err(e) = vault.flush()
        {
            message.push_str(&format!("; flush of the conflict branches failed: {e}"));
        }
        error = Some(message);
    } else if !prepared.comparison.problemi.is_empty() {
        error = Some("import preflight found a blocking condition; no merge attempted".into());
    } else if ready.is_some() {
        waiting = ready;
    } else if prepared.needs_write || vault.project()?.is_none() {
        let attempt = (|| -> Result<()> {
            if vault.project()?.is_none() {
                vault.set_project(project, false, by)?;
            }
            let policy = BranchPolicy {
                ring: context.max_ring.min(AccessRing::Operational),
                scopes: context.allowed_scopes.clone(),
            };
            let branch = vault
                .fork_for_session(
                    0,
                    &name,
                    "Allineamento selettivo della conoscenza",
                    None,
                    Some(policy),
                    context,
                )?
                .branch_id;
            waiting = Some(branch);
            // The fork is the comparison snapshot: a change between initial read and fork cannot
            // be treated as still equal to the old base. Merge guards later changes on main.
            prepared = match plan(
                vault, context, branch, &index, &entries, &base, is_text, choice,
            ) {
                Ok(value) => value,
                Err(e) => {
                    let discarded = vault.discard(branch, "Preflight del fork non applicabile");
                    if discarded.is_ok() {
                        waiting = None;
                    }
                    error = Some(format!(
                        "fork preflight failed before merge: {e}; branch discard: {discarded:?}"
                    ));
                    return Ok(());
                }
            };
            leave(vault, context, branch, project, leaving, &mut prepared)?;
            if prepared.comparison.conflitti > 0 || !prepared.comparison.problemi.is_empty() {
                let discarded =
                    vault.discard(branch, "Conflitti rilevati sulla fotografia del fork");
                if discarded.is_ok() {
                    waiting = None;
                }
                error = Some(format!(
                    "fork preflight rejected the import; no merge attempted; branch discard: {discarded:?}"
                ));
            } else if !prepared.needs_write {
                vault.discard(branch, "Confronto senza modifiche applicabili")?;
                waiting = None;
            } else {
                match stage(
                    vault,
                    context,
                    branch,
                    project,
                    &prepared.entries,
                    &prepared,
                    is_text,
                ) {
                    Ok(written) if aside => done = written,
                    Ok(written) => match vault.merge(branch) {
                        Ok(_) => {
                            done = written;
                            applied = true;
                            waiting = None;
                        }
                        Err(e) => {
                            uncertain = true;
                            error = Some(format!(
                                "merge not confirmed; inspect waiting branch {branch} before retry: {e}"
                            ));
                        }
                    },
                    Err(e) => {
                        let discarded = vault.discard(branch, "Allineamento non applicato");
                        if discarded.is_ok() {
                            waiting = None;
                        }
                        error = Some(format!(
                            "staging failed before merge: {e}; branch discard: {discarded:?}"
                        ));
                    }
                }
            }
            Ok(())
        })();
        if let Err(e) = attempt {
            uncertain = true;
            error = Some(format!(
                "staging setup not confirmed; inspect project and waiting branch {waiting:?} before retry: {e}"
            ));
        }
    }
    let mut confirmed = false;
    let mut kept = base.references.len();
    if aside && error.is_none() {
        // Nothing was applied: the operational base moves only after a merge and a new import.
        if let Err(e) = vault.flush() {
            uncertain = true;
            error = Some(format!("flush of the waiting branch failed: {e}"));
        }
    } else if error.is_none() {
        if let Err(e) = vault.flush() {
            uncertain = true;
            error = Some(format!(
                "shared flush failed after application; do not assume nothing was written: {e}"
            ));
        } else {
            let confirmation = (|| -> Result<()> {
                let entries = &prepared.entries;
                let accepted_sources: BTreeSet<_> = prepared
                    .comparison
                    .nodi
                    .iter()
                    .filter(|r| accepted(r.esito))
                    .map(|r| r.chiave.as_str())
                    .collect();
                let mut intents: Vec<_> = base
                    .references
                    .iter()
                    .filter(|r| !accepted_sources.contains(r.source.as_str()))
                    .cloned()
                    .collect();
                for (key, entry) in entries
                    .iter()
                    .filter(|(key, _)| accepted_sources.contains(key.as_str()))
                {
                    for edge in entry["archi"].as_array().into_iter().flatten() {
                        intents.push(crate::knowledge_pending::reference(key, edge)?);
                    }
                }
                let remaining =
                    crate::knowledge_pending::remaining(vault, context, project, intents)?;
                let (after, _) = current(vault, context, project, &remaining)?;
                let mut next = base.clone();
                next.references = remaining;
                for (key, digest) in digests(entries) {
                    if after.get(&key) == Some(&digest) || prepared.kept.contains(&key) {
                        next.alignment.insert(key, digest);
                    }
                }
                for (key, when) in &prepared.retired_seen {
                    next.alignment.insert(key.clone(), retirement_digest(key));
                    next.alignment
                        .insert(answered_key(key), answered_digest(when));
                }
                if let Some(operational) = operational {
                    operational
                        .confirm_knowledge_state(project, &base, &next)
                        .and_then(|_| operational.flush())?;
                }
                kept = next.references.len();
                Ok(())
            })();
            match confirmation {
                Ok(()) => confirmed = true,
                Err(e) => {
                    error = Some(format!(
                        "knowledge applied, but operational alignment not confirmed: {e}"
                    ))
                }
            }
        }
    }
    prepared.comparison.prova = false;
    let mut summary = format!(
        "{} documenti, {} nodi, {} modifiche agli archi, {} sequenze; {} conflitti. Le modifiche presenti solo nel vault e i file mancanti non sono cancellati. Base operativa confermata: {}.",
        done.documenti,
        done.nodi,
        done.archi,
        done.sequenze,
        prepared.comparison.conflitti,
        confirmed
    );
    for branch in &branches {
        summary.push_str(&format!(
            " Conflitto su {}: ramo {}, branch_control merge prende il file, discard tiene il vault.",
            branch.chiave, branch.ramo
        ));
    }
    if let (true, Some(branch)) = (aside, waiting) {
        summary.push_str(&format!(
            " In attesa sul ramo {branch}: rivedi con branch_control diff, poi merge o discard."
        ));
    }
    if confirmed {
        summary.push_str(&format!(" Riferimenti operativi conservati: {kept}."));
    }
    if let Some(e) = &error {
        summary.push_str(&format!(" Errore: {e}"));
    }
    if uncertain {
        summary.push_str(" Esito incerto: controllare il vault prima di riprovare.");
    }
    done.cartella = folder(is_text);
    Ok(KnowledgeSync {
        risultato: done,
        confronto: prepared.comparison,
        applicato: applied,
        base_confermata: confirmed,
        esito_incerto: uncertain,
        ramo_attesa: waiting,
        rami_conflitto: branches,
        riferimenti_conservati: confirmed.then_some(kept),
        errore: error,
        testo: summary,
    })
}

/// The notes of a knowledge folder as their files hold them, by key.
pub fn folder_notes(repo: &Path) -> Result<BTreeMap<String, Value>> {
    Ok(crate::knowledge_compare::read_layer(repo)?.1)
}
