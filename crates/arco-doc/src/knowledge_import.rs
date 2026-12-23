//! K3c: the import of an E1 folder into an empty vault (docs/micropiano_k3-e1.md, «K3c nel
//! dettaglio», decided by coord-01 14b052ed). Everything is read and checked before anything is
//! written; then documents, sequences, keyed nodes and edges go into a staging branch that is
//! merged into main at the end, so a failure leaves the vault as it was.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use arco_core::{
    Claim, CorpusInput, DocumentFields, DocumentLinkInput, DocumentReference, DocumentTarget,
    DocumentWrite, Entity, FieldValue, Segment, SourceLocation, Vault,
};
use arco_proto::{
    AccessRing, BranchPolicy, BranchState, EdgeProperties, Endpoint, EpistemicStatus, GraphBatch,
    LineRange, NewEdge, NewNode, ReadContext, ScopeId, SourcedBatch, SourcedEdge, Uid,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::Serialize;
use serde_json::Value;

use crate::Result;

/// The waiting branch an import writes into before it merges.
pub(crate) const STAGING: &str = "arco-conoscenza";
use crate::knowledge::{
    DOCUMENT, FOLDER, FORMAT, RESERVED, entity_key, file_of, local_document_key,
};

/// An edge of the folder whose node of arrival is neither in the folder nor in the vault: it
/// belongs to another project and comes with K5. Not written, and listed (coord-01 14b052ed).
#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct External {
    pub da: String,
    pub predicato: String,
    pub a: String,
}

/// What an import wrote.
#[derive(Debug, Serialize)]
pub struct KnowledgeImport {
    pub progetto: String,
    pub cartella: &'static str,
    pub documenti: usize,
    pub nodi: usize,
    pub archi: usize,
    pub sequenze: usize,
    /// Edges to a node of another project, not written: a re-export does not have them.
    pub archi_esterni: Vec<External>,
}

pub(crate) fn text<'a>(entry: &'a Value, field: &str, key: &str) -> Result<&'a str> {
    entry[field]
        .as_str()
        .ok_or_else(|| format!("\"{key}\": the field \"{field}\" is missing or not text").into())
}

pub(crate) fn number(value: &Value, what: &str, key: &str) -> Result<u64> {
    value
        .as_u64()
        .ok_or_else(|| format!("\"{key}\": {what} is not a number").into())
}

fn small(value: &Value, what: &str, key: &str) -> Result<u32> {
    Ok(u32::try_from(number(value, what, key)?)?)
}

pub(crate) fn parsed<T: serde::de::DeserializeOwned>(
    value: &Value,
    what: &str,
    key: &str,
) -> Result<T> {
    serde_json::from_value(value.clone())
        .map_err(|error| format!("\"{key}\": {what}: {error}").into())
}

fn entity(value: &Value, key: &str) -> Result<Entity> {
    Ok(Entity {
        kind: text(value, "tipo", key)?.to_owned(),
        name: text(value, "nome", key)?.to_owned(),
    })
}

fn location(value: &Value, key: &str) -> Result<SourceLocation> {
    if let Some([first, last]) = value["righe"].as_array().map(Vec::as_slice) {
        return Ok(SourceLocation::Lines {
            first: small(first, "a line", key)?,
            last: small(last, "a line", key)?,
        });
    }
    if !value["pagina"].is_null() {
        return Ok(SourceLocation::Page(small(
            &value["pagina"],
            "a page",
            key,
        )?));
    }
    Ok(SourceLocation::SheetRow {
        sheet: text(value, "foglio", key)?.to_owned(),
        row: small(&value["riga"], "a row", key)?,
    })
}

pub(crate) fn original(entry: &Value, key: &str) -> Result<Vec<u8>> {
    let bytes = match (&entry["testo"], &entry["testo_base64"]) {
        (Value::String(text), Value::Null) => text.as_bytes().to_vec(),
        (Value::Null, Value::String(encoded)) => BASE64.decode(encoded)?,
        _ => return Err(format!("\"{key}\": the original needs testo or testo_base64").into()),
    };
    if blake3::hash(&bytes).to_hex().as_str() != text(entry, "blake3", key)? {
        return Err(format!("\"{key}\": the original does not match its blake3").into());
    }
    Ok(bytes)
}

