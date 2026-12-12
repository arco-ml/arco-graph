//! G5: corpus_traverse gives each relation its distance, answers in a declared order that does
//! not depend on UIDs (distance, subject, predicate, object by kind and name), and takes a
//! `limit` with `truncated`.

use std::path::Path;

use serde_json::{Value, json};

use super::{call, call_error};

fn config(path: &Path) {
    let config = json!({
        "limits":{"relations":10},
        "vaults":{"m":{"path":"m","durability":"buffer","create":true}},
        "sessions":{"plan":{"vaults":{"m":{"manage":true,"write":true}}}}
    });
    std::fs::write(path, config.to_string()).unwrap();
}

/// One document per claim, written in this order: `z-uno` gets its UID before `a-due`, so an
/// order by UID and the declared order by name differ.
const CLAIMS: [(&str, &str); 5] = [
    ("centro", "z-uno"),
    ("centro", "a-due"),
    ("z-uno", "c-quattro"),
    ("a-due", "b-tre"),
    ("b-tre", "d-cinque"),
];

fn write(path: &Path) -> u64 {
    for (n, (subject, object)) in CLAIMS.iter().enumerate() {
        let text = format!("{subject} dipende da {object}");
        call(
            path,
            "plan",
            "corpus_import",
            json!({"vault":"m","document":{"key":format!("plan/legame/{n}"),"title":text,
                "ring":"Public","scope":0,"original":text.as_bytes(),
                "segments":[{"text":text,"location":{"Lines":{"first":1,"last":1}}}],
                "claims":[{"subject":{"kind":"compito","name":subject},"predicate":"dipende_da",
                    "object":{"kind":"compito","name":object},"segment":0}]}}),
        );
    }
    let relations = call(
        path,
        "plan",
        "corpus_entity_relations",
        json!({"vault":"m","entity":{"kind":"compito","name":"centro"},"predicate":"dipende_da","limit":10}),
    );
    relations["relations"][0]["subject_uid"].as_u64().unwrap()
}

fn rows(reply: &Value) -> Vec<(u64, String, String)> {
    reply["relations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["distance"].as_u64().unwrap(),
                row["subject"]["name"].as_str().unwrap().to_owned(),
                row["object"]["name"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn traverse(path: &Path, start: u64, extra: Value) -> Value {
    let mut params = json!({"vault":"m","uid":start,"hops":3,"direction":"Forward"});
    for (name, value) in extra.as_object().unwrap() {
        params[name] = value.clone();
    }
    call(path, "plan", "corpus_traverse", params)
}

#[test]
fn rows_carry_their_distance_in_the_declared_order() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let start = write(&path);
    let all = traverse(&path, start, json!({}));
    let expected: Vec<(u64, String, String)> = [
        (1, "centro", "a-due"),
        (1, "centro", "z-uno"),
        (2, "a-due", "b-tre"),
        (2, "z-uno", "c-quattro"),
        (3, "b-tre", "d-cinque"),
    ]
    .into_iter()
    .map(|(d, s, o)| (d, s.to_owned(), o.to_owned()))
    .collect();
    assert_eq!(rows(&all), expected, "{all}");
    assert_eq!(all["truncated"], false);
    // Each row keeps its sources, as before.
    assert!(all["relations"][0]["sources"].as_array().unwrap().len() == 1);

    let two = traverse(&path, start, json!({"hops":2}));
    assert_eq!(rows(&two), expected[..4].to_vec());
}

#[test]
fn limit_cuts_in_order_and_says_truncated() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let start = write(&path);
    let three = traverse(&path, start, json!({"limit":3}));
    assert_eq!(rows(&three).len(), 3);
    assert_eq!(rows(&three)[2], (2, "a-due".to_owned(), "b-tre".to_owned()));
    assert_eq!(three["truncated"], true);
    let five = traverse(&path, start, json!({"limit":5}));
    assert_eq!(five["truncated"], false);
    for bad in [0, 11] {
        let error = call_error(
            &path,
            "plan",
            "corpus_traverse",
            json!({"vault":"m","uid":start,"hops":3,"direction":"Forward","limit":bad}),
        );
        assert!(
            error.contains("traverse limit must be between 1 and 10"),
            "{error}"
        );
    }
}
