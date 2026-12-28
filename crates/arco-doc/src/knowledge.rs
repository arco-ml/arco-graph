//! K3a: the export E1 of the shared knowledge of a project (docs/micropiano_k3-e1.md).
//!
//! One canonical JSON file per keyed node of the project, `conoscenza/arco/<tipo>/<nome>.json`,
//! with its outgoing edges by key, and `indice.json`. Nothing local travels: no UID, no
//! predicate or scope number. Two exports of the same vault give the same bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use arco_core::{DocumentTarget, Entity, SourceLocation, Vault};
use arco_proto::{AccessRing, ReadContext, Uid};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::Serialize;
use serde_json::{Value, json};
use unicode_normalization::{UnicodeNormalization, is_nfc};

use crate::Result;

/// The folder of E1 inside a repository, as written in results (relative, `/`).
pub const FOLDER: &str = "conoscenza/arco";
/// The kind of the node of a document (arco-core corpus).
pub(crate) const DOCUMENT: &str = "document";
/// The format written in `indice.json`.
pub const FORMAT: &str = "arco-conoscenza/1";

/// An edge that did not go into the export, and why.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Skipped {
    pub da: String,
    pub predicato: String,
    pub motivo: &'static str,
}

/// What an export wrote.
#[derive(Debug, Serialize)]
pub struct KnowledgeExport {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub versioni_superate: Vec<crate::SupersededCitation>,
    pub progetto: String,
    pub cartella: &'static str,
    /// Keyed graph nodes of the project, one file each.
    pub nodi: usize,
    /// Documents of the project, one file each (K3b).
    pub documenti: usize,
    pub archi: usize,
    /// Graph nodes without a stable key: they stay local (K1). Documents and the entities that
    /// visible documents name have a key computed at export and are not counted here.
    pub nodi_senza_chiave: usize,
    /// Nodes and documents keyed under another project: they are that project's to export.
    pub nodi_di_altri_progetti: usize,
    /// Edges not exported, each with its reason (coord-01, d556419a).
    pub archi_saltati: Vec<Skipped>,
    /// Documents whose title, segments, claims or fields hold text that is not NFC: the file has
    /// it in NFC, so that text does not come back byte for byte (the original does).
    pub testi_normalizzati: Vec<String>,
    /// K6: texts where a path inside the repository was made relative.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub percorsi_resi_relativi: Vec<crate::Relativized>,
}

/// Canonical JSON: every string in NFC, object keys in byte order at every depth, no spaces, a
/// final LF.
pub fn canonical(value: &Value) -> String {
    let mut out = String::new();
    write_canonical(value, &mut out);
    out.push('\n');
    out
}

fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<&String, &Value> = map.iter().collect();
            out.push('{');
            for (index, (key, item)) in sorted.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(key.nfc().collect()).to_string());
                out.push(':');
                write_canonical(item, out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        Value::String(text) => out.push_str(&Value::String(text.nfc().collect()).to_string()),
        scalar => out.push_str(&scalar.to_string()),
    }
}

/// The file of a key `<progetto>:<tipo>/<nome>`, relative to the E1 folder: `<tipo>/<nome>.json`.
/// In the name, `%` and the characters Windows refuses become `%XX`, so the path is the same on
/// Windows and Linux and goes back to the key one to one. A name Windows keeps for devices
/// (CON, NUL, COM1…) or that ends with a dot gets its first or last character encoded.
pub fn file_of(key: &str) -> Result<String> {
    let (_, rest) = key
        .split_once(':')
        .ok_or("a node key has the form <progetto>:<tipo>/<nome>")?;
    let (kind, name) = rest
        .split_once('/')
        .ok_or("a node key has the form <progetto>:<tipo>/<nome>")?;
    let mut encoded = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(
            c,
            '%' | '/' | ':' | '<' | '>' | '"' | '\\' | '|' | '?' | '*'
        ) {
            let mut bytes = [0; 4];
            for byte in c.encode_utf8(&mut bytes).bytes() {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        } else {
            encoded.push(c);
        }
    }
    let stem = encoded
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if device {
        encoded = format!("%{:02X}{}", encoded.as_bytes()[0], &encoded[1..]);
    }
    if encoded.ends_with('.') {
        encoded.truncate(encoded.len() - 1);
        encoded.push_str("%2E");
    }
    Ok(format!("{kind}/{encoded}.json"))
}