fn attributes(value: &Value) -> Result<Vec<u8>> {
    Ok(match value {
        Value::Null => Vec::new(),
        Value::Object(map) if map.len() == 1 && map.contains_key("non_json_base64") => {
            let encoded = map["non_json_base64"]
                .as_str()
                .ok_or("non_json_base64 is not text")?;
            BASE64.decode(encoded)?
        }
        other => serde_json::to_vec(other)?,
    })
}

/// Every file under `folder`, relative and with `/`.
pub(crate) fn files_under(folder: &Path, prefix: &str, out: &mut BTreeSet<String>) -> Result<()> {
    for item in std::fs::read_dir(folder)? {
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| "a file name of the folder is not UTF-8")?;
        let relative = format!("{prefix}{name}");
        if item.file_type()?.is_dir() {
            files_under(&item.path(), &format!("{relative}/"), out)?;
        } else {
            out.insert(relative);
        }
    }
    Ok(())
}

/// Imports `<repo>/conoscenza/arco` into a vault that holds no document or node besides its own
/// (`arco-graph/`). A vault without a project takes the folder's; another project is refused.
/// `by` is the session written in the project register.
pub fn import_knowledge(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    by: &str,
) -> Result<KnowledgeImport> {
    let (index, entries) = read_knowledge(repo)?;
    import_entries(vault, context, by, &index, &entries)
}

/// Refuses a vault an import cannot write: also asked before taking the pre-import backup.
pub fn check_import_target(vault: &Vault, context: &ReadContext) -> Result<()> {
    // R-015: an import stopped halfway (shutdown, kill, power) leaves its waiting branch
    // active, and its nodes would make the vault look not empty. Say which branch it is.
    if let Some(stopped) = vault
        .branches_for(context)?
        .into_iter()
        .find(|branch| branch.name == STAGING && branch.state == BranchState::Active)
    {
        return Err(format!(
            "an earlier import stopped halfway: branch {}, discard it with branch_control discard",
            stopped.branch_id
        )
        .into());
    }
    let others = vault.nodes_besides(RESERVED)?;
    if others > 0 {
        return Err(format!(
            "the vault is not empty ({others} documents or nodes): K3c imports only into an empty vault"
        )
        .into());
    }
    Ok(())
}

use crate::knowledge::RETIRED;

pub(crate) fn read_knowledge(repo: &Path) -> Result<(Value, BTreeMap<String, Value>)> {
    read_folder(repo, false)
}

/// The same checks for the folder of a layer, whose format a plain import does not read.
pub(crate) fn read_layer_knowledge(repo: &Path) -> Result<(Value, BTreeMap<String, Value>)> {
    read_folder(repo, true)
}

