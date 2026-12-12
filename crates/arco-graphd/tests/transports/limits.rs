//! Configured limits, next pages, packing threads and readable errors, from the CLI and MCP.
//! Two configurations open the same vault in turn: one with small limits, one with the defaults
//! of v0.4.0. Walking the pages of the first gives exactly the whole answer of the second.

use std::path::Path;

use serde_json::{Value, json};

use super::ken_release::Mcp;
use super::{call, call_error};

const NOTES: usize = 7;
const TARGETS: usize = 5;

fn write_config(path: &Path, limits: Option<Value>, threads: Option<u64>) {
    let mut packing = json!({"codec":"brotli","level":5});
    if let Some(threads) = threads {
        packing["threads"] = json!(threads);
    }
    let mut config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,"originals_compression":packing}},
        "sessions":{"ken":{"vaults":{"m":{"manage":true,"write":true}}}}
    });
    if let Some(limits) = limits {
        config["limits"] = limits;
    }
    std::fs::write(path, config.to_string()).unwrap();
}

fn note(n: usize) -> Value {
    let text = format!("fattura numero {n} per il computer del reparto");
    json!({"vault":"m","document":{
        "key": format!("note/{n}"), "title": format!("nota {n}"), "ring": "Public", "scope": 0,
        "original": text.repeat(40).as_bytes(),
        "segments": [{"text": text, "location": {"Lines": {"first": 1, "last": 1}}}],
        "claims": [{"subject":{"kind":"scheda","name":"ISS-025"},"predicate":"ha_decisione",
                    "object":{"kind":"decisione","name":format!("decisione {n}")},"segment":0}]
    }})
}

fn markdown(key: &str, text: &str) -> Value {
    json!({"vault":"m","document_format":"markdown","document":{
        "key": key, "title": key, "ring": "Public", "scope": 0,
        "original": text.as_bytes(), "segments": [], "claims": []}})
}

/// Every page of a call, following next_offset, with the list found under `field`.
fn pages(config: &Path, method: &str, params: Value, field: &str) -> (Vec<Value>, Vec<usize>) {
    let (mut items, mut sizes, mut offset) = (Vec::new(), Vec::new(), 0u64);
    loop {
        let mut request = params.clone();
        request["offset"] = json!(offset);
        let reply = call(config, "ken", method, request);
        let page = reply[field].as_array().unwrap().clone();
        sizes.push(page.len());
        items.extend(page);
        match reply.get("next_offset").and_then(Value::as_u64) {
            Some(next) => {
                // Calls that report truncation say so on every page but the last.
                assert!(
                    reply
                        .get("truncated")
                        .and_then(Value::as_bool)
                        .unwrap_or(true)
                );
                offset = next;
            }
            None => break,
        }
    }
    (items, sizes)
}

