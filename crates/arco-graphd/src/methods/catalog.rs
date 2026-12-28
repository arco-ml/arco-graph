//! The MCP tool list, built from the registry: one input schema per call from its parameters,
//! the call's own changes, and the call context for the calls that read a view.
//!
//! A parameter's schema is written once here, by name, and shared by every call that takes it.
use serde_json::{Value, json};

use super::{METHODS, Run};
use crate::limits::Limits;

/// The tool list, with the maxima of this service's configured limits.
pub(crate) fn tool_catalog(limits: &Limits) -> Value {
    Value::Array(
        METHODS
            .iter()
            .map(|method| {
                let mut schema = input_schema(method.required, method.optional);
                if let Some(change) = method.schema {
                    change(&mut schema, limits);
                }
                if matches!(method.run, Run::View(_)) {
                    schema["properties"]["context"] = call_context_schema();
                    if let Some(variants) = schema["oneOf"].as_array_mut() {
                        for variant in variants {
                            variant["properties"]["context"] = call_context_schema();
                        }
                    }
                }
                json!({"name":method.name,"description":method.description,"inputSchema":schema})
            })
            .collect(),
    )
}

pub(super) fn input_schema(fields: &[&str], optional: &[&str]) -> Value {
    let required = std::iter::once("vault")
        .chain(fields.iter().copied())
        .collect::<Vec<_>>();
    let properties = required
        .iter()
        .chain(optional)
        .map(|name| (name.to_string(), field_schema(name)))
        .collect::<serde_json::Map<_, _>>();
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

fn call_context_schema() -> Value {
    json!({"type":"object","additionalProperties":false,
    "description":"Narrow this call to fewer rings and scopes than the session allows; it can never widen them.",
    "properties":{
        "max_ring":{"enum":["Public","Operational","Coordination","Secret"]},
        "allowed_scopes":{"type":"array","items":{"type":"integer","minimum":0,"maximum":u32::MAX}}
    }})
}

pub(super) fn field_schema(field: &str) -> Value {
    match field {
        "uid" | "source" | "target" | "branch" | "revision" | "anchor_uid" | "subject"
        | "limit" | "against_branch" | "against_revision" | "keep_duration_ms" => {
            json!({"type":"integer","minimum":0})
        }
        "keep_last_revs" => json!({"type":"integer","minimum":1}),
        "hops" => json!({"type":"integer","minimum":0,"maximum":32}),
        "offset" => json!({"type":"integer","minimum":0,"default":0,
            "description":"Skip this many results: pass next_offset from the previous page, with the same revision."}),
        "batch" => json!({"type":"object","required":["nodes","edges"], "properties":{
            "nodes":{"type":"array","description":"Each node takes kind, original bytes, access_ring, scope_id, optional status and horizon (0–255), and an optional stable key <progetto>:<tipo>/<nome>, unique in the branch and never reused."},
            "edges":{"type":"array","description":"Each edge takes source, predicate, target, optional status, weight_cost, confidence (0–100) and attrs_json (JSON bytes). Endpoints use {New:index} or {Existing:uid}."}
        }}),
        "pattern" | "document" => json!({"type":"object"}),
        "document_format" => {
            json!({"type":"string","enum":["markdown","text","pdf","spreadsheet"]})
        }
        "topic" | "entity" => json!({"type":"object","required":["kind","name"],"properties":{
            "kind":{"type":"string","minLength":1},"name":{"type":"string","minLength":1}
        }}),
        "steps" => {
            json!({"type":"array","minItems":1,"maxItems":4,"items":{"type":"string","minLength":1}})
        }
        "vertices" => json!({"type":"array","items":{"type":"integer","minimum":0}}),
        "predicates" => json!({"type":"array","items":{"type":"string"}}),
        "direction" => json!({"type":"string","enum":["Forward","Reverse","Both"]}),
        "status" => {
            json!({"type":"string","enum":["Extracted","Inferred","Approved","DeadEnd","RolledBack"]})
        }
        "horizon" => json!({"type":"integer","minimum":0,"maximum":255}),
        "include_native" => {
            json!({"type":"boolean","description":"Also return matching native node UIDs in this view."})
        }
        "distinct_documents" => {
            json!({"type":"boolean","description":"corpus_search only: one row for each document, ordered also by parts of words, with score, matched, superseded, subject and fields."})
        }
        "entity_refs" => {
            json!({"type":"array","items":{"type":"object","required":["entity","uid"],"properties":{
                "entity":{"type":"object","required":["kind","name"],"properties":{"kind":{"type":"string"},"name":{"type":"string"}}},
                "uid":{"type":"integer","minimum":0}
            }}})
        }
        "policy" => json!({"type":"object","required":["ring","scopes"],"properties":{
            "ring":{"enum":["Public","Operational","Coordination","Secret"]},
            "scopes":{"type":"array","items":{"type":"integer","minimum":0,"maximum":u32::MAX}}
        }}),
        "expected" => {
            json!({"description":"The UID of the active version (from corpus_import or corpus_document), or \"absent\" for a key with no active version. On a mismatch nothing is written.",
            "oneOf":[{"type":"integer","minimum":0},{"const":"absent"}]})
        }
        "operations" => {
            json!({"type":"array","minItems":1,"items":{"type":"object","required":["document"],"additionalProperties":false,
            "properties":{"document":field_schema("document"),"document_format":field_schema("document_format"),
                "entity_refs":field_schema("entity_refs"),"expected":field_schema("expected"),
                "sequence":{"type":"string","minLength":1,"maxLength":256,
                    "description":"Number this new document with the next value of this sequence (main branch only). {n} in the key and title becomes the number."}}}})
        }
        "guards" => {
            json!({"type":"array","items":{"type":"object","additionalProperties":false,
            "oneOf":[{"required":["key","expected"]},{"required":["select","revision"]}],
            "properties":{"key":{"type":"string","minLength":1},"expected":field_schema("expected"),
                "select":{"type":"object","required":["kind"],"additionalProperties":false,
                    "properties":{"kind":field_schema("kind"),"where":field_schema("where")},
                    "description":"A corpus_select this transaction read (kind and where, every page)."},
                "revision":{"type":"integer","minimum":0,
                    "description":"The revision the first page of that corpus_select answered."}}},
            "description":"What this transaction read without writing, checked in the same turn as the writes. A document: key and the active version read (or \"absent\"); a document this call cannot see reads as absent. A corpus_select: select and revision; the entities it answers now must be those it answered then. If one changed, nothing is written and the error names that key (select:<kind> for a selection). Operations and guards together count against limits.transaction_operations."})
        }
        "sequence" => json!({"type":"string","minLength":1,"maxLength":256}),
        "kind" => json!({"type":"string","minLength":1,
            "description":"Kind of the entities: those a document names as its subject."}),
        "field" => json!({"type":"string","minLength":1,"maxLength":256}),
        "fields" => json!({"type":"array","items":{"type":"string","minLength":1},
            "description":"Fields to return for each entity; all of them when omitted."}),
        "where" => json!({"type":"object",
            "description":"A condition: {\"all\":[…]}, {\"any\":[…]}, {\"not\":{…}}, {\"field\":name,\"equals\":value} or {\"related\":predicate,\"to\":{kind,name}} (\"from\" for the other direction). Values are text, integers, booleans or null."}),
        "after" => json!({"type":"integer","minimum":0,"default":0,
            "description":"Return numbers above this one: pass next_after from the previous page, with the same revision."}),
        _ => json!({"type":"string"}),
    }
}