fn read_folder(repo: &Path, layer: bool) -> Result<(Value, BTreeMap<String, Value>)> {
    let folder = repo.join(FOLDER);
    let index: Value = serde_json::from_slice(
        &std::fs::read(folder.join("indice.json"))
            .map_err(|error| format!("{FOLDER}/indice.json: {error}"))?,
    )?;
    if layer && index["formato"] == crate::knowledge::FORMAT_LAYER {
    } else if index["formato"] == crate::knowledge::FORMAT_LAYER {
        return Err(format!(
            "the folder is {}, a distributed layer: it is not imported as plain knowledge",
            crate::knowledge::FORMAT_LAYER
        )
        .into());
    } else if index["formato"] != FORMAT && index["formato"] != crate::knowledge::FORMAT_RETIREMENTS
    {
        return Err(format!("the folder is not {FORMAT}").into());
    }
    // Read and check everything first.
    let mut present = BTreeSet::new();
    files_under(&folder, "", &mut present)?;
    present.remove("indice.json");
    let mut entries: BTreeMap<String, Value> = BTreeMap::new();
    let mut retired = BTreeMap::new();
    let mut restored = BTreeSet::new();
    for item in index["nodi"].as_array().ok_or("indice.json has no nodi")? {
        let key = text(item, "chiave", "indice.json")?;
        let file = text(item, "file", key)?;
        if entries.contains_key(key) || retired.contains_key(key) {
            return Err(format!("\"{key}\" is twice in indice.json").into());
        }
        if file_of(key)? != file {
            return Err(format!("\"{key}\": its file is not {file}").into());
        }
        if !present.remove(file) {
            return Err(format!("\"{key}\": the file {file} is missing").into());
        }
        let bytes = std::fs::read(folder.join(file))?;
        if blake3::hash(&bytes).to_hex().as_str() != text(item, "blake3", key)? {
            return Err(format!("\"{key}\": the file {file} does not match its blake3").into());
        }
        let mut entry: Value = serde_json::from_slice(&bytes)?;
        if entry["chiave"] != key {
            return Err(format!("the file {file} holds another key").into());
        }
        if take_restored(&mut entry) {
            restored.insert(key.to_owned());
        }
        if is_retirement(&entry)? {
            retired.insert(key.to_owned(), entry["quando"].clone());
        } else {
            entries.insert(key.to_owned(), entry);
        }
    }
    if !present.is_empty() {
        let quoted: Vec<_> = present.iter().map(|file| format!("\"{file}\"")).collect();
        return Err(format!(
            "files that indice.json does not name: {}",
            quoted.join(", ")
        )
        .into());
    }

    Ok((with_retired(index, retired, restored), entries))
}

/// K7: a retired node travels as `{"chiave", "stato": "ritirata"}` and nothing else.
pub(crate) fn is_retirement(entry: &Value) -> Result<bool> {
    if entry["stato"] != RETIRED {
        return Ok(false);
    }
    if entry.as_object().is_some_and(|fields| fields.len() == 3) && entry["quando"].is_i64() {
        Ok(true)
    } else {
        Err(format!(
            "\"{}\": a retirement holds only chiave, stato and quando",
            entry["chiave"]
        )
        .into())
    }
}

/// The restore mark is not content: it leaves the entry and goes to `ripristinate`.
pub(crate) fn take_restored(entry: &mut Value) -> bool {
    entry
        .as_object_mut()
        .and_then(|fields| fields.remove(crate::knowledge::RESTORED))
        .is_some_and(|mark| mark == true)
}

/// Retirements stay apart from the entries: `ritirate` in the index, never written as nodes.
pub(crate) fn with_retired(
    mut index: Value,
    retired: BTreeMap<String, Value>,
    restored: BTreeSet<String>,
) -> Value {
    index["ritirate"] = Value::Object(retired.into_iter().collect());
    index["ripristinate"] = restored.into_iter().collect::<Vec<_>>().into();
    index
}