#[test]
fn small_limits_page_through_everything_the_defaults_return_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let small = folder.path().join("small.json");
    let defaults = folder.path().join("defaults.json");
    write_config(
        &small,
        Some(json!({"search_hits":3,"relations":2,"paths":2,"traverse_hops":5,"search_indexes":2})),
        Some(4),
    );
    write_config(&defaults, None, None);

    for n in 0..NOTES {
        call(&small, "ken", "corpus_import", note(n));
    }
    for n in 0..TARGETS {
        call(
            &small,
            "ken",
            "corpus_import",
            markdown(&format!("t{n}.md"), "# parte"),
        );
    }
    let links: String = (0..TARGETS)
        .map(|n| format!("Vedi [parte {n}](t{n}.md).\n"))
        .collect();
    call(
        &small,
        "ken",
        "corpus_import",
        markdown("fonte.md", &format!("# Fonte\n{links}")),
    );

    // Search: pages of 3 passages, and of 3 native node UIDs, cover the whole default answer.
    let search = json!({"vault":"m","query":"fattura","limit":50,"include_native":true});
    let whole = call(&defaults, "ken", "corpus_search", search.clone());
    assert_eq!(whole["hits"].as_array().unwrap().len(), NOTES);
    assert!(whole.get("next_offset").is_none(), "{whole}");
    let (hits, sizes) = pages(&small, "corpus_search", search.clone(), "hits");
    assert_eq!(sizes, [3, 3, 1]);
    assert_eq!(Value::Array(hits), whole["hits"]);
    let first = call(&small, "ken", "corpus_search", search.clone());
    assert_eq!(
        (first["truncated"].clone(), first["next_offset"].clone()),
        (json!(true), json!(3))
    );
    assert_eq!(first["node_uids_next_offset"], 3);
    let mut uids = Vec::new();
    let mut offset = 0;
    loop {
        let mut request = search.clone();
        request["offset"] = json!(offset);
        let reply = call(&small, "ken", "corpus_search", request);
        uids.extend(reply["node_uids"].as_array().unwrap().clone());
        match reply["node_uids_next_offset"].as_u64() {
            Some(next) => offset = next,
            None => break,
        }
    }
    assert_eq!(Value::Array(uids), whole["node_uids"]);

    // Lexical similarity.
    let similar = json!({"vault":"m","query":"fattura computer","limit":50});
    let whole = call(&defaults, "ken", "corpus_similar", similar.clone());
    let (hits, _) = pages(&small, "corpus_similar", similar, "hits");
    assert_eq!(Value::Array(hits), whole["hits"]);

    // Relations of one entity, all relations, document links, paths: pages of 2.
    let entity = json!({"vault":"m","entity":{"kind":"scheda","name":"ISS-025"},"limit":2});
    let mut whole = call(
        &defaults,
        "ken",
        "corpus_entity_relations",
        json!({
        "vault":"m","entity":{"kind":"scheda","name":"ISS-025"},"limit":1000}),
    );
    let (mut relations, sizes) = pages(&small, "corpus_entity_relations", entity, "relations");
    assert_eq!(sizes, [2, 2, 2, 1]);
    let by_object = |list: &mut Vec<Value>| list.sort_by_key(|r| r["object"]["name"].to_string());
    by_object(&mut relations);
    let mut expected = whole["relations"].as_array_mut().unwrap().clone();
    by_object(&mut expected);
    assert_eq!(relations, expected);
    let wide = call_error(
        &small,
        "ken",
        "corpus_entity_relations",
        json!({
        "vault":"m","entity":{"kind":"scheda","name":"ISS-025"},"limit":3}),
    );
    assert!(
        wide.contains("Error: relation limit must be between 1 and 2"),
        "{wide}"
    );

    let all = json!({"vault":"m","limit":50});
    let whole = call(&defaults, "ken", "corpus_relations", all.clone());
    let (relations, _) = pages(&small, "corpus_relations", all, "relations");
    assert_eq!(relations.len(), NOTES + TARGETS);
    assert_eq!(Value::Array(relations), whole["relations"]);

    let links = json!({"vault":"m","source_key":"fonte.md","limit":50});
    let whole = call(&defaults, "ken", "corpus_document_links", links.clone());
    let (found, sizes) = pages(&small, "corpus_document_links", links, "links");
    assert_eq!(sizes, [2, 2, 1]);
    assert_eq!(Value::Array(found), whole["links"]);

    let paths = json!({"vault":"m","topic":{"kind":"scheda","name":"ISS-025"},"steps":["ha_decisione"],"limit":2});
    let mut whole = call(
        &defaults,
        "ken",
        "corpus_paths",
        json!({
        "vault":"m","topic":{"kind":"scheda","name":"ISS-025"},"steps":["ha_decisione"],"limit":100}),
    );
    let (found, sizes) = pages(&small, "corpus_paths", paths, "paths");
    assert_eq!(sizes, [2, 2, 2, 1]);
    assert_eq!(Value::Array(found), whole["paths"].take());

    // Hops follow the configured ceiling.
    let traverse = |hops: u64| json!({"vault":"m","uid":1,"hops":hops,"direction":"Forward"});
    assert!(
        call_error(&small, "ken", "corpus_traverse", traverse(6)).contains("hop limit exceeded")
    );
    call(&small, "ken", "corpus_traverse", traverse(5));
    call(&defaults, "ken", "corpus_traverse", traverse(32));

    // Packing on four threads keeps every original.
    let packed = call(&small, "ken", "vault_pack_originals", json!({"vault":"m"}));
    assert!(packed["done"].as_bool().unwrap(), "{packed}");
    assert!(
        packed["packed"].as_u64().unwrap() >= NOTES as u64,
        "{packed}"
    );
    let check = std::process::Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["cli", small.to_str().unwrap(), "ken", "verify", "m"])
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
    let found = call(
        &small,
        "ken",
        "corpus_search",
        json!({"vault":"m","query":"numero 3"}),
    );
    let uid = found["hits"][0]["document"].clone();
    let blob = call(
        &small,
        "ken",
        "get_raw_blob",
        json!({"vault":"m","uid":uid}),
    );
    let text = "fattura numero 3 per il computer del reparto".repeat(40);
    assert_eq!(blob["bytes"], json!(text.as_bytes()));

    // The tool catalog shows the configured maxima and the offset field.
    let mut mcp = Mcp::start(&small, "ken");
    let tools = mcp.send(json!({"jsonrpc":"2.0","id":9,"method":"tools/list"}));
    let tool = |name: &str| {
        tools["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == name)
            .unwrap()["inputSchema"]["properties"]
            .clone()
    };
    assert_eq!(tool("corpus_entity_relations")["limit"]["maximum"], 2);
    assert_eq!(tool("corpus_paths")["limit"]["maximum"], 2);
    assert_eq!(tool("corpus_traverse")["hops"]["maximum"], 5);
    for name in [
        "corpus_search",
        "corpus_similar",
        "corpus_relations",
        "corpus_entity_relations",
        "corpus_document_links",
        "corpus_paths",
    ] {
        assert_eq!(tool(name)["offset"]["minimum"], 0, "{name}");
    }
    let page = mcp
        .tool(
            "corpus_search",
            json!({"vault":"m","query":"fattura","offset":6}),
        )
        .unwrap();
    assert_eq!(
        (
            page["hits"].as_array().unwrap().len(),
            page["truncated"].clone()
        ),
        (1, json!(false))
    );
    mcp.close();
}

