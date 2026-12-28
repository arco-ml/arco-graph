//! Searching the passages of documents: lexical search, lexical similarity and the semantic
//! knowledge path with its sources.
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Access, Method, Run, View, ViewCall, default_limit, fetch, limit_schema, next_offset};
use crate::Result;
use crate::limits::{Limits, page};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    #[serde(flatten)]
    view: View,
    query: String,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    include_native: bool,
    /// `corpus_search` only: one row for each document, with what the ranking knows.
    #[serde(default)]
    distinct_documents: bool,
}

fn default_knowledge_limit() -> usize {
    5
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KnowledgeQuery {
    #[serde(flatten)]
    view: View,
    query: String,
    #[serde(default = "default_knowledge_limit")]
    limit: usize,
}

pub(super) const SEARCH: Method = Method {
    name: "corpus_search",
    description: "Search indexed document passages",
    access: Access::Read,
    required: &["query"],
    optional: &[
        "branch",
        "revision",
        "limit",
        "offset",
        "include_native",
        "distinct_documents",
    ],
    schema: None,
    federation: false,
    run: Run::View(search),
};

fn search(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: Search = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    let index = call.mounted.index(&view, call.context())?;
    let limit = p.limit.min(call.limits().search_hits);
    // One hit more than requested tells whether the answer was cut.
    let wanted = fetch(p.offset, limit)?;
    // Without `distinct_documents` the answer is the one of before 0.17, order included.
    let mut results = if p.distinct_documents {
        let ranked = index.ranked(&p.query, wanted);
        let (hits, next) = page(ranked.hits, p.offset, limit);
        let mut results = json!({"hits": hits, "weak": ranked.weak, "truncated": next.is_some()});
        next_offset(&mut results, "next_offset", next);
        // With no row there is nothing to compare them with, and the query is not echoed.
        if results["hits"]
            .as_array()
            .is_some_and(|hits| !hits.is_empty())
        {
            results["words"] = json!(ranked.words);
        }
        results
    } else {
        let (hits, next) = page(index.search(&p.query, wanted), p.offset, limit);
        let mut results = json!({"hits": hits, "truncated": next.is_some()});
        next_offset(&mut results, "next_offset", next);
        results
    };
    results["revision"] = json!(view.revision());
    if let Some(layer) = crate::cli::layer::layer_role(call.call.service, call.call.vault)? {
        let mut approvals = serde_json::Map::new();
        for hit in results["hits"].as_array().into_iter().flatten() {
            let Some(key) = hit["key"].as_str() else {
                continue;
            };
            let mut row = json!({});
            super::corpus_read::mark_approval(&view, key, layer.as_deref(), &mut row)?;
            if row.get("approval").is_some() {
                approvals.insert(key.to_owned(), row);
            }
        }
        if !approvals.is_empty() {
            results["approvals"] = Value::Object(approvals);
        }
    }
    if p.include_native {
        let uids = view.search_node_text(&p.query, wanted)?;
        let (uids, next) = page(uids.into_iter().collect(), p.offset, limit);
        results["node_uids_truncated"] = json!(next.is_some());
        results["node_uids"] = json!(uids);
        next_offset(&mut results, "node_uids_next_offset", next);
    }
    Ok(results)
}

pub(super) const KNOWLEDGE_PATH: Method = Method {
    name: "corpus_knowledge_path",
    description: "Rank visible passages by semantic similarity and follow documented relations to their sources",
    access: Access::Read,
    required: &["query"],
    optional: &["branch", "revision", "limit"],
    schema: Some(knowledge_limit),
    federation: false,
    run: Run::View(knowledge_path),
};

fn knowledge_limit(schema: &mut Value, limits: &Limits) {
    schema["properties"]["limit"] = limit_schema(limits.knowledge_hits, 5);
}

fn knowledge_path(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: KnowledgeQuery = serde_json::from_value(parameters)?;
    let view = p.view.open(call.vault(), call.context())?;
    let limits = call.limits();
    if p.query.trim().is_empty() || !(1..=limits.knowledge_hits).contains(&p.limit) {
        return Err(format!(
            "knowledge path requires a nonempty query and a limit between 1 and {}",
            limits.knowledge_hits
        )
        .into());
    }
    let encoder = call
        .mounted
        .semantic
        .as_ref()
        .ok_or("semantic retrieval is not configured for this vault")?;
    crate::knowledge_path::search(
        call.vault(),
        &view,
        &p.query,
        p.limit,
        limits.knowledge_paths_per_hit,
        encoder,
    )
}

pub(super) const SIMILAR: Method = Method {
    name: "corpus_similar",
    description: "Rank authorized passages by lexical similarity",
    access: Access::Read,
    required: &["query"],
    optional: &["branch", "revision", "limit", "offset"],
    schema: None,
    federation: false,
    run: Run::View(similar),
};

fn similar(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: Search = serde_json::from_value(parameters)?;
    if p.include_native {
        return Err("include_native is available for corpus_search".into());
    }
    if p.distinct_documents {
        return Err("distinct_documents is available for corpus_search".into());
    }
    let view = p.view.open(call.vault(), call.context())?;
    let index = call.mounted.index(&view, call.context())?;
    let limit = p.limit.min(call.limits().search_hits);
    let found = index.similar(&p.query, fetch(p.offset, limit)?);
    let (hits, next) = page(found, p.offset, limit);
    let mut result = json!({"revision":view.revision(),"hits":hits});
    next_offset(&mut result, "next_offset", next);
    Ok(result)
}