/// Shared read-only preflight for E1/E2. Final document inputs use the core's actual content
/// checks; no project, scope, branch or alignment is manufactured by validating a folder.
pub(crate) fn validate_entries(
    vault: Option<&Vault>,
    context: &ReadContext,
    index: &Value,
    entries: &BTreeMap<String, Value>,
) -> Result<BTreeMap<String, ScopeId>> {
    let project = text(index, "progetto", "indice.json")?;
    arco_core::check_project_name(project)?;
    let mut scopes = BTreeMap::new();
    let mut missing = BTreeSet::new();
    for (key, entry) in entries {
        let name = text(entry, "scope", key)?;
        if scopes.contains_key(name) || missing.contains(name) {
            continue;
        }
        let scope = if name == "global" {
            Some(0)
        } else {
            vault.map(|v| v.find_scope(name)).transpose()?.flatten()
        };
        let Some(scope) = scope else {
            missing.insert(name.to_owned());
            continue;
        };
        if scope != 0 && !context.allowed_scopes.contains(&scope) {
            return Err(format!("the scope \"{name}\" is outside the session").into());
        }
        scopes.insert(name.to_owned(), scope);
    }
    if !missing.is_empty() {
        return Err(format!(
            "scopes not registered in the vault: {}",
            missing
                .into_iter()
                .map(|name| format!("\"{name}\""))
                .collect::<Vec<_>>()
                .join(", ")
        )
        .into());
    }
    for (key, entry) in entries {
        let scope = scopes[text(entry, "scope", key)?];
        let ring: AccessRing = parsed(&entry["anello"], "anello", key)?;
        if ring > AccessRing::Operational {
            return Err(
                format!("\"{key}\": shared knowledge takes only Public and Operational").into(),
            );
        }
        if ring > context.max_ring {
            return Err("classification exceeds the operator context".into());
        }
        parsed::<EpistemicStatus>(&entry["stato"], "stato", key)?;
        u8::try_from(number(&entry["orizzonte"], "orizzonte", key)?)?;
        original(entry, key)?;
        if entry["tipo"] == DOCUMENT {
            document_from_entry(project, key, entry, scope)?.validate_final_input()?;
        } else {
            let node = native_from_entry(key, entry, scope)?;
            arco_core::check_node_key(key)?;
            if node.kind.trim().is_empty() {
                return Err("node kind is empty".into());
            }
        }
    }
    for (key, entry) in entries {
        for edge in entry["archi"].as_array().into_iter().flatten() {
            let predicate = text(edge, "predicato", key)?;
            if predicate.trim().is_empty() || predicate.len() >= u16::MAX as usize {
                return Err(format!("\"{key}\": invalid edge predicate").into());
            }
            text(edge, "a", key)?;
            arco_core::validate_edge_properties(
                &properties_from_entry(key, edge)?,
                !edge["citazione"].is_null(),
            )?;
            if let citation @ Value::Object(_) = &edge["citazione"] {
                text(citation, "documento", key)?;
                let Some([first, last]) = citation["righe"].as_array().map(Vec::as_slice) else {
                    return Err(format!("\"{key}\": a citation needs righe").into());
                };
                let first = small(first, "a line", key)?;
                let last = small(last, "a line", key)?;
                if first == 0 || last < first {
                    return Err("citation line range is outside the document".into());
                }
                crate::knowledge_pending::validate_citation(
                    vault,
                    context,
                    0,
                    project,
                    &crate::knowledge_pending::reference(key, edge)?,
                    entries,
                )?;
            } else if !edge["citazione"].is_null() {
                return Err(format!("\"{key}\": invalid citation").into());
            }
        }
    }
    let mut sequences = BTreeMap::new();
    for sequence in index["sequenze"].as_array().into_iter().flatten() {
        let name = text(sequence, "nome", "indice.json")?;
        if name.trim().is_empty() || name.len() > arco_core::SEQUENCE_NAME_BYTES {
            return Err("a sequence name needs 1 to 256 bytes of text".into());
        }
        let last = number(&sequence["ultimo"], "ultimo", name)?;
        if sequences.insert(name, last).is_some() {
            return Err(format!("the sequence \"{name}\" is repeated in indice.json").into());
        }
    }
    let mut slots = BTreeSet::new();
    for (key, entry) in entries {
        if let sequence @ Value::Object(_) = &entry["sequenza"] {
            let name = text(sequence, "nome", key)?;
            let number = number(&sequence["numero"], "a sequence number", key)?;
            let last = sequences
                .get(name)
                .ok_or_else(|| format!("the sequence \"{name}\" is not in indice.json"))?;
            if entry["tipo"] != DOCUMENT || number == 0 || number > *last {
                return Err(
                    "a sequence number is outside its counter or does not name a document".into(),
                );
            }
            if !slots.insert((name, number)) {
                return Err("two documents name the same sequence number".into());
            }
        } else if !entry["sequenza"].is_null() {
            return Err(format!("\"{key}\": invalid sequence").into());
        }
    }
    Ok(scopes)
}

