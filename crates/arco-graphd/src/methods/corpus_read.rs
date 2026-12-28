//! Reading documents and what they say: a document by key, numbered sequences, entities by
//! fields and relations, document links, claims, typed paths and traversal with citations.
use arco_core::{Condition, Entity, GraphSnapshot, SourceLocation};
use arco_proto::{Direction, Uid};
use base64::Engine;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    Access, Method, Run, View, ViewCall, default_entity_limit, default_limit, fetch, limit_schema,
    next_offset,
};
use crate::Result;
use crate::limits::{Limits, page};

#[derive(Deserialize)]
struct SequenceQuery {
    #[serde(flatten)]
    view: View,
    sequence: String,
    #[serde(default)]
    after: u64,
    #[serde(default = "default_entity_limit")]
    limit: usize,
}

#[derive(Deserialize)]
struct DocumentByKey {
    #[serde(flatten)]
    view: View,
    key: String,
}

#[derive(Deserialize)]
struct SelectQuery {
    #[serde(flatten)]
    view: View,
    kind: String,
    #[serde(rename = "where")]
    condition: Option<Condition>,
    fields: Option<Vec<String>>,
    after: Option<Uid>,
    #[serde(default = "default_entity_limit")]
    limit: usize,
}

#[derive(Deserialize)]
struct FieldValuesQuery {
    #[serde(flatten)]
    view: View,
    field: String,
    kind: Option<String>,
    #[serde(default = "default_entity_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DocumentLinks {
    #[serde(flatten)]
    view: View,
    source_key: Option<String>,
    target_key: Option<String>,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Relations {
    #[serde(flatten)]
    view: View,
    subject: Option<Uid>,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
}

fn forward() -> Direction {
    Direction::Forward
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntityRelationsQuery {
    #[serde(flatten)]
    view: View,
    entity: Entity,
    predicate: Option<String>,
    #[serde(default = "forward")]
    direction: Direction,
    #[serde(default = "default_entity_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Paths {
    #[serde(flatten)]
    view: View,
    topic: Entity,
    steps: Vec<String>,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TopicContext {
    #[serde(flatten)]
    view: View,
    topic: String,
    #[serde(default = "default_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CorpusTraverse {
    #[serde(flatten)]
    view: View,
    uid: Uid,
    predicate: Option<String>,
    hops: usize,
    direction: Direction,
    /// G5: at most this many rows, in the declared order; `truncated` tells the rest.
    limit: Option<usize>,
}

/// `limit` up to `limits.relations`, default 100.
fn relations_limit(schema: &mut Value, limits: &Limits) {
    schema["properties"]["limit"] = limit_schema(limits.relations, 100);
}

/// `limit` up to `limits.paths`, default 50.
fn paths_limit(schema: &mut Value, limits: &Limits) {
    schema["properties"]["limit"] = limit_schema(limits.paths, 50);
}

fn check_limit(limit: usize, max: usize, what: &str) -> Result<()> {
    if limit == 0 || limit > max {
        return Err(format!("{what} limit must be between 1 and {max}").into());
    }
    Ok(())
}

pub(super) const TRAVERSE: Method = Method {
    name: "corpus_traverse",
    description: "Traverse the extracted graph with source citations",
    access: Access::Read,
    required: &["uid", "hops", "direction"],
    optional: &["branch", "revision", "predicate", "limit"],
    schema: Some(traverse_schema),
    federation: false,
    run: Run::View(traverse),
};

fn traverse(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: CorpusTraverse = serde_json::from_value(parameters)?;
    if p.hops > call.limits().traverse_hops {
        return Err("hop limit exceeded".into());
    }
    let max = call.limits().relations;
    let limit = p.limit.unwrap_or(max);
    check_limit(limit, max, "traverse")?;
    let view = p.view.open(call.vault(), call.context())?;
    let mut rows =
        view.corpus_traverse_by_distance(p.uid, p.predicate.as_deref(), p.hops, p.direction)?;
    let truncated = rows.len() > limit;
    rows.truncate(limit);
    let relations: Vec<Value> = rows
        .into_iter()
        .map(|(distance, row)| {
            let mut row = serde_json::to_value(row)?;
            row["distance"] = json!(distance);
            Ok(row)
        })
        .collect::<Result<_>>()?;
    Ok(json!({"revision": view.revision(), "relations": relations, "truncated": truncated}))
}

/// `hops` as for `graph_traverse`; `limit` up to `limits.relations`, by default all of them.
fn traverse_schema(schema: &mut Value, limits: &Limits) {
    super::graph::hops_schema(schema, limits);
    schema["properties"]["limit"] = json!({"type":"integer","minimum":1,"maximum":limits.relations,
        "description":"At most this many relations, ordered by distance, subject (kind, name), predicate and object (kind, name); truncated says whether more were reached. Without it, up to limits.relations."});
}

pub(super) const RELATIONS: Method = Method {
    name: "corpus_relations",
    description: "Query claims with source citations",
    access: Access::Read,
    required: &[],
    optional: &["branch", "revision", "subject", "limit", "offset"],
    schema: None,
    federation: false,
    run: Run::View(relations),
};

fn relations(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: Relations = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    // One row more than requested tells whether the answer was cut.
    let limit = p.limit.min(call.limits().relations);
    let fetched = view.corpus_relations(p.subject, fetch(p.offset, limit)?)?;
    let (rows, next) = page(fetched, p.offset, limit);
    let mut result =
        json!({"revision":view.revision(),"relations":rows,"truncated":next.is_some()});
    next_offset(&mut result, "next_offset", next);
    Ok(result)
}

pub(super) const DOCUMENT_LINKS: Method = Method {
    name: "corpus_document_links",
    description: "Read visible document references with their original line, optionally filtered by source or target key",
    access: Access::Read,
    required: &[],
    optional: &[
        "branch",
        "revision",
        "source_key",
        "target_key",
        "limit",
        "offset",
    ],
    schema: None,
    federation: false,
    run: Run::View(document_links),
};

fn document_links(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: DocumentLinks = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    let limit = p.limit.min(call.limits().relations);
    let fetched = view.document_links(
        p.source_key.as_deref(),
        p.target_key.as_deref(),
        fetch(p.offset, limit)?,
    )?;
    let (relations, next) = page(fetched, p.offset, limit);
    let mut links = Vec::new();
    for relation in relations {
        for citation in &relation.sources {
            let SourceLocation::Lines { first, .. } = citation.location else {
                return Err("document reference has no physical line".into());
            };
            links.push(
                json!({"source_key":relation.subject.name,"target_key":relation.object.name,
                "line":first,"source_branch":citation.branch,"source_revision":citation.revision,
                "source_uid":citation.document,"target_uid":relation.object_uid}),
            );
        }
    }
    let mut result = json!({"revision":view.revision(),"links":links});
    next_offset(&mut result, "next_offset", next);
    Ok(result)
}

pub(super) const ENTITY_RELATIONS: Method = Method {
    name: "corpus_entity_relations",
    description: "Find an entity by kind and name and return its visible documentary relations with sources; truncated says whether more exist",
    access: Access::Read,
    required: &["entity"],
    optional: &[
        "branch",
        "revision",
        "predicate",
        "direction",
        "limit",
        "offset",
    ],
    schema: Some(relations_limit),
    federation: false,
    run: Run::View(entity_relations),
};

fn entity_relations(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: EntityRelationsQuery = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    check_limit(p.limit, call.limits().relations, "relation")?;
    let found = view.corpus_entity_relations_page(
        &p.entity,
        p.predicate.as_deref(),
        p.direction,
        p.offset,
        p.limit,
    )?;
    let mut result = json!({
        "revision": view.revision(), "entities": found.entities,
        "relations": found.relations, "truncated": found.truncated
    });
    let next = found.truncated.then(|| p.offset + p.limit);
    next_offset(&mut result, "next_offset", next);
    Ok(result)
}

pub(super) const PATHS: Method = Method {
    name: "corpus_paths",
    description: "Follow an ordered sequence of outgoing predicates from a named entity; return complete paths with visible sources for each edge",
    access: Access::Read,
    required: &["topic", "steps"],
    optional: &["branch", "revision", "limit", "offset"],
    schema: Some(paths_limit),
    federation: false,
    run: Run::View(paths),
};

fn paths(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: Paths = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    let limits = call.limits();
    check_limit(p.limit, limits.paths, "path")?;
    let found = view.corpus_paths_page(
        &p.topic,
        &p.steps,
        p.offset,
        p.limit,
        limits.path_edge_budget,
    )?;
    let mut result =
        json!({"revision":view.revision(),"paths":found.paths,"truncated":found.truncated});
    if found.budget_exhausted {
        result["budget_exhausted"] = json!(true);
    }
    let next = (found.truncated && !found.budget_exhausted).then(|| p.offset + p.limit);
    next_offset(&mut result, "next_offset", next);
    Ok(result)
}

pub(super) const TOPIC_CONTEXT: Method = Method {
    name: "corpus_topic_context",
    description: "From an argomento, follow motiva then produce to documents; return their cited propone and verifica paths. The latter predicate denotes a documented positive outcome.",
    access: Access::Read,
    required: &["topic"],
    optional: &["branch", "revision", "limit"],
    schema: Some(topic_context_schema),
    federation: false,
    run: Run::View(topic_context),
};

fn topic_context_schema(schema: &mut Value, limits: &Limits) {
    paths_limit(schema, limits);
    schema["properties"]["topic"] = json!({"type":"string","minLength":1});
}

fn topic_context(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: TopicContext = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    let topic = Entity {
        kind: "argomento".into(),
        name: p.topic,
    };
    let limits = call.limits();
    check_limit(p.limit, limits.paths, "path")?;
    let paths = |outcome: Option<&str>| {
        let mut steps = vec![("motiva", "attivita"), ("produce", "documento")];
        if let Some(predicate) = outcome {
            steps.push((predicate, "soluzione"));
        }
        view.corpus_typed_paths_page(&topic, &steps, p.limit, limits.path_edge_budget)
    };
    Ok(json!({
        "revision":view.revision(), "documents":paths(None)?,
        "proposed":paths(Some("propone"))?, "verified":paths(Some("verifica"))?
    }))
}

pub(super) const SEQUENCE: Method = Method {
    name: "corpus_sequence",
    description: "Read the visible documents of a sequence with a number above after, in number order",
    access: Access::Read,
    required: &["sequence"],
    optional: &["branch", "revision", "after", "limit"],
    schema: Some(relations_limit),
    federation: false,
    run: Run::View(sequence),
};

fn sequence(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: SequenceQuery = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    check_limit(p.limit, call.limits().relations, "sequence")?;
    let page = view.corpus_sequence(&p.sequence, p.after, p.limit)?;
    let documents: Vec<_> = page
        .documents
        .into_iter()
        .map(|(number, doc)| {
            json!({"number":number,"key":doc.key,"document":doc.uid,"title":doc.title,
                   "version_revision":doc.revision})
        })
        .collect();
    let mut reply = json!({"sequence":p.sequence,"revision":view.revision(),"documents":documents});
    if let Some(next) = page.next_after {
        reply["next_after"] = json!(next);
    }
    Ok(reply)
}

pub(super) const DOCUMENT: Method = Method {
    name: "corpus_document",
    description: "Read the visible active version of a document key, with its UID, subject and fields",
    access: Access::Read,
    required: &["key"],
    optional: &["branch", "revision"],
    schema: None,
    federation: false,
    run: Run::View(document),
};

fn document(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: DocumentByKey = serde_json::from_value(parameters)?;
    // Read before the view: a purge in between shows as a change at the next call.
    let purges = call.vault().purges()?;
    let view = p.view.open(call.vault(), call.context())?;
    let mut reply = document_row(&view, &p.key, false)?;
    if let Some(layer) = crate::cli::layer::layer_role(call.call.service, call.call.vault)? {
        mark_approval(&view, &p.key, layer.as_deref(), &mut reply)?;
    }
    reply["revision"] = json!(view.revision());
    reply["purges"] = json!(purges);
    Ok(reply)
}

/// In the vaults of a layer a finding says whether a person approved it: without the field it
/// reads as `automatic`, and in the copy of another's layer it is what the publisher declares.
pub(super) fn mark_approval(
    view: &GraphSnapshot<'_>,
    key: &str,
    publisher: Option<&str>,
    row: &mut Value,
) -> Result<()> {
    if arco_doc::key_kind(key) != arco_doc::KeyKind::Finding {
        return Ok(());
    }
    let Some(doc) = view.corpus_document(key)? else {
        return Ok(());
    };
    let fields = view.document_fields(doc.uid)?;
    row["approval"] = json!("automatic");
    for name in arco_doc::APPROVAL_FIELDS {
        if let Some(value) = fields.as_ref().and_then(|fields| fields.fields.get(name)) {
            row[name] = json!(value);
        }
    }
    if let Some(publisher) = publisher {
        row["approval_declared_by"] = json!(publisher);
    }
    Ok(())
}

/// What `corpus_document` says of one key in a view: the active version with its subject and
/// fields, or `document: null` when the key is absent or the view does not see it.
fn document_row(view: &GraphSnapshot<'_>, key: &str, original: bool) -> Result<Value> {
    Ok(match view.corpus_document(key)? {
        Some(doc) => {
            let mut row = json!({"key":doc.key,"document":doc.uid,"title":doc.title,
                "version_revision":doc.revision,
                "ring":doc.ring,"scope":doc.scope,"claims":doc.claims.len()});
            if let Some(fields) = view.document_fields(doc.uid)? {
                row["subject"] = json!(fields.subject);
                row["fields"] = json!(fields.fields);
            }
            if original && let Some(bytes) = view.original(doc.uid)? {
                row["original_base64"] =
                    json!(base64::engine::general_purpose::STANDARD.encode(bytes));
            }
            row
        }
        None => json!({"key":key,"document":null}),
    })
}

pub(super) const DOCUMENTS: Method = Method {
    name: "corpus_documents",
    description: "Read many document keys in one view: for each, what corpus_document gives, and the original when originals is true",
    access: Access::Read,
    required: &["keys"],
    optional: &["branch", "revision", "originals"],
    schema: Some(documents_schema),
    federation: false,
    run: Run::View(documents),
};

fn documents_schema(schema: &mut Value, limits: &Limits) {
    schema["properties"]["keys"] = json!({"type":"array","minItems":1,
        "maxItems":limits.transaction_operations,"items":{"type":"string"},
        "description":"Document keys, answered in this order; at most limits.transaction_operations"});
    schema["properties"]["originals"] = json!({"type":"boolean",
        "description":"Also give each visible document's original, as standard base64 in original_base64"});
}

#[derive(Deserialize)]
struct DocumentsByKey {
    #[serde(flatten)]
    view: View,
    keys: Vec<String>,
    #[serde(default)]
    originals: bool,
}

/// The fields `corpus_documents` takes; `context` is taken off by the service before the
/// method runs.
const DOCUMENTS_FIELDS: &[&str] = &["vault", "branch", "revision", "keys", "originals"];

/// One call for the reads of a gesture: every key is read in the same view, so the versions
/// answered can go to `expected` and `guards` of one transaction.
fn documents(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    // `View` is flattened, so serde cannot deny unknown fields here (see corpus_transaction).
    if let Some(unknown) = parameters.as_object().and_then(|fields| {
        fields
            .keys()
            .find(|key| !DOCUMENTS_FIELDS.contains(&key.as_str()))
    }) {
        return Err(format!(
            "corpus_documents does not take the field {unknown} (it takes vault, branch, revision, context, keys, originals)"
        )
        .into());
    }
    let p: DocumentsByKey = serde_json::from_value(parameters)?;
    let max = call.limits().transaction_operations;
    if p.keys.is_empty() || p.keys.len() > max {
        return Err(format!("keys must be between 1 and {max}").into());
    }
    let purges = call.vault().purges()?;
    let view = p.view.open(call.vault(), call.context())?;
    let rows = p
        .keys
        .iter()
        .map(|key| document_row(&view, key, p.originals))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"revision":view.revision(),"purges":purges,"documents":rows}))
}