#[test]
fn limits_outside_their_range_stop_the_service_and_errors_read_as_text() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let started = |limits: Option<Value>, threads: Option<u64>| {
        write_config(&path, limits, threads);
        call_error(&path, "ken", "vault_status", json!({"vault":"m"}))
    };
    let wrong = started(Some(json!({"search_hits":0})), None);
    assert!(
        wrong.contains("Error: limits.search_hits must be between 1 and 100000"),
        "{wrong}"
    );
    let wrong = started(Some(json!({"relations":2_000_000})), None);
    assert!(
        wrong.contains("limits.relations must be between 1 and 1000000"),
        "{wrong}"
    );
    let wrong = started(Some(json!({"pagine":3})), None);
    assert!(wrong.contains("unknown field `pagine`"), "{wrong}");
    let wrong = started(None, Some(0));
    assert!(
        wrong.contains("originals_compression.threads must be between 1 and 64"),
        "{wrong}"
    );

    // G10: the block cache of a vault, in MiB, from 1 to 65536.
    let vault_with = |cache: Value| {
        std::fs::write(
            &path,
            json!({
                "vaults":{"m":{"path":"m","durability":"buffer","create":true,"cache_mb":cache}},
                "sessions":{"ken":{"vaults":{"m":{"manage":true,"write":true}}}}
            })
            .to_string(),
        )
        .unwrap();
    };
    for refused in [json!(0), json!(65_537)] {
        vault_with(refused);
        let wrong = call_error(&path, "ken", "vault_status", json!({"vault":"m"}));
        assert!(
            wrong.contains("cache_mb must be between 1 and 65536"),
            "{wrong}"
        );
    }
    // The cache the mounted vault really has: the configured one, else 64 MiB. One MCP session
    // keeps the service, so the read mounts the vault and vault_status then sees it mounted.
    for (cache, bytes) in [(json!(48), 48u64 << 20), (Value::Null, 64 << 20)] {
        vault_with(cache);
        let mut mcp = Mcp::start(&path, "ken");
        mcp.tool("corpus_document", json!({"vault":"m","key":"nessuno"}))
            .unwrap();
        let status = mcp.tool("vault_status", json!({"vault":"m"})).unwrap();
        assert_eq!(status["cache_bytes"], json!(bytes), "{status}");
        mcp.close();
    }

    // A note outside the main branch policy: the message, not the internal name of the error.
    std::fs::write(
        &path,
        json!({
            "vaults":{"m":{"path":"m","durability":"buffer","create":true}},
            "sessions":{"ken":{"vaults":{"m":{"manage":true,"write":true,
                "context":{"max_ring":"Operational","allowed_scopes":[]}}}}}
        })
        .to_string(),
    )
    .unwrap();
    let mut secret = note(0);
    secret["document"]["ring"] = json!("Operational");
    let refused = call_error(&path, "ken", "corpus_import", secret);
    assert!(
        refused.contains("Error: graph mutation exceeds the branch access policy"),
        "{refused}"
    );
    assert!(!refused.contains("AclBranchViolation"), "{refused}");
    let unknown = call_error(
        &path,
        "ken",
        "corpus_search",
        json!({"vault":"altro","query":"x"}),
    );
    assert_eq!(unknown.trim(), "Error: vault not authorized");
}
