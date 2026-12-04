use arco_core::{PersistMode, Vault};
use arco_doc::{ScopeMapping, export_pack, import_pack};
use arco_proto::{EdgeProperties, EpistemicStatus, ReadContext};
use serde_json::{Value, json};

fn node(uid: u64, text: &str) -> Value {
    json!({
        "uid": uid, "kind": "note", "original": text.as_bytes(),
        "hash": blake3::hash(text.as_bytes()).to_hex().as_str(),
        "ring": "Public", "scope": "global"
    })
}

fn mixed_pack() -> Value {
    let properties = EdgeProperties {
        status: EpistemicStatus::Inferred,
        confidence: 83,
        weight_cost: 2.5,
        attrs_json: br#"{"method":"inspection"}"#.to_vec(),
    };
    json!({
        "schema": "arco.snapshot.v3", "namespace": "metadata-fixture",
        "ring": "Public", "required_scopes": [], "documents": [],
        "nodes": [node(1, "evidence"), node(2, "component")],
        "edges": [
            {"source": 1, "predicate": "proposes", "target": 2, "citation": null,
             "properties": properties},
            {"source": 2, "predicate": "mentions", "target": 1, "citation": null,
             "properties": EdgeProperties::default()}
        ]
    })
}

#[test]
fn v3_round_trips_user_attributes_and_ordinary_edges_together() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let ctx = ReadContext::default();
    let input = mixed_pack();
    let imported = import_pack(
        &vault,
        0,
        &ctx,
        &serde_json::to_vec(&input).unwrap(),
        &ScopeMapping::default(),
    )
    .unwrap();
    let bytes = export_pack(&vault, imported.branch, None, &ctx, "metadata-fixture").unwrap();
    let output: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(output["schema"], "arco.snapshot.v3");
    assert_eq!(output["edges"], input["edges"]);
}

#[test]
fn invalid_v3_metadata_and_provenance_are_rejected_before_staging() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let ctx = ReadContext::default();
    let before = vault.branches_for(&ctx).unwrap().len();
    let reject = |pack: &Value| {
        assert!(
            import_pack(
                &vault,
                0,
                &ctx,
                &serde_json::to_vec(pack).unwrap(),
                &ScopeMapping::default()
            )
            .is_err()
        );
        assert_eq!(vault.branches_for(&ctx).unwrap().len(), before);
    };
    let mut broken = mixed_pack();
    broken["schema"] = json!("arco.snapshot.v2");
    reject(&broken);
    let mut broken = mixed_pack();
    broken["edges"][1]
        .as_object_mut()
        .unwrap()
        .remove("properties");
    reject(&broken);
    for (field, value) in [
        ("confidence", json!(101)),
        ("weight_cost", Value::Null),
        (
            "attrs_json",
            json!(br#"{"arco_citation_v1":[1,0,1,1,1]}"#.as_slice()),
        ),
    ] {
        let mut broken = mixed_pack();
        broken["edges"][0]["properties"][field] = value;
        reject(&broken);
    }
    let mut broken = mixed_pack();
    broken["edges"][0]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("status");
    reject(&broken);
    let mut broken = mixed_pack();
    broken["edges"][1]["citation"] = json!([1, {"first":1, "last":3}]);
    reject(&broken);
    let mut broken = mixed_pack();
    broken["edges"][0]["citation"] = json!([1, {"first":1, "last":1}]);
    reject(&broken);
}

#[test]
fn canonically_equal_predicates_cannot_compete_for_a_restored_approval() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let ctx = ReadContext::default();
    let before = vault.branches_for(&ctx).unwrap().len();
    let mut pack = mixed_pack();
    let native = &mut pack["edges"][0];
    native["predicate"] = json!("dépend");
    let mut cited = native.clone();
    cited["predicate"] = json!("de\u{301}pend");
    cited["citation"] = json!([1, {"first":1, "last":1}]);
    cited["properties"] = json!(EdgeProperties {
        status: EpistemicStatus::Approved,
        confidence: 92,
        ..Default::default()
    });
    pack["edges"][1] = cited;
    for _ in 0..2 {
        let error = import_pack(
            &vault,
            0,
            &ctx,
            &serde_json::to_vec(&pack).unwrap(),
            &ScopeMapping::default(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("invalid graph relationship"));
        assert_eq!(vault.branches_for(&ctx).unwrap().len(), before);
        pack["edges"].as_array_mut().unwrap().reverse();
    }
}