pub(super) const SELECT: Method = Method {
    name: "corpus_select",
    description: "Entities of a kind described by visible active documents that satisfy a condition on fields and relations, in UID order, a page at a time",
    access: Access::Read,
    required: &["kind"],
    optional: &["where", "fields", "after", "limit", "branch", "revision"],
    schema: Some(select_schema),
    federation: false,
    run: Run::View(select),
};

fn select_schema(schema: &mut Value, limits: &Limits) {
    relations_limit(schema, limits);
    schema["properties"]["after"] = json!({"type":"integer","minimum":0,
        "description":"Return entities with a UID above this one: pass next_after from the previous page, with the same revision."});
}

fn select(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: SelectQuery = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    check_limit(p.limit, call.limits().relations, "select")?;
    let page = view.corpus_select(&arco_core::Select {
        kind: p.kind.clone(),
        condition: p.condition,
        fields: p.fields,
        after: p.after,
        limit: p.limit,
    })?;
    let mut reply = json!({"kind":p.kind,"revision":view.revision(),"entities":page.rows});
    if let Some(next) = page.next_after {
        reply["next_after"] = json!(next);
    }
    if !page.unindexed.is_empty() {
        reply["unindexed"] = json!(page.unindexed);
    }
    Ok(reply)
}

pub(super) const FIELD_VALUES: Method = Method {
    name: "corpus_field_values",
    description: "The values of a document field with the number of visible entities that have each one, most frequent first",
    access: Access::Read,
    required: &["field"],
    optional: &["kind", "limit", "branch", "revision"],
    schema: Some(relations_limit),
    federation: false,
    run: Run::View(field_values),
};

fn field_values(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: FieldValuesQuery = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    check_limit(p.limit, call.limits().relations, "field values")?;
    let (values, indexed) = view.corpus_field_values(&p.field, p.kind.as_deref(), p.limit)?;
    Ok(json!({"field":p.field,"revision":view.revision(),"indexed":indexed,"values":values}))
}