fn ring_name(ring: AccessRing) -> Result<Value> {
    Ok(serde_json::to_value(ring)?)
}

pub(crate) fn attributes(bytes: &[u8]) -> Value {
    if bytes.is_empty() {
        return Value::Null;
    }
    match serde_json::from_slice::<Value>(bytes) {
        Ok(value) => value,
        Err(_) => json!({ "non_json_base64": BASE64.encode(bytes) }),
    }
}

/// The reserved prefix of the vault's own documents (project and register): never exported.
pub(crate) const RESERVED: &str = "arco-graph/";
/// The documents of arco-plan: `plan/<tipo>/<id>` in the vault, `arco-plan:<tipo>/<id>` in E1.
const PLAN_LOCAL: &str = "plan/";
const PLAN_PROJECT: &str = "arco-plan:";
/// The type of the documents that have no key of their own form.
const DOCUMENT_TYPE: &str = "documento";

/// The E1 key of a document key of the vault (K3b, coord-01 f7ae20c1). `plan/<tipo>/<id>` becomes
/// `arco-plan:<tipo>/<id>`; a key that already has the form `<progetto>:<tipo>/<nome>` stays; any
/// other key becomes `<project>:documento/<key>`. A key that the way back would read otherwise is
/// wrapped too, so [`local_document_key`] always gives the key back.
pub fn document_key(project: &str, key: &str) -> String {
    if let Some(rest) = key.strip_prefix(PLAN_LOCAL) {
        return format!("{PLAN_PROJECT}{rest}");
    }
    let wrapped = format!("{project}:{DOCUMENT_TYPE}/");
    let keyed = key.split_once(':').is_some_and(|(owner, rest)| {
        arco_core::check_node_key(key).is_ok() && !owner.is_empty() && rest.contains('/')
    });
    if keyed && !key.starts_with(PLAN_PROJECT) && !key.starts_with(&wrapped) {
        key.to_owned()
    } else {
        format!("{wrapped}{key}")
    }
}

/// The document key of the vault for an E1 key written by [`document_key`].
pub fn local_document_key(project: &str, key: &str) -> String {
    if let Some(rest) = key.strip_prefix(&format!("{project}:{DOCUMENT_TYPE}/")) {
        return rest.to_owned();
    }
    if let Some(rest) = key.strip_prefix(PLAN_PROJECT) {
        return format!("{PLAN_LOCAL}{rest}");
    }
    key.to_owned()
}

/// The E1 key of an entity: `<project>:<tipo>/<nome>`, both as the corpus tells entities apart.
pub fn entity_key(project: &str, kind: &str, name: &str) -> String {
    format!(
        "{project}:{}/{}",
        arco_core::entity_label(kind),
        arco_core::entity_label(name)
    )
}

fn entity(entity: &Entity) -> Value {
    json!({"tipo": entity.kind, "nome": entity.name})
}

fn location(location: &SourceLocation) -> Value {
    match location {
        SourceLocation::Lines { first, last } => json!({"righe": [first, last]}),
        SourceLocation::Page(page) => json!({"pagina": page}),
        SourceLocation::SheetRow { sheet, row } => json!({"foglio": sheet, "riga": row}),
    }
}

/// Whether a value holds a string that NFC would change.
fn changes_in_nfc(value: &Value) -> bool {
    match value {
        Value::String(text) => !is_nfc(text),
        Value::Array(items) => items.iter().any(changes_in_nfc),
        Value::Object(map) => map.iter().any(|(k, v)| !is_nfc(k) || changes_in_nfc(v)),
        _ => false,
    }
}

/// The original as `testo`, or as `testo_base64` when it is not UTF-8 or NFC would change it.
pub(crate) fn put_original(entry: &mut Value, original: Vec<u8>) {
    if let Some(fields) = entry.as_object_mut() {
        fields.remove("testo");
        fields.remove("testo_base64");
    }
    entry["blake3"] = json!(blake3::hash(&original).to_hex().to_string());
    match String::from_utf8(original) {
        Ok(text) if is_nfc(&text) => entry["testo"] = json!(text),
        Ok(text) => entry["testo_base64"] = json!(BASE64.encode(text.as_bytes())),
        Err(error) => entry["testo_base64"] = json!(BASE64.encode(error.as_bytes())),
    }
}

