use std::collections::{BTreeMap, BTreeSet};

use arco_core::{
    Claim, CorpusInput, DocumentFields, DocumentWrite, Entity, FieldValue, ResolvedClaim,
    SEQUENCE_NAME_BYTES, Segment, Vault, canonical_label, validate_edge_properties,
};
use arco_proto::{
    AccessRing, BranchId, BranchPolicy, BranchRecord, BranchState, EdgeProperties, Endpoint,
    EpistemicStatus, GraphBatch, LineRange, NewEdge, NewNode, ReadContext, ScopeId, SourcedBatch,
    SourcedEdge, Uid,
};
use serde::{Deserialize, Serialize};

use crate::Result;

const V2: &str = "arco.snapshot.v2";
const V3: &str = "arco.snapshot.v3";

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeMapping {
    /// Keys are source scope names, values are existing destination scope names.
    pub scopes: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    uid: Uid,
    kind: String,
    original: Vec<u8>,
    hash: String,
    ring: AccessRing,
    scope: String,
    /// Stable key of the node (K1). Absent for nodes without one, so packs without keys keep
    /// their bytes; older programs refuse a pack with keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<String>,
}

// Both snapshot versions restore each mention at the document's own classification.
fn check_projection_acl(doc: &Node, endpoint: &Node) -> Result<()> {
    if doc.ring != endpoint.ring || doc.scope != endpoint.scope {
        return Err("snapshot cannot restore cross-ACL corpus entity references".into());
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    uid: Uid,
    key: String,
    title: String,
    segments: Vec<Segment>,
    claims: Vec<ResolvedClaim>,
    /// Subject and fields of the document (from v0.8.0). Older programs refuse a pack with them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fields: Option<PackFields>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PackFields {
    subject_uid: Uid,
    subject: Entity,
    fields: BTreeMap<String, FieldValue>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    source: Uid,
    predicate: String,
    target: Uid,
    citation: Option<(Uid, LineRange)>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "packed_properties"
    )]
    properties: Option<EdgeProperties>,
}

// API writes have defaults. A v3 snapshot must explicitly describe every edge
// so a missing approval field cannot accidentally turn into Extracted/100.
#[derive(Deserialize)]
#[serde(remote = "EdgeProperties", deny_unknown_fields)]
struct PackedProperties {
    status: EpistemicStatus,
    weight_cost: f32,
    confidence: u8,
    attrs_json: Vec<u8>,
}

