//! Ordinary CLI reads must obey exactly the same scope policy as point reads.
use super::call;
use serde_json::json;

#[test]
fn native_pattern_reads_of_an_open_main_keep_session_scopes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let cfg = json!({"vaults":{"m":{"path":"m","durability":"buffer","create":true,"main_branch_ring":"Operational"}},
    "sessions":{
        "owner":{"vaults":{"m":{"write":true,"manage":true,"all_scopes":true,"context":{"max_ring":"Operational","allowed_scopes":[]}}}},
        "global":{"vaults":{"m":{}}},
        "one":{"vaults":{"m":{"context":{"max_ring":"Public","allowed_scopes":[1]}}}}
    }});
    std::fs::write(&path, cfg.to_string()).unwrap();
    for (name, id) in [("one", 1), ("two", 2)] {
        assert_eq!(
            call(
                &path,
                "owner",
                "scope_register",
                json!({"vault":"m","name":name})
            )["scope"],
            id
        );
    }
    let nodes: Vec<_> = (0..3).map(|scope| json!({"kind":"nota","original":b"synthetic","access_ring":"Public","scope_id":scope})).collect();
    let put = call(
        &path,
        "owner",
        "graph_put_batch",
        json!({"vault":"m","batch":{"nodes":nodes,"edges":[]}}),
    );
    let ids = put["nodes"].as_array().unwrap();
    let query = || json!({"vault":"m","pattern":{"All":[]}});
    let all = call(&path, "owner", "graph_pattern_intersect", query());
    assert_eq!(all["uids"], json!(ids));
    let point = call(
        &path,
        "global",
        "graph_get_node",
        json!({"vault":"m","uid":ids[2]}),
    );
    assert!(point["node"].is_null(), "{point}");
    let global = call(&path, "global", "graph_pattern_intersect", query());
    let scoped = call(&path, "one", "graph_pattern_intersect", query());
    assert_eq!(global["uids"], json!([ids[0]]));
    assert_eq!(scoped["uids"], json!([ids[0], ids[1]]));
    assert_eq!(global["revision"], all["revision"]);
    assert_eq!(scoped["revision"], all["revision"]);
}