/// Exports the keyed nodes and the documents of the vault's project, as `context` sees the main
/// branch, into `<repo>/conoscenza/arco`; `names` says whether a refusal may name keys
/// (management). The folder is written next to it first and swapped in whole, so a failed export
/// leaves the folder as it was.
pub fn export_knowledge(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    names: bool,
) -> Result<KnowledgeExport> {
    crate::export_knowledge_with_operational(
        vault,
        context,
        repo,
        false,
        None,
        names,
        &[],
        &Default::default(),
        &[],
    )
}

/// The `stato` of a retired node in the shared folder.
pub(crate) const RETIRED: &str = "ritirata";
/// The mark of a node brought back after a retirement.
pub(crate) const RESTORED: &str = "ripristinata";
/// A folder that holds a retirement or a restore declares it in its index, so that a version
/// which cannot read them refuses it whole. Without them the format is the usual one.
pub(crate) const FORMAT_RETIREMENTS: &str = "arco-conoscenza/2";
/// A folder with a layer manifest: a version without layers refuses it instead of importing
/// it past the checks. It holds retirements and restores too.
pub(crate) const FORMAT_LAYER: &str = "arco-conoscenza/3";

pub(crate) fn write_knowledge(mut data: ExportData, repo: &Path) -> Result<KnowledgeExport> {
    add_retired(&mut data)?;
    crate::knowledge_forbidden::guard(&mut data, repo, FOLDER, "json")?;
    let mut files = BTreeMap::new();
    let mut index = Vec::new();
    for (key, (file, entry)) in data.files {
        let text = canonical(&entry);
        index.push(json!({"chiave":key,"file":file,
            "blake3":blake3::hash(text.as_bytes()).to_hex().to_string()}));
        files.insert(file, text.into_bytes());
    }
    let format = if data.retired.is_empty() && data.restored.is_empty() {
        FORMAT
    } else {
        FORMAT_RETIREMENTS
    };
    files.insert(
        "indice.json".into(),
        canonical(&json!({"formato":format,
        "progetto":data.report.progetto,"nodi":index,"sequenze":data.sequences}))
        .into_bytes(),
    );
    publish_folder(repo, "arco", &files)?;
    Ok(data.report)
}

/// K7: retirements are files like the others, so the K6 guard reads them too.
pub(crate) fn add_retired(data: &mut ExportData) -> Result<()> {
    // A retirement travels only when its key can be a file of the folder. A forbidden key
    // never left this vault, and one that differs only by case from a live key would be the
    // same file on Windows.
    let live: BTreeSet<String> = data.files.values().map(|(f, _)| f.to_lowercase()).collect();
    let mut travels = Vec::new();
    for (key, when) in std::mem::take(&mut data.retired) {
        if crate::knowledge_forbidden::forbidden(&key, &data.declared).is_none()
            && !live.contains(&file_of(&key)?.to_lowercase())
        {
            travels.push((key, when));
        }
    }
    data.retired = travels;
    for (key, when) in &data.retired {
        // `quando` tells a new retirement of the same key from the one already answered.
        let entry = json!({"chiave": key, "stato": RETIRED, "quando": when});
        data.files.insert(key.clone(), (file_of(key)?, entry));
    }
    for key in &data.restored {
        if let Some((_, entry)) = data.files.get_mut(key) {
            entry[RESTORED] = Value::Bool(true);
        }
    }
    Ok(())
}

/// A single snapshot, shared by E1 and E2; no export files written while collecting.
pub(crate) struct ExportData {
    pub files: BTreeMap<String, (String, Value)>,
    /// K7: keys retired in the vault, with when; written as files, never compared as nodes.
    pub retired: Vec<(String, i64)>,
    /// Keys retired once and brought back: their file says so, the comparison does not.
    pub restored: Vec<String>,
    pub known_keys: BTreeSet<String>,
    pub sequences: Vec<Value>,
    pub report: KnowledgeExport,
    /// K6: the secrets declared for this vault; an export that holds one is refused.
    pub declared: Vec<crate::DeclaredSecret>,
    /// G8: fields of a layer that hold proper names.
    pub proper: Vec<String>,
}

/// The key of the note of `vault` that `code` names (see `locator`).
pub fn key_of_locator(vault: &Vault, context: &ReadContext, code: &str) -> Result<String> {
    collect_knowledge(vault, context, true)?
        .files
        .into_keys()
        .find(|key| crate::knowledge_forbidden::locator(key) == code)
        .ok_or_else(|| "unknown code: export again to read the current one".into())
}

