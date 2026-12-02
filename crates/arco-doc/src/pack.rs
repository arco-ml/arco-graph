use std::collections::{BTreeMap, BTreeSet};

use arco_core::{Claim, CorpusInput, ResolvedClaim, Segment, Vault};
use arco_proto::{
    AccessRing, BranchId, BranchPolicy, Endpoint, EpistemicStatus, GraphBatch, LineRange, NewEdge,
    NewNode, ReadContext, ScopeId, SourcedBatch, SourcedEdge, Uid,
};
use serde::{Deserialize, Serialize};

use crate::Result;

const SCHEMA: &str = "arco.snapshot.v2";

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
}

// Snapshot v2 restores each mention at the document's own classification.
fn check_projection_acl(doc: &Node, endpoint: &Node) -> Result<()> {
    if doc.ring != endpoint.ring || doc.scope != endpoint.scope {
        return Err("snapshot v2 cannot restore cross-ACL corpus entity references".into());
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
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    source: Uid,
    predicate: String,
    target: Uid,
    citation: Option<(Uid, LineRange)>,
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
}

#[derive(Debug, Serialize)]
pub struct PackImport {
    pub branch: BranchId,
    pub documents: usize,
    pub nodes: usize,
    pub edges: usize,
    pub quarantine: Vec<String>,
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
        let original = view.original(uid)?.ok_or("missing native original")?;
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
            },
        );
    }
    let mut edges = Vec::new();
    for edge in native.edges {
        let citation = if let Some(citation) = edge.citation {
            included_policies.insert(citation.branch);
            let original = vault
                .snapshot_for(citation.branch, Some(citation.revision), context)?
                .original(citation.document)?;
            if original.as_ref() != nodes.get(&citation.document).map(|node| &node.original) {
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
        included_policies.insert(doc.branch);
        documents.push(Document {
            uid: doc.uid,
            key: doc.key,
            title: doc.title,
            segments: doc.segments,
            claims: doc.claims,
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
        schema: SCHEMA.into(),
        namespace: namespace.into(),
        ring,
        required_scopes,
        nodes: nodes.into_values().collect(),
        edges,
        documents,
    })?)
}

fn validate(pack: &Pack) -> Result<()> {
    if pack.schema != SCHEMA || pack.namespace.trim().is_empty() || pack.nodes.is_empty() {
        return Err("invalid or unsupported arcopack".into());
    }
    let mut nodes = BTreeMap::new();
    for node in &pack.nodes {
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
    let mut edges = BTreeSet::new();
    for edge in &pack.edges {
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
        let (saved, _) = vault.import_document(
            branch,
            CorpusInput {
                key: format!("{namespace}/{}", doc.key),
                title: doc.title,
                original: row.original.clone(),
                ring: row.ring,
                scope: scope(row),
                segments: doc.segments,
                claims,
            },
        )?;
        remap(&mut remapped, doc.uid, saved.uid)?;
        for (original, restored) in doc.claims.into_iter().zip(saved.claims) {
            remap(&mut remapped, original.subject_uid, restored.subject_uid)?;
            remap(&mut remapped, original.object_uid, restored.object_uid)?;
        }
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
            properties: Default::default(),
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
    let pack: Pack = serde_json::from_slice(bytes)?;
    validate(&pack)?;
    vault.snapshot_for(parent, None, context)?;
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
            "arcopack",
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
    };
    if let Err(error) = stage_graph(vault, branch, namespace, pack, &destinations) {
        vault.discard(branch, "Importazione interrotta")?;
        return Err(error);
    }
    Ok(result)
}
