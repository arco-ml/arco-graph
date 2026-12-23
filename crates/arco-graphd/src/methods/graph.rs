//! Calls on the native graph: batches of nodes and edges, node and edge reads, traversal,
//! patterns, motifs and original bytes.
use arco_proto::{Direction, GraphBatch, Pattern, Uid};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Access, Method, Run, VIEW, View, ViewCall};
use crate::Result;
use crate::limits::Limits;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchParams {
    #[serde(flatten)]
    view: View,
    batch: GraphBatch,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    #[serde(flatten)]
    view: View,
    uid: Uid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GetNode {
    #[serde(flatten)]
    view: View,
    uid: Option<Uid>,
    /// K1c: the stable key `<progetto>:<tipo>/<nome>` instead of the UID.
    key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateNode {
    #[serde(flatten)]
    view: View,
    uid: Uid,
    status: Option<arco_proto::EpistemicStatus>,
    horizon: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    #[serde(flatten)]
    view: View,
    source: Uid,
    predicate: String,
    target: Uid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MotifPath {
    #[serde(flatten)]
    view: View,
    vertices: Vec<Uid>,
    predicates: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Traverse {
    #[serde(flatten)]
    view: View,
    uid: Uid,
    predicate: String,
    hops: usize,
    direction: Direction,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Intersect {
    #[serde(flatten)]
    view: View,
    pattern: Pattern,
}

pub(super) const PUT_BATCH: Method = Method {
    name: "graph_put_batch",
    description: "Commit a graph batch with cognitive node and edge metadata",
    access: Access::Write,
    required: &["batch"],
    optional: &["branch"],
    schema: None,
    federation: false,
    run: Run::View(put_batch),
};

fn put_batch(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: BatchParams = serde_json::from_value(parameters)?;
    let vault = call.vault();
    vault.snapshot_for(p.view.branch, p.view.revision, call.context())?;
    p.view.current()?;
    for key in p.batch.nodes.iter().filter_map(|node| node.key.as_deref()) {
        super::corpus_write::shared_zone_key(call.call.service, call.call.vault, key)?;
    }
    Ok(serde_json::to_value(
        vault.graph_put_batch_on(p.view.branch, p.batch)?,
    )?)
}

pub(super) const UPDATE_NODE: Method = Method {
    name: "graph_update_node",
    description: "Update the epistemic status or horizon of a visible node",
    access: Access::Write,
    required: &["uid"],
    optional: &["branch", "status", "horizon"],
    schema: Some(status_or_horizon),
    federation: false,
    run: Run::View(update_node),
};

fn status_or_horizon(schema: &mut Value, _: &Limits) {
    schema["anyOf"] = json!([{"required":["status"]},{"required":["horizon"]}]);
}

fn update_node(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: UpdateNode = serde_json::from_value(parameters)?;
    p.view.current()?;
    let revision = call.vault().update_node_cognition(
        p.view.branch,
        p.uid,
        p.status,
        p.horizon,
        call.context(),
    )?;
    Ok(json!({"revision":revision}))
}

pub(super) const GET_NODE: Method = Method {
    name: "graph_get_node",
    description: "Read a visible node and its cognitive metadata",
    access: Access::Read,
    required: &[],
    optional: &["branch", "revision", "uid", "key"],
    schema: Some(uid_or_key),
    federation: false,
    run: Run::View(get_node),
};

fn uid_or_key(schema: &mut Value, _: &Limits) {
    schema["anyOf"] = json!([{"required":["uid"]},{"required":["key"]}]);
}

/// A node read by UID answers as before v0.9.3, with `key` added only when the node has one.
/// Read by key, the answer also names the UID; a key nobody visible holds answers null.
fn get_node(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: GetNode = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    let (uid, by_key) = match (p.uid, p.key) {
        (Some(uid), None) => (Some(uid), false),
        (None, Some(key)) => (view.node_by_key(&key)?, true),
        _ => return Err("graph_get_node takes exactly one of uid and key".into()),
    };
    let mut node = Value::Null;
    if let Some(uid) = uid
        && let Some(n) = view.node(uid)?
    {
        node = json!({"kind":n.kind,"status":n.status,"horizon":n.horizon,"access_ring":n.access_ring,"scope_id":n.scope_id});
        if let Some(key) = view.node_key(uid)? {
            node["key"] = json!(key);
        }
    }
    let uid = if node.is_null() { None } else { uid };
    if by_key {
        return Ok(json!({"node":node,"uid":uid}));
    }
    Ok(json!({"node":node}))
}

pub(super) const GET_EDGE: Method = Method {
    name: "graph_get_edge",
    description: "Read visible edge properties",
    access: Access::Read,
    required: &["source", "predicate", "target"],
    optional: VIEW,
    schema: None,
    federation: false,
    run: Run::View(get_edge),
};

fn get_edge(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: Edge = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    let mut result = json!({"edge":view.edge_properties(p.source,&p.predicate,p.target)?});
    let sources = view.corpus_edge_sources(p.source, &p.predicate, p.target)?;
    if !sources.is_empty() {
        result["sources"] = serde_json::to_value(sources)?;
    }
    Ok(result)
}

pub(super) const INDEX_MOTIF: Method = Method {
    name: "graph_index_motif",
    description: "Index a visible witness path",
    access: Access::Write,
    required: &["vertices", "predicates"],
    optional: &["branch"],
    schema: None,
    federation: false,
    run: Run::View(index_motif),
};

fn index_motif(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: MotifPath = serde_json::from_value(parameters)?;
    p.view.current()?;
    let names = p.predicates.iter().map(String::as_str).collect::<Vec<_>>();
    let hash = call
        .vault()
        .index_motif_for(p.view.branch, &p.vertices, &names, call.context())?;
    Ok(json!({"hash":hash}))
}

pub(super) const TRAVERSE: Method = Method {
    name: "graph_traverse",
    description: "Traverse by predicate",
    access: Access::Read,
    required: &["uid", "predicate", "hops", "direction"],
    optional: VIEW,
    schema: Some(hops_schema),
    federation: false,
    run: Run::View(traverse),
};

/// `hops` up to the configured maximum (also for `corpus_traverse`).
pub(super) fn hops_schema(schema: &mut Value, limits: &Limits) {
    schema["properties"]["hops"] =
        json!({"type":"integer","minimum":0,"maximum":limits.traverse_hops});
}

fn traverse(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: Traverse = serde_json::from_value(parameters)?;
    if p.hops > call.limits().traverse_hops {
        return Err("hop limit exceeded".into());
    }
    let view = p.view.open(call.vault(), call.context())?;
    let uids: Vec<_> = view
        .traverse(p.uid, &p.predicate, p.hops, p.direction)?
        .into_iter()
        .collect();
    Ok(json!({"revision":view.revision(),"uids":uids}))
}

pub(super) const PATTERN_INTERSECT: Method = Method {
    name: "graph_pattern_intersect",
    description: "Evaluate a boolean graph pattern",
    access: Access::Read,
    required: &["pattern"],
    optional: VIEW,
    schema: None,
    federation: false,
    run: Run::View(pattern_intersect),
};

fn pattern_intersect(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: Intersect = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    let uids: Vec<_> = view.pattern_intersect(&p.pattern)?.into_iter().collect();
    Ok(json!({"revision":view.revision(),"uids":uids}))
}

pub(super) const ORTHOGONAL_GUARD: Method = Method {
    name: "graph_orthogonal_guard",
    description: "Find visible trials for an anchor node",
    access: Access::Read,
    required: &["uid"],
    optional: VIEW,
    schema: None,
    federation: false,
    run: Run::View(orthogonal_guard),
};

fn orthogonal_guard(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: Node = serde_json::from_value(parameters)?;
    Ok(serde_json::to_value(call.vault().orthogonal_guard_for(
        p.view.branch,
        p.view.revision,
        p.uid,
        call.context(),
    )?)?)
}

pub(super) const GET_RAW_BLOB: Method = Method {
    name: "get_raw_blob",
    description: "Return authorized original bytes",
    access: Access::Read,
    required: &["uid"],
    optional: VIEW,
    schema: None,
    federation: false,
    run: Run::View(get_raw_blob),
};

fn get_raw_blob(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: Node = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    Ok(json!({"revision":view.revision(),"bytes":view.original(p.uid)?}))
}