/// Apply a checked E1 or E2 data set without creating intermediate export files.
pub(crate) fn import_entries(
    vault: &Vault,
    context: &ReadContext,
    by: &str,
    index: &Value,
    entries: &BTreeMap<String, Value>,
) -> Result<KnowledgeImport> {
    let project = text(index, "progetto", "indice.json")?.to_owned();
    match vault.project()? {
        Some(own) if own != project => {
            return Err(
                format!("the vault has the project \"{own}\", the folder \"{project}\"").into(),
            );
        }
        _ => {}
    }
    let mut bound = entries.clone();
    crate::knowledge_pending::bind_hashes(Some(vault), context, 0, &project, &mut bound, &[])?;
    let entries = &bound;
    check_import_target(vault, context)?;

    let scopes = validate_entries(Some(vault), context, index, entries)?;
    let ring = entries.iter().try_fold(
        AccessRing::Public,
        |ring, (key, entry)| -> Result<AccessRing> {
            Ok(ring.max(parsed(&entry["anello"], "anello", key)?))
        },
    )?;

    // The project goes in before the waiting branch: its register line is numbered, and
    // sequences live only on main. A vault without a project takes the folder's even when
    // the import fails afterwards; the next import of the same folder goes on from there.
    if vault.project()?.is_none() {
        vault.set_project(&project, false, by)?;
    }
    let main = vault
        .branches_for(context)?
        .into_iter()
        .find(|branch| branch.branch_id == 0)
        .ok_or("the session does not see the main branch")?;
    let mut policy_scopes = BTreeSet::from_iter(main.required_scopes);
    policy_scopes.extend(scopes.values().copied().filter(|id| *id != 0));
    let branch = vault
        .fork_with_policy(
            0,
            STAGING,
            "Importazione della conoscenza E1",
            Some(BranchPolicy {
                ring: main.branch_ring.max(ring),
                scopes: policy_scopes.into_iter().collect(),
            }),
        )?
        .branch_id;
    let written = match stage(vault, context, branch, &project, index, entries, &scopes) {
        Ok(written) => written,
        Err(error) => {
            vault.discard(branch, "Importazione interrotta")?;
            return Err(error);
        }
    };
    vault.merge(branch)?;
    Ok(written)
}

