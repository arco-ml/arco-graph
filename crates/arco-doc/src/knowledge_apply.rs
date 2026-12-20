//! K5b2: one read-only plan, then a waiting branch and a guarded merge.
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
    pub riferimenti_conservati: Option<usize>,
    pub errore: Option<String>,
    pub testo: String,
}

struct Sequence {
    name: String,
    last: u64,
    rows: Vec<(u64, String)>,
}

pub(crate) struct ImportPlan {
    pub comparison: KnowledgeComparison,
    scopes: BTreeMap<String, ScopeId>,
    selected: BTreeSet<String>,
    sequences: Vec<Sequence>,
    needs_write: bool,
    edge_entries: BTreeMap<String, Value>,
    entries: BTreeMap<String, Value>,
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

pub(crate) fn plan(
    vault: &Vault,
    context: &ReadContext,
    branch: BranchId,
    index: &Value,
    entries: &BTreeMap<String, Value>,
    state: &KnowledgeState,
    is_text: bool,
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
    Ok(ImportPlan {
        comparison,
        scopes,
        selected,
        sequences,
        needs_write,
        edge_entries,
        entries: normalized,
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
    done.archi_esterni.sort();
    done.archi_esterni.dedup();
    Ok(done)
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
    if std::ptr::eq(vault, operational) {
        return Err("the operational vault must differ from the shared vault".into());
    }
    let (index, entries) = read(repo, is_text)?;
    let project = text(&index, "progetto", "indice.json")?;
    let base = operational.knowledge_state(project)?;
    let mut prepared = plan(vault, context, 0, &index, &entries, &base, is_text)?;
    // A pin captured in the first read is intent, not the next active head.
    let entries = prepared.entries.clone();
    let mut done = empty(project, is_text);
    let mut applied = false;
    let mut error = None;
    let mut uncertain = false;
    let mut waiting = None;
    if prepared.comparison.conflitti > 0 {
        error = Some("knowledge conflicts found; no merge attempted".into());
    } else if !prepared.comparison.problemi.is_empty() {
        error = Some("import preflight found a blocking condition; no merge attempted".into());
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
                    STAGING,
                    "Allineamento selettivo della conoscenza",
                    None,
                    Some(policy),
                    context,
                )?
                .branch_id;
            waiting = Some(branch);
            // The fork is the comparison snapshot: a change between initial read and fork cannot
            // be treated as still equal to the old base. Merge guards later changes on main.
            prepared = match plan(vault, context, branch, &index, &entries, &base, is_text) {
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
    if error.is_none() {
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
                    if after.get(&key) == Some(&digest) {
                        next.alignment.insert(key, digest);
                    }
                }
                operational
                    .confirm_knowledge_state(project, &base, &next)
                    .and_then(|_| operational.flush())?;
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
        riferimenti_conservati: confirmed.then_some(kept),
        errore: error,
        testo: summary,
    })
}