pub(crate) fn collect_knowledge(
    vault: &Vault,
    context: &ReadContext,
    names: bool,
) -> Result<ExportData> {
    collect_knowledge_on(vault, context, names, 0)
}

pub(crate) fn collect_knowledge_on(
    vault: &Vault,
    context: &ReadContext,
    names: bool,
    branch: arco_proto::BranchId,
) -> Result<ExportData> {
    let project = vault
        .project()?
        .ok_or("the vault has no project: set it with vault_set_project")?;
    // Only Public and Operational travel (micro-plan K3, «per K2»). coord-01 (1672471f): one
    // document, node or edge above Operational anywhere in the vault, in any branch or revision,
    // whatever the session may see, and nothing is written. The names only to management.
    let (above, first) = vault.above_operational()?;
    if above > 0 {
        let mut text = format!(
            "the vault holds {above} documents or nodes above Operational: shared knowledge takes only Public and Operational"
        );
        if names {
            let quoted: Vec<_> = first.iter().map(|name| format!("\"{name}\"")).collect();
            text.push_str("; the first: ");
            text.push_str(&quoted.join(", "));
            for name in &first {
                let file = file_of(&document_key(&project, name))
                    .map(|file| file.trim_end_matches(".json").to_owned())
                    .unwrap_or_else(|_| "indice".to_owned());
                text.push_str(&format!(
                    "; file conoscenza/{{arco,testo}}/{file} node \"{name}\" field anello: ring above Operational"
                ));
            }
        }
        return Err(text.into());
    }
    let prefix = format!("{project}:");
    let view = vault.snapshot_for(branch, None, context)?;
    let native = view.native_snapshot()?;
    let scope = |id| -> Result<String> {
        Ok(vault
            .scope_name(id)?
            .unwrap_or_else(|| format!("scope-{id}")))
    };

    // Every node that has an E1 key: keyed graph nodes, documents, and the entities documents
    // name. `files` holds those of this project, which get a file.
    let mut keys: BTreeMap<Uid, String> = native.keys.clone();
    let mut files: BTreeMap<String, (String, Value)> = BTreeMap::new();
    let mut by_case: BTreeMap<String, String> = BTreeMap::new();
    let mut other_projects = 0;
    let mut normalized_texts = Vec::new();
    let mut add_file = |key: &str, entry: Value| -> Result<bool> {
        if !key.starts_with(&prefix) {
            return Ok(false);
        }
        let file = file_of(key)?;
        if let Some(other) = by_case.insert(file.to_lowercase(), key.to_owned()) {
            return Err(if other == key {
                format!("two nodes of the vault give the key \"{key}\"")
            } else {
                let (other, key) = (
                    crate::knowledge_forbidden::shown(&other),
                    crate::knowledge_forbidden::shown(key),
                );
                format!(
                    "the keys {other} and {key} differ only by case: on Windows they would be one file. Retire one (retire-knowledge VAULT KEY) and write it under another key"
                )
            }
            .into());
        }
        files.insert(key.to_owned(), (file, entry));
        Ok(true)
    };

    for (uid, node) in &native.nodes {
        let Some(key) = native.keys.get(uid) else {
            continue;
        };
        let original = view
            .original(*uid)?
            .ok_or("export needs a session that sees every node of the project")?;
        let mut entry = json!({
            "chiave": key,
            "tipo": node.kind,
            "stato": serde_json::to_value(node.status)?,
            "orizzonte": node.horizon,
            "anello": ring_name(node.access_ring)?,
            "scope": scope(node.scope_id)?,
            "archi": [],
        });
        put_original(&mut entry, original);
        if !add_file(key, entry)? {
            other_projects += 1;
        }
    }

    // Documents (K3b): the active version of each key, with all an import needs to write it again.
    let mut documents = 0;
    let mut entities: BTreeMap<String, Uid> = BTreeMap::new();
    let mut collisions: BTreeSet<String> = BTreeSet::new();
    let mut name_entity = |uid: Uid, named: &Entity, keys: &mut BTreeMap<Uid, String>| {
        let key = entity_key(&project, &named.kind, &named.name);
        match entities.get(&key) {
            Some(&known) if known != uid => {
                collisions.insert(key.clone());
            }
            _ => {
                entities.insert(key.clone(), uid);
            }
        }
        keys.entry(uid).or_insert(key);
    };
    let mut sequence_of: BTreeMap<String, (String, u64)> = BTreeMap::new();
    for name in view.sequence_names()? {
        if name.starts_with(RESERVED) {
            continue;
        }
        for (number, key) in view.sequence_numbers(&name)?.1 {
            sequence_of.insert(key, (name.clone(), number));
        }
    }
    // The vault's own documents (project, register): not knowledge, and not counted.
    let mut own = BTreeSet::new();
    for document in view.corpus_documents()? {
        if document.key.starts_with(RESERVED) {
            own.insert(document.uid);
            continue;
        }
        let key = document_key(&project, &document.key);
        keys.insert(document.uid, key.clone());
        for claim in &document.claims {
            name_entity(claim.subject_uid, &claim.subject, &mut keys);
            name_entity(claim.object_uid, &claim.object, &mut keys);
        }
        let fields = view.document_subject(document.uid)?;
        if let Some((subject, fields)) = &fields {
            name_entity(*subject, &fields.subject, &mut keys);
        }
        let node = native
            .nodes
            .get(&document.uid)
            .ok_or("export needs a session that sees every document of the project")?;
        let original = view
            .original(document.uid)?
            .ok_or("export needs a session that sees every document of the project")?;
        let mut entry = json!({
            "chiave": key,
            "tipo": DOCUMENT,
            "titolo": document.title,
            "stato": serde_json::to_value(node.status)?,
            "orizzonte": node.horizon,
            "anello": ring_name(document.ring)?,
            "scope": scope(document.scope)?,
            "segmenti": document.segments.iter().map(|segment| json!({
                "luogo": location(&segment.location),
                "testo": segment.text,
            })).collect::<Vec<_>>(),
            "affermazioni": document.claims.iter().map(|claim| json!({
                "soggetto": entity(&claim.subject),
                "predicato": claim.predicate,
                "oggetto": entity(&claim.object),
                "segmento": claim.segment,
            })).collect::<Vec<_>>(),
            "archi": [],
        });
        if let Some((_, fields)) = fields {
            entry["campi"] = json!({
                "soggetto": entity(&fields.subject),
                "valori": serde_json::to_value(&fields.fields)?,
            });
        }
        if let Some(links) = view.document_link_input(document.uid)?
            && (!links.aliases.is_empty() || !links.references.is_empty())
        {
            entry["riferimenti"] = json!({
                "alias": links.aliases,
                "a": links.references.iter().map(|reference| match &reference.target {
                    DocumentTarget::Key(target) => json!({"documento": document_key(&project, target), "riga": reference.line}),
                    DocumentTarget::Alias(alias) => json!({"alias": alias, "riga": reference.line}),
                }).collect::<Vec<_>>(),
            });
        }
        if let Some((sequence, number)) = sequence_of.get(&document.key) {
            entry["sequenza"] = json!({"nome": sequence, "numero": number});
        }
        if changes_in_nfc(&entry) {
            normalized_texts.push(key.clone());
        }
        put_original(&mut entry, original);
        if add_file(&key, entry)? {
            documents += 1;
        } else {
            other_projects += 1;
        }
    }
    if !collisions.is_empty() {
        let quoted: Vec<_> = collisions.iter().map(|key| format!("\"{key}\"")).collect();
        return Err(format!(
            "entities of different scopes or rings give the same key: {}",
            quoted.join(", ")
        )
        .into());
    }
    let without_key = native
        .nodes
        .keys()
        .filter(|uid| !keys.contains_key(uid) && !own.contains(*uid))
        .count();

    let mut skipped = Vec::new();
    let mut edges: BTreeMap<String, BTreeSet<(String, String, String)>> = BTreeMap::new();
    let mut count = 0;
    for edge in &native.edges {
        let Some(source) = keys
            .get(&edge.source)
            .filter(|key| files.contains_key(*key))
        else {
            continue;
        };
        let Some(target) = keys.get(&edge.target) else {
            skipped.push(Skipped {
                da: source.clone(),
                predicato: edge.predicate.clone(),
                motivo: "il nodo di arrivo non ha una chiave",
            });
            continue;
        };
        let properties = &edge.properties;
        let mut item = json!({
            "predicato": edge.predicate,
            "a": target,
            "stato": serde_json::to_value(properties.status)?,
            "confidenza": properties.confidence,
            "costo": properties.weight_cost,
            "attributi": attributes(&properties.attrs_json),
        });
        if let Some(citation) = &edge.citation {
            let Some(version) = view.cited_document_version(citation)? else {
                skipped.push(Skipped {
                    da: source.clone(),
                    predicato: edge.predicate.clone(),
                    motivo: "la versione citata non è leggibile nella storia disponibile",
                });
                continue;
            };
            item["citazione"] = json!({
                "documento": document_key(&project,&version.key),
                "righe": [citation.lines.first, citation.lines.last],
                "blake3":blake3::Hash::from_bytes(version.blake3).to_hex().to_string(),
            });
        }
        edges.entry(source.clone()).or_default().insert((
            edge.predicate.clone(),
            target.clone(),
            canonical(&item),
        ));
        count += 1;
    }
    for (source, list) in edges {
        let (_, entry) = files.get_mut(&source).ok_or("edge source without file")?;
        entry["archi"] = Value::Array(
            list.into_iter()
                .map(|(_, _, text)| serde_json::from_str(&text))
                .collect::<std::result::Result<_, _>>()?,
        );
    }
    skipped.sort_by(|a, b| (&a.da, &a.predicato, a.motivo).cmp(&(&b.da, &b.predicato, b.motivo)));

    let mut sequences = Vec::new();
    for name in view.sequence_names()? {
        if !name.starts_with(RESERVED) {
            let (last, _) = view.sequence_numbers(&name)?;
            sequences.push(json!({"nome": name, "ultimo": last}));
        }
    }

    let nodes = files
        .values()
        .filter(|(_, entry)| entry["tipo"] != DOCUMENT)
        .count();
    let report = KnowledgeExport {
        versioni_superate: vec![],
        progetto: project.clone(),
        cartella: FOLDER,
        nodi: nodes,
        documenti: documents,
        archi: count,
        nodi_senza_chiave: without_key,
        nodi_di_altri_progetti: other_projects,
        archi_saltati: skipped,
        testi_normalizzati: normalized_texts,
        percorsi_resi_relativi: vec![],
    };
    let mut retired = Vec::new();
    for (uid, key) in view.retired_node_keys()? {
        if key.starts_with(&prefix)
            && let Some(tombstone) = view.retired_node(uid)?
        {
            retired.push((key, tombstone.updated_at_ms));
        }
    }
    for (uid, name) in view.retired_documents()? {
        let key = document_key(&project, &name);
        if !name.starts_with(RESERVED)
            && key.starts_with(&prefix)
            && let Some(tombstone) = view.retired_node(uid)?
        {
            retired.push((key, tombstone.updated_at_ms));
        }
    }
    // Keys a copy of a layer never held, retired by its publisher.
    let known: BTreeSet<&String> = retired.iter().map(|(key, _)| key).collect();
    let never_held: Vec<_> = vault
        .layer_retired()?
        .into_iter()
        .filter(|(key, _)| {
            key.starts_with(&prefix) && !files.contains_key(key) && !known.contains(key)
        })
        .collect();
    retired.extend(never_held);
    retired.sort();
    let mut restored = Vec::new();
    for (uid, key) in &keys {
        if files.contains_key(key) && native.nodes.contains_key(uid) && view.was_retired(*uid)? {
            restored.push(key.clone());
        }
    }
    Ok(ExportData {
        restored,
        retired,
        files,
        known_keys: keys.into_values().collect(),
        sequences,
        report,
        declared: vec![],
        proper: vec![],
    })
}