pub(crate) fn document_from_entry(
    project: &str,
    key: &str,
    entry: &Value,
    scope_id: ScopeId,
) -> Result<DocumentWrite> {
    let local = local_document_key(project, key);
    let segments = entry["segmenti"]
        .as_array()
        .ok_or_else(|| format!("\"{key}\": segmenti missing"))?
        .iter()
        .map(|segment| {
            Ok(Segment {
                location: location(&segment["luogo"], key)?,
                text: text(segment, "testo", key)?.to_owned(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let claims = entry["affermazioni"]
        .as_array()
        .ok_or_else(|| format!("\"{key}\": affermazioni missing"))?
        .iter()
        .map(|claim| {
            Ok(Claim {
                subject: entity(&claim["soggetto"], key)?,
                predicate: text(claim, "predicato", key)?.to_owned(),
                object: entity(&claim["oggetto"], key)?,
                segment: small(&claim["segmento"], "a segment", key)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let fields = match &entry["campi"] {
        Value::Null => None,
        fields => Some(DocumentFields {
            subject: entity(&fields["soggetto"], key)?,
            fields: parsed::<BTreeMap<String, FieldValue>>(&fields["valori"], "valori", key)?,
        }),
    };
    let links = match &entry["riferimenti"] {
        Value::Null => None,
        links => Some(DocumentLinkInput {
            aliases: parsed(&links["alias"], "alias", key)?,
            references: links["a"]
                .as_array()
                .ok_or_else(|| format!("\"{key}\": riferimenti without a"))?
                .iter()
                .map(|reference| {
                    let target = match (&reference["documento"], &reference["alias"]) {
                        (Value::String(to), Value::Null) => {
                            DocumentTarget::Key(local_document_key(project, to))
                        }
                        (Value::Null, Value::String(alias)) => DocumentTarget::Alias(alias.clone()),
                        _ => {
                            return Err(
                                format!("\"{key}\": a reference needs documento or alias").into()
                            );
                        }
                    };
                    Ok(DocumentReference {
                        target,
                        line: small(&reference["riga"], "a line", key)?,
                    })
                })
                .collect::<Result<Vec<_>>>()?,
        }),
    };
    let mut write = DocumentWrite::new(CorpusInput {
        key: local,
        title: text(entry, "titolo", key)?.to_owned(),
        original: original(entry, key)?,
        ring: parsed(&entry["anello"], "anello", key)?,
        scope: scope_id,
        segments,
        claims,
    });
    write.fields = fields;
    write.links = links;
    Ok(write)
}

pub(crate) fn native_from_entry(key: &str, entry: &Value, scope_id: ScopeId) -> Result<NewNode> {
    Ok(NewNode {
        status: parsed(&entry["stato"], "stato", key)?,
        horizon: u8::try_from(number(&entry["orizzonte"], "orizzonte", key)?)?,
        kind: text(entry, "tipo", key)?.to_owned(),
        original: original(entry, key)?,
        access_ring: parsed(&entry["anello"], "anello", key)?,
        scope_id,
        key: Some(key.to_owned()),
    })
}

pub(crate) fn properties_from_entry(key: &str, edge: &Value) -> Result<EdgeProperties> {
    Ok(EdgeProperties {
        status: parsed::<EpistemicStatus>(&edge["stato"], "stato", key)?,
        weight_cost: edge["costo"]
            .as_f64()
            .ok_or_else(|| format!("\"{key}\": costo is not a number"))?
            as f32,
        confidence: u8::try_from(number(&edge["confidenza"], "confidenza", key)?)?,
        attrs_json: attributes(&edge["attributi"])?,
    })
}

pub(crate) fn citation_hash(citation: &Value) -> Result<Option<[u8; 32]>> {
    match citation.get("blake3") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(hex)) => Ok(Some(
            *blake3::Hash::from_hex(hex)
                .map_err(|_| "invalid citation blake3 hash")?
                .as_bytes(),
        )),
        _ => Err("citation blake3 must be a content hash".into()),
    }
}

fn stage(
    vault: &Vault,
    context: &ReadContext,
    branch: arco_proto::BranchId,
    project: &str,
    index: &Value,
    entries: &BTreeMap<String, Value>,
    scopes: &BTreeMap<String, ScopeId>,
) -> Result<KnowledgeImport> {
    let scope =
        |entry: &Value, key: &str| -> Result<ScopeId> { Ok(scopes[text(entry, "scope", key)?]) };
    let mut uids: BTreeMap<String, Uid> = BTreeMap::new();
    let mut numbered: BTreeMap<String, Vec<(u64, String)>> = BTreeMap::new();
    let mut documents = 0;
    for (key, entry) in entries
        .iter()
        .filter(|(_, entry)| entry["tipo"] == DOCUMENT)
    {
        let local = local_document_key(project, key);
        let write = document_from_entry(project, key, entry, scope(entry, key)?)?;
        if let Value::Object(sequence) = &entry["sequenza"] {
            numbered
                .entry(text(&entry["sequenza"], "nome", key)?.to_owned())
                .or_default()
                .push((
                    number(&sequence["numero"], "a sequence number", key)?,
                    local.clone(),
                ));
        }
        let done = vault
            .transact(branch, vec![write])?
            .pop()
            .ok_or("missing imported document")?;
        uids.insert(key.clone(), done.document.uid);
        // A document is written Extracted with horizon 0; its own state and horizon come back on
        // its node (graph_update_node does the same).
        let status: EpistemicStatus = parsed(&entry["stato"], "stato", key)?;
        let horizon = u8::try_from(number(&entry["orizzonte"], "orizzonte", key)?)?;
        if (status, horizon) != (EpistemicStatus::default(), 0) {
            vault.update_node_cognition(
                branch,
                done.document.uid,
                Some(status),
                Some(horizon),
                context,
            )?;
        }
        // The entities the document names get the key the export gives them.
        for claim in &done.document.claims {
            for (uid, named) in [
                (claim.subject_uid, &claim.subject),
                (claim.object_uid, &claim.object),
            ] {
                uids.entry(entity_key(project, &named.kind, &named.name))
                    .or_insert(uid);
            }
        }
        if let (Some(subject), Value::Object(_)) = (done.subject_uid, &entry["campi"]) {
            let named = entity(&entry["campi"]["soggetto"], key)?;
            uids.entry(entity_key(project, &named.kind, &named.name))
                .or_insert(subject);
        }
        documents += 1;
    }

    let mut sequences = 0;
    for sequence in index["sequenze"].as_array().into_iter().flatten() {
        let name = text(sequence, "nome", "indice.json")?;
        let mut entries = numbered.remove(name).unwrap_or_default();
        entries.sort();
        vault.restore_sequence(
            branch,
            name,
            number(&sequence["ultimo"], "ultimo", name)?,
            &entries,
        )?;
        sequences += 1;
    }
    if let Some(name) = numbered.keys().next() {
        return Err(format!("the sequence \"{name}\" is not in indice.json").into());
    }

    let nodes: Vec<(&String, &Value)> = entries
        .iter()
        .filter(|(_, entry)| entry["tipo"] != DOCUMENT)
        .collect();
    if !nodes.is_empty() {
        let batch = nodes
            .iter()
            .map(|(key, entry)| native_from_entry(key, entry, scope(entry, key)?))
            .collect::<Result<Vec<_>>>()?;
        let commit = vault.graph_put_batch_on(
            branch,
            GraphBatch {
                nodes: batch,
                edges: vec![],
            },
        )?;
        for ((key, _), uid) in nodes.iter().zip(commit.nodes) {
            uids.insert((*key).clone(), uid);
        }
    }

    let mut plain = Vec::new();
    let mut sourced: BTreeMap<Uid, (arco_core::DocumentVersion, Vec<SourcedEdge>)> =
        BTreeMap::new();
    let mut external = Vec::new();
    let mut count = 0;
    for (key, entry) in entries {
        for edge in entry["archi"].as_array().into_iter().flatten() {
            let predicate = text(edge, "predicato", key)?.to_owned();
            let to = text(edge, "a", key)?;
            let Some(&target) = uids.get(to) else {
                external.push(External {
                    da: key.clone(),
                    predicato: predicate,
                    a: to.to_owned(),
                });
                continue;
            };
            let relation = NewEdge {
                properties: properties_from_entry(key, edge)?,
                source: Endpoint::Existing(uids[key]),
                predicate,
                target: Endpoint::Existing(target),
            };
            match &edge["citazione"] {
                Value::Null => plain.push(relation),
                citation => {
                    let cited = text(citation, "documento", key)?;
                    let Some(pin) = crate::knowledge_pending::resolve_citation(
                        vault, context, branch, project, citation,
                    )?
                    else {
                        external.push(External {
                            da: key.clone(),
                            predicato: relation.predicate,
                            a: cited.to_owned(),
                        });
                        continue;
                    };
                    let Some([first, last]) = citation["righe"].as_array().map(Vec::as_slice)
                    else {
                        return Err(format!("\"{key}\": a citation needs righe").into());
                    };
                    sourced
                        .entry(pin.uid)
                        .or_insert_with(|| (pin.clone(), vec![]))
                        .1
                        .push(SourcedEdge {
                            edge: relation,
                            lines: LineRange {
                                first: small(first, "a line", key)?,
                                last: small(last, "a line", key)?,
                            },
                        });
                }
            }
            count += 1;
        }
    }
    if !plain.is_empty() {
        vault.graph_put_batch_on(
            branch,
            GraphBatch {
                nodes: vec![],
                edges: plain,
            },
        )?;
    }
    for (_, (pin, edges)) in sourced {
        vault.graph_put_pinned_batch_on(
            branch,
            SourcedBatch {
                document: pin.uid,
                nodes: vec![],
                edges,
            },
            pin,
            context,
        )?;
    }
    external.sort();
    Ok(KnowledgeImport {
        progetto: project.to_owned(),
        cartella: FOLDER,
        documenti: documents,
        nodi: nodes.len(),
        archi: count,
        sequenze: sequences,
        archi_esterni: external,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::export_knowledge;
    use arco_core::{PersistMode, VaultOptions};

    fn vault(dir: &Path, name: &str) -> Vault {
        let options = VaultOptions {
            main_branch_ring: Some(AccessRing::Operational),
            ..VaultOptions::default()
        };
        Vault::open_with_options(dir.join(name), PersistMode::Buffer, options).unwrap()
    }

    fn files(folder: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let mut names = BTreeSet::new();
        files_under(folder, "", &mut names).unwrap();
        for name in names {
            out.insert(name.clone(), std::fs::read(folder.join(name)).unwrap());
        }
    }

    /// An edge cited from the lines of a document comes back cited from the same lines of the
    /// imported document (the CLI has no way to write one: this is the library's).
    #[test]
    fn a_cited_edge_comes_back_cited_from_the_same_lines() {
        let dir = tempfile::tempdir().unwrap();
        let context = ReadContext {
            max_ring: AccessRing::Operational,
            ..ReadContext::default()
        };
        let source = vault(dir.path(), "a");
        source.set_project("arco-graph", false, "prova").unwrap();
        let document = source
            .transact(
                0,
                vec![DocumentWrite::new(CorpusInput {
                    key: "note/riunione.md".into(),
                    title: "Riunione".into(),
                    original: b"riga uno\nsi sceglie ESP32\nriga tre\n".to_vec(),
                    ring: AccessRing::Public,
                    scope: 0,
                    segments: vec![],
                    claims: vec![],
                })],
            )
            .unwrap()
            .remove(0)
            .document
            .uid;
        let key = |name: &str| Some(format!("arco-graph:decisione/{name}"));
        let nodes = source
            .graph_put_batch_on(
                0,
                GraphBatch {
                    nodes: ["a", "b"]
                        .into_iter()
                        .map(|name| NewNode {
                            key: key(name),
                            ..NewNode::public("decisione", name.as_bytes())
                        })
                        .collect(),
                    edges: vec![],
                },
            )
            .unwrap()
            .nodes;
        source
            .graph_put_sourced_batch_on(
                0,
                SourcedBatch {
                    document,
                    nodes: vec![],
                    edges: vec![SourcedEdge {
                        edge: NewEdge {
                            properties: EdgeProperties::default(),
                            source: Endpoint::Existing(nodes[0]),
                            predicate: "segue".into(),
                            target: Endpoint::Existing(nodes[1]),
                        },
                        lines: LineRange { first: 2, last: 2 },
                    }],
                },
            )
            .unwrap();
        let first = dir.path().join("primo");
        let exported = export_knowledge(&source, &context, &first, true).unwrap();
        assert_eq!(exported.archi, 1, "{exported:?}");

        let target = vault(dir.path(), "b");
        let imported = import_knowledge(&target, &context, &first, "prova").unwrap();
        assert_eq!(
            (imported.documenti, imported.nodi, imported.archi),
            (1, 2, 1)
        );
        let second = dir.path().join("secondo");
        export_knowledge(&target, &context, &second, true).unwrap();
        let (mut a, mut b) = (BTreeMap::new(), BTreeMap::new());
        files(&first.join(FOLDER), &mut a);
        files(&second.join(FOLDER), &mut b);
        assert_eq!(a, b);
        let edge: Value = serde_json::from_slice(&b["decisione/a.json"]).unwrap();
        assert_eq!(
            edge["archi"][0]["citazione"],
            serde_json::json!({"documento":"arco-graph:documento/note/riunione.md","righe":[2,2],
                "blake3":blake3::hash(&source.snapshot_for(0,None,&context).unwrap().original(document).unwrap().unwrap()).to_hex().to_string()})
        );
    }
}