fn packed_properties<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<EdgeProperties>, D::Error> {
    PackedProperties::deserialize(deserializer).map(Some)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pack {
    schema: String,
    namespace: String,
    ring: AccessRing,
    required_scopes: BTreeSet<String>,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    documents: Vec<Document>,
    /// Sequences of numbered documents (from v0.7.0). Older programs refuse a pack that has them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sequences: Vec<Sequence>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sequence {
    name: String,
    /// The last number given, also when its document is gone: numbers are never reused.
    last: u64,
    /// Each number still held by an exported document, with that document's key.
    entries: Vec<(u64, String)>,
}

#[derive(Debug, Serialize)]
pub struct PackImport {
    pub branch: BranchId,
    pub documents: usize,
    pub nodes: usize,
    pub edges: usize,
    pub quarantine: Vec<String>,
    /// Restored sequences, under the pack's namespace like the document keys.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sequences: Vec<String>,
    /// Each sequence's name in the pack and the name it was restored under, in the order of
    /// `sequences` (after v0.11.0). A name too long for the namespace is restored as
    /// `<namespace>/h/<blake3 of the name>`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sequence_names: Vec<SequenceName>,
}

/// A restored sequence: the name it had in the pack and the one to continue it with.
#[derive(Debug, Serialize)]
pub struct SequenceName {
    pub origin: String,
    pub restored: String,
}

/// The name a pack's sequence is restored under. It goes under the pack's namespace like the
/// document keys; when that would pass the 256-byte limit, the name is replaced by its blake3,
/// which is deterministic and 131 bytes in all.
fn restored_sequence_name(namespace: &blake3::Hash, name: &str) -> String {
    let full = format!("{namespace}/{name}");
    if full.len() <= SEQUENCE_NAME_BYTES {
        full
    } else {
        format!("{namespace}/h/{}", blake3::hash(name.as_bytes()))
    }
}

/// The name of the branch a restore writes into.
pub const PACK_BRANCH: &str = "arcopack";

/// The start of the note a restore writes on its branch once everything is in it.
const COMPLETE_NOTE: &str = "completo";

/// True for a restore that stopped before the end: an active `arcopack` branch without the note
/// a finished restore writes. It is discarded and the pack restored again.
pub fn incomplete_restore(record: &BranchRecord) -> bool {
    record.name == PACK_BRANCH
        && record.state == BranchState::Active
        && record.outcome_note.is_empty()
}
/// Exports one authorized snapshot, including native edges and document projections.
pub fn export_pack(
    vault: &Vault,
    branch: BranchId,
    revision: Option<u64>,
    context: &ReadContext,
    namespace: &str,
) -> Result<Vec<u8>> {
    if namespace.trim().is_empty() {
        return Err("missing vault namespace".into());
    }
    let view = vault.snapshot_for(branch, revision, context)?;
    view.require_complete_export_view()?;
    let policies = vault
        .branches_for(context)?
        .into_iter()
        .map(|record| (record.branch_id, record))
        .collect::<BTreeMap<_, _>>();
    let selected = policies.get(&branch).ok_or("unknown export branch")?;
    let scope_name = |id| -> Result<String> {
        Ok(vault
            .scope_name(id)?
            .unwrap_or_else(|| format!("scope-{id}")))
    };
    let mut included_policies = BTreeSet::from([branch]);
    let native = view.native_snapshot()?;
    let mut nodes = BTreeMap::new();
    for (uid, node) in native.nodes {
        if node.status != EpistemicStatus::Extracted || node.horizon != 0 {
            return Err("unsupported node metadata for snapshot transfer".into());
        }
        // A node whose original this context cannot read is hidden from it: refuse the whole
        // export rather than write a snapshot with holes.
        let original = view
            .original(uid)?
            .ok_or("export needs a session that sees every document of the branch")?;
        let hash = blake3::hash(&original).to_hex().to_string();
        nodes.insert(
            uid,
            Node {
                uid,
                kind: node.kind,
                original,
                hash,
                ring: node.access_ring,
                scope: scope_name(node.scope_id)?,
                key: native.keys.get(&uid).cloned(),
            },
        );
    }
    let defaults = EdgeProperties::default();
    let extended = native.edges.iter().any(|edge| edge.properties != defaults);
    let mut edges = Vec::with_capacity(native.edges.len());
    for edge in native.edges {
        let citation = if let Some(citation) = edge.citation {
            included_policies.insert(citation.branch);
            let original = vault
                .snapshot_for(citation.branch, Some(citation.revision), context)?
                .original(citation.document)?;
            if !original.as_ref().is_some_and(|bytes| {
                nodes
                    .get(&citation.document)
                    .is_some_and(|node| &node.original == bytes)
            }) {
                return Err("citation refers to a document outside the exported snapshot".into());
            }
            Some((citation.document, citation.lines))
        } else {
            None
        };
        edges.push(Edge {
            source: edge.source,
            predicate: edge.predicate,
            target: edge.target,
            citation,
            properties: extended.then_some(edge.properties),
        });
    }
    let mut documents = Vec::new();
    for doc in view.corpus_documents()? {
        let owner = nodes.get(&doc.uid).ok_or("missing document in snapshot")?;
        for claim in &doc.claims {
            for uid in [claim.subject_uid, claim.object_uid] {
                let entity = nodes.get(&uid).ok_or("missing corpus entity in snapshot")?;
                check_projection_acl(owner, entity)?;
            }
        }
        let fields = match view.document_subject(doc.uid)? {
            Some((subject_uid, fields)) => {
                let entity = nodes
                    .get(&subject_uid)
                    .ok_or("missing document subject in snapshot")?;
                check_projection_acl(owner, entity)?;
                Some(PackFields {
                    subject_uid,
                    subject: fields.subject,
                    fields: fields.fields,
                })
            }
            None => None,
        };
        included_policies.insert(doc.branch);
        documents.push(Document {
            uid: doc.uid,
            key: doc.key,
            title: doc.title,
            segments: doc.segments,
            claims: doc.claims,
            fields,
        });
    }
    let exported: BTreeSet<&str> = documents.iter().map(|doc| doc.key.as_str()).collect();
    let mut sequences = Vec::new();
    for name in view.sequence_names()? {
        let (last, entries) = view.sequence_numbers(&name)?;
        let entries = entries
            .into_iter()
            .filter(|(_, key)| exported.contains(key.as_str()))
            .collect();
        sequences.push(Sequence {
            name,
            last,
            entries,
        });
    }
    let mut ring = selected.branch_ring;
    let mut required_scopes = BTreeSet::new();
    for branch in included_policies {
        let policy = policies
            .get(&branch)
            .ok_or("source provenance unavailable")?;
        ring = ring.max(policy.branch_ring);
        for &scope in &policy.required_scopes {
            if scope != 0 {
                required_scopes.insert(scope_name(scope)?);
            }
        }
    }

    Ok(serde_json::to_vec(&Pack {
        schema: if extended { V3 } else { V2 }.into(),
        namespace: namespace.into(),
        ring,
        required_scopes,
        nodes: nodes.into_values().collect(),
        edges,
        documents,
        sequences,
    })?)
}

fn validate(pack: &mut Pack) -> Result<()> {
    if !matches!(pack.schema.as_str(), V2 | V3)
        || pack.namespace.trim().is_empty()
        || pack.nodes.is_empty()
    {
        return Err("invalid or unsupported arcopack".into());
    }
    let mut nodes = BTreeMap::new();
    let mut keys = BTreeSet::new();
    for node in &pack.nodes {
        if let Some(key) = &node.key {
            arco_core::check_node_key(key)?;
            if !keys.insert(key.as_str()) {
                return Err("a node key appears twice in the arcopack".into());
            }
        }
        if node.uid == 0
            || nodes.insert(node.uid, node).is_some()
            || node.kind.trim().is_empty()
            || node.scope.trim().is_empty()
            || blake3::hash(&node.original).to_hex().as_str() != node.hash
        {
            return Err("duplicate node or invalid arcopack bytes".into());
        }
    }
    let mut doc_keys = BTreeSet::new();
    let mut doc_uids = BTreeSet::new();
    for doc in &pack.documents {
        if !nodes.contains_key(&doc.uid)
            || !doc_uids.insert(doc.uid)
            || !doc_keys.insert(&doc.key)
            || doc.key.trim().is_empty()
            || doc.title.trim().is_empty()
            || doc.claims.iter().any(|claim| {
                !nodes.contains_key(&claim.subject_uid)
                    || !nodes.contains_key(&claim.object_uid)
                    || claim.segment as usize >= doc.segments.len()
            })
        {
            return Err("invalid document projection in arcopack".into());
        }
        for claim in &doc.claims {
            check_projection_acl(nodes[&doc.uid], nodes[&claim.subject_uid])?;
            check_projection_acl(nodes[&doc.uid], nodes[&claim.object_uid])?;
        }
    }
    let mut names = BTreeSet::new();
    for sequence in &pack.sequences {
        let mut numbers = BTreeSet::new();
        if sequence.name.trim().is_empty()
            || sequence.name.len() > SEQUENCE_NAME_BYTES
            || !names.insert(&sequence.name)
            || sequence.entries.iter().any(|(number, key)| {
                *number == 0
                    || *number > sequence.last
                    || !numbers.insert(*number)
                    || !doc_keys.contains(key)
            })
        {
            return Err("invalid sequence in arcopack".into());
        }
    }
    // E70: a long name is restored under its hash, and a short name can be that very
    // `h/<hash>`. Refuse here, before any branch, instead of halfway through the restore.
    let namespace = blake3::hash(pack.namespace.as_bytes());
    let mut restored = BTreeMap::new();
    for sequence in &pack.sequences {
        let name = restored_sequence_name(&namespace, &sequence.name);
        if let Some(other) = restored.insert(name.clone(), &sequence.name) {
            return Err(format!(
                "two sequences of the arcopack would be restored under the same name {name}: \
                 \"{other}\" and \"{}\"",
                sequence.name
            )
            .into());
        }
    }
    let mut edges = BTreeSet::new();
    let mut last_cited_lines: BTreeMap<Uid, u32> = BTreeMap::new();
    for edge in &mut pack.edges {
        // Validate the same triple the vault will write. ASCII is already NFC.
        if !edge.predicate.is_ascii() {
            edge.predicate = canonical_label(&edge.predicate);
        }
        if edge.properties.is_some() != (pack.schema == V3) {
            return Err("edge properties do not match the arcopack schema".into());
        }
        if let Some(properties) = &edge.properties {
            validate_edge_properties(properties, edge.citation.is_some())?;
        }
        if !nodes.contains_key(&edge.source)
            || !nodes.contains_key(&edge.target)
            || edge.predicate.trim().is_empty()
            || !edges.insert((edge.source, &edge.predicate, edge.target))
            || edge.citation.is_some_and(|(doc, lines)| {
                !nodes.contains_key(&doc) || lines.first == 0 || lines.last < lines.first
            })
        {
            return Err("invalid graph relationship in arcopack".into());
        }
        if let Some((document, lines)) = edge.citation {
            let last = last_cited_lines.entry(document).or_default();
            *last = (*last).max(lines.last);
        }
    }
    for (document, last) in last_cited_lines {
        let text = std::str::from_utf8(&nodes[&document].original)?;
        if last as usize > text.lines().count() {
            return Err("citation line range is outside the packed document".into());
        }
    }
    Ok(())
}

fn remap(map: &mut BTreeMap<Uid, Uid>, source: Uid, destination: Uid) -> Result<()> {
    if let Some(existing) = map.insert(source, destination)
        && existing != destination
    {
        return Err("ambiguous identity in arcopack".into());
    }
    Ok(())
}

fn stage_graph(
    vault: &Vault,
    branch: BranchId,
    namespace: blake3::Hash,
    mut pack: Pack,
    scopes: &BTreeMap<String, ScopeId>,
) -> Result<()> {
    let mut nodes = pack
        .nodes
        .into_iter()
        .map(|node| (node.uid, node))
        .collect::<BTreeMap<_, _>>();
    let scope = |node: &Node| scopes.get(&node.scope).copied().unwrap_or(0);
    let sequences = std::mem::take(&mut pack.sequences);
    let mut remapped = BTreeMap::new();
    pack.documents.sort_by_key(|doc| doc.uid);
    for doc in pack.documents {
        let row = nodes.get(&doc.uid).ok_or("missing document original")?;
        let mut claims = Vec::new();
        for source in &doc.claims {
            let original_name = |uid| -> Result<String> {
                Ok(String::from_utf8(
                    nodes.get(&uid).ok_or("missing entity")?.original.clone(),
                )?)
            };
            let mut subject = source.subject.clone();
            subject.name = original_name(source.subject_uid)?;
            let mut object = source.object.clone();
            object.name = original_name(source.object_uid)?;
            claims.push(Claim {
                subject,
                predicate: source.predicate.clone(),
                object,
                segment: source.segment,
            });
        }
        let fields = match &doc.fields {
            Some(packed) => {
                let mut subject = packed.subject.clone();
                subject.name = String::from_utf8(
                    nodes
                        .get(&packed.subject_uid)
                        .ok_or("missing document subject")?
                        .original
                        .clone(),
                )?;
                Some(DocumentFields {
                    subject,
                    fields: packed.fields.clone(),
                })
            }
            None => None,
        };
        let written = vault
            .transact(
                branch,
                vec![DocumentWrite {
                    fields,
                    ..DocumentWrite::new(CorpusInput {
                        key: format!("{namespace}/{}", doc.key),
                        title: doc.title,
                        original: row.original.clone(),
                        ring: row.ring,
                        scope: scope(row),
                        segments: doc.segments,
                        claims,
                    })
                }],
            )?
            .pop()
            .ok_or("missing restored document")?;
        let saved = written.document;
        remap(&mut remapped, doc.uid, saved.uid)?;
        if let Some(packed) = &doc.fields {
            let subject = written.subject_uid.ok_or("missing restored subject")?;
            remap(&mut remapped, packed.subject_uid, subject)?;
        }
        for (original, restored) in doc.claims.into_iter().zip(saved.claims) {
            remap(&mut remapped, original.subject_uid, restored.subject_uid)?;
            remap(&mut remapped, original.object_uid, restored.object_uid)?;
        }
    }

    // Sequences follow the documents into the namespace, so their numbers continue after a merge.
    for sequence in sequences {
        let entries: Vec<(u64, String)> = sequence
            .entries
            .into_iter()
            .map(|(number, key)| (number, format!("{namespace}/{key}")))
            .collect();
        vault.restore_sequence(
            branch,
            &restored_sequence_name(&namespace, &sequence.name),
            sequence.last,
            &entries,
        )?;
    }

    nodes.retain(|uid, _| !remapped.contains_key(uid));
    let mut order = Vec::new();
    let mut pending = Vec::new();
    for (uid, node) in nodes {
        let id = scope(&node);
        order.push(uid);
        pending.push(NewNode {
            status: Default::default(),
            horizon: 0,
            kind: node.kind,
            original: node.original,
            access_ring: node.ring,
            scope_id: id,
            key: node.key,
        });
    }
    for (ids, batch) in order.chunks(1024).zip(pending.chunks(1024)) {
        let nodes = batch
            .iter()
            .map(|node| NewNode {
                status: Default::default(),
                horizon: 0,
                kind: node.kind.clone(),
                original: node.original.clone(),
                access_ring: node.access_ring,
                scope_id: node.scope_id,
                key: node.key.clone(),
            })
            .collect();
        let commit = vault.graph_put_batch_on(
            branch,
            GraphBatch {
                nodes,
                edges: vec![],
            },
        )?;
        remapped.extend(ids.iter().copied().zip(commit.nodes));
    }
    let mut edges = Vec::new();
    let mut sourced: BTreeMap<Uid, Vec<SourcedEdge>> = BTreeMap::new();
    for edge in pack.edges {
        let lookup = |source| remapped.get(&source).copied().ok_or("missing remapped UID");
        let relation = NewEdge {
            properties: edge.properties.unwrap_or_default(),
            source: Endpoint::Existing(lookup(edge.source)?),
            predicate: edge.predicate,
            target: Endpoint::Existing(lookup(edge.target)?),
        };
        if let Some((document, lines)) = edge.citation {
            sourced
                .entry(lookup(document)?)
                .or_default()
                .push(SourcedEdge {
                    edge: relation,
                    lines,
                });
        } else {
            edges.push(relation);
        }
    }
    if !edges.is_empty() {
        vault.graph_put_batch_on(
            branch,
            GraphBatch {
                nodes: vec![],
                edges,
            },
        )?;
    }
    for (document, edges) in sourced {
        vault.graph_put_sourced_batch_on(
            branch,
            SourcedBatch {
                document,
                nodes: vec![],
                edges,
            },
        )?;
    }
    Ok(())
}

/// Restores a snapshot in a staging branch. Unknown scopes receive isolated identities.
pub fn import_pack(
    vault: &Vault,
    parent: BranchId,
    context: &ReadContext,
    bytes: &[u8],
    mapping: &ScopeMapping,
) -> Result<PackImport> {
    let mut pack: Pack = serde_json::from_slice(bytes)?;
    validate(&mut pack)?;
    let view = vault.snapshot_for(parent, None, context)?;
    // A key already taken where the pack lands is refused before a staging branch exists, also
    // when the node that holds it is outside the caller's rings and scopes (as graph_put_batch).
    for key in pack.nodes.iter().filter_map(|node| node.key.as_deref()) {
        if view.node_key_taken(key)? {
            return Err(format!("node key {key} is already used in the destination").into());
        }
    }
    drop(view);
    let parent = vault
        .branches_for(context)?
        .into_iter()
        .find(|branch| branch.branch_id == parent)
        .ok_or("unknown parent")?;
    let ring = parent.branch_ring.max(pack.ring).max(
        pack.nodes
            .iter()
            .map(|node| node.ring)
            .max()
            .unwrap_or(AccessRing::Public),
    );
    if ring > context.max_ring {
        return Err("classification exceeds the operator context".into());
    }
    let mut scopes = BTreeSet::from_iter(parent.required_scopes);
    let mut destinations = BTreeMap::new();
    let mut quarantine = BTreeSet::new();
    let namespace = blake3::hash(pack.namespace.as_bytes());
    for source in pack
        .required_scopes
        .iter()
        .chain(pack.nodes.iter().map(|node| &node.scope))
    {
        if source == "global" || destinations.contains_key(source) {
            continue;
        }
        let id = if let Some(name) = mapping.scopes.get(source) {
            let id = vault
                .find_scope(name)?
                .ok_or("mapped destination scope is not registered")?;
            if id == 0 || !context.allowed_scopes.contains(&id) {
                return Err("scope mapping exceeds operator context".into());
            }
            id
        } else {
            let name = format!("quarantine:{namespace}:{source}");
            let id = vault.register_scope(&name)?;
            quarantine.insert(name);
            id
        };
        if destinations.values().any(|other| *other == id) {
            return Err("distinct source scopes cannot share a destination scope".into());
        }
        scopes.insert(id);
        destinations.insert(source.clone(), id);
    }
    let branch = vault
        .fork_with_policy(
            parent.branch_id,
            PACK_BRANCH,
            "Importazione isolata del grafo",
            Some(BranchPolicy {
                ring,
                scopes: scopes.into_iter().collect(),
            }),
        )?
        .branch_id;
    let result = PackImport {
        branch,
        documents: pack.documents.len(),
        nodes: pack.nodes.len(),
        edges: pack.edges.len(),
        quarantine: quarantine.into_iter().collect(),
        sequences: pack
            .sequences
            .iter()
            .map(|sequence| restored_sequence_name(&namespace, &sequence.name))
            .collect(),
        sequence_names: pack
            .sequences
            .iter()
            .map(|sequence| SequenceName {
                origin: sequence.name.clone(),
                restored: restored_sequence_name(&namespace, &sequence.name),
            })
            .collect(),
    };
    // The note goes on the branch only when everything is written: a restore stopped halfway
    // (shutdown, kill, power) leaves an active branch without it, which is how it is recognized.
    let staged = stage_graph(vault, branch, namespace, pack, &destinations).and_then(|()| {
        let note = format!(
            "{COMPLETE_NOTE}: {} documenti, {} nodi, {} archi, {} sequenze",
            result.documents,
            result.nodes,
            result.edges,
            result.sequences.len()
        );
        Ok(vault.note_branch(branch, &note)?)
    });
    if let Err(error) = staged {
        vault.discard(branch, "Importazione interrotta")?;
        return Err(error);
    }
    Ok(result)
}