/// Publish only after every file is rendered and validated in memory.
pub(crate) fn publish_folder(
    repo: &Path,
    name: &str,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    let root = repo.join("conoscenza");
    let fresh = root.join(format!(".{name}-nuovo"));
    if fresh.exists() {
        std::fs::remove_dir_all(&fresh)?;
    }
    std::fs::create_dir_all(&fresh)?;
    for (file, bytes) in files {
        let path = fresh.join(PathBuf::from_iter(file.split('/')));
        std::fs::create_dir_all(path.parent().ok_or("file without folder")?)?;
        std::fs::write(path, bytes)?;
    }
    let target = root.join(name);
    let old = root.join(format!(".{name}-vecchio"));
    if old.exists() {
        std::fs::remove_dir_all(&old)?;
    }
    if target.exists() {
        std::fs::rename(&target, &old)?;
    }
    if let Err(error) = std::fs::rename(&fresh, &target) {
        if old.exists() {
            std::fs::rename(&old, &target)?;
        }
        return Err(error.into());
    }
    if old.exists() {
        std::fs::remove_dir_all(&old)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_key_goes_to_e1_and_back_one_to_one() {
        let project = "arco-graph";
        for (local, e1) in [
            ("plan/parte/PAR-1", "arco-plan:parte/PAR-1"),
            ("note/esp32.md", "arco-graph:documento/note/esp32.md"),
            ("arco-ken:regola/una", "arco-ken:regola/una"),
            // Keys the way back would read otherwise are wrapped.
            (
                "arco-plan:parte/PAR-1",
                "arco-graph:documento/arco-plan:parte/PAR-1",
            ),
            (
                "arco-graph:documento/x",
                "arco-graph:documento/arco-graph:documento/x",
            ),
            ("Arco:Tipo/x", "arco-graph:documento/Arco:Tipo/x"),
            ("a:b", "arco-graph:documento/a:b"),
        ] {
            assert_eq!(document_key(project, local), e1, "{local}");
            assert_eq!(local_document_key(project, e1), local, "{e1}");
        }
        assert_eq!(
            entity_key(project, "Componente", "Wi  Fi"),
            "arco-graph:componente/wi fi"
        );
    }

    #[test]
    fn file_names_are_the_same_on_windows_and_linux_and_go_back_to_the_key() {
        assert_eq!(
            file_of("arco-graph:decisione/solo-rust").unwrap(),
            "decisione/solo-rust.json"
        );
        assert_eq!(file_of("p:t/a/b:c").unwrap(), "t/a%2Fb%3Ac.json");
        assert_eq!(file_of("p:t/100%?").unwrap(), "t/100%25%3F.json");
        assert_eq!(file_of("p:t/con").unwrap(), "t/%63on.json");
        assert_eq!(file_of("p:t/COM1.txt").unwrap(), "t/%43OM1.txt.json");
        assert_eq!(file_of("p:t/fine.").unwrap(), "t/fine%2E.json");
        assert_eq!(file_of("p:t/città").unwrap(), "t/città.json");
    }

    #[test]
    fn a_refusal_names_keys_only_for_management() {
        use arco_core::{CorpusInput, DocumentWrite, PersistMode, VaultOptions};
        let dir = tempfile::tempdir().unwrap();
        let options = VaultOptions {
            main_branch_ring: Some(AccessRing::Secret),
            ..VaultOptions::default()
        };
        let vault =
            Vault::open_with_options(dir.path().join("v"), PersistMode::Buffer, options).unwrap();
        vault.set_project("arco-graph", false, "prova").unwrap();
        vault
            .transact(
                0,
                vec![DocumentWrite::new(CorpusInput {
                    key: "riservato/doc".into(),
                    title: "doc".into(),
                    original: b"segreto".to_vec(),
                    ring: AccessRing::Secret,
                    scope: 0,
                    segments: vec![],
                    claims: vec![],
                })],
            )
            .unwrap();
        let context = ReadContext {
            max_ring: AccessRing::Secret,
            ..ReadContext::default()
        };
        let repo = dir.path().join("repo");
        let without = export_knowledge(&vault, &context, &repo, false)
            .unwrap_err()
            .to_string();
        assert!(
            without.contains("holds 1 documents or nodes above Operational"),
            "{without}"
        );
        assert!(!without.contains("riservato"), "{without}");
        let with = export_knowledge(&vault, &context, &repo, true)
            .unwrap_err()
            .to_string();
        assert!(with.contains("\"riservato/doc\""), "{with}");
        assert!(!repo.exists(), "nothing written");
    }

    #[test]
    fn canonical_json_sorts_keys_at_every_depth() {
        let value = json!({"b":1,"a":{"d":[{"z":1,"y":2}],"c":"è"}});
        assert_eq!(
            canonical(&value),
            "{\"a\":{\"c\":\"è\",\"d\":[{\"y\":2,\"z\":1}]},\"b\":1}\n"
        ); // Every string goes out in NFC, keys too.
        assert_eq!(
            canonical(&json!({"e\u{301}":"e\u{301}"})),
            "{\"é\":\"é\"}\n"
        );
    }
}
