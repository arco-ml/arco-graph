use std::fs;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn run(passages: &Value, questions: &Value, options: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let input = |name, value| {
        let path = dir.path().join(name);
        fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
        path
    };
    Command::new(env!("CARGO_BIN_EXE_arco-bench"))
        .arg("--r08-c0")
        .arg(input("passages.json", passages))
        .arg(input("questions.json", questions))
        .args(options)
        .output()
        .unwrap()
}

fn results(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn c0_emits_stable_ranked_passage_ids_and_empty_seeds_for_tokenless_queries() {
    let passages = json!({"passages": [
        {"id":"p/z","text":"access request"},
        {"id":"p/a","text":"access request"},
        {"id":"p/é","text":"access request objection erasure"},
    ]});
    let questions = json!({"questions": [
        {"id":"q/fr","text":"ACCESS REQUEST","class":"lexical","relevant":{"p/é":3}},
        {"id":"q/2","text":"?!"},
    ]});
    let dir = tempfile::tempdir().unwrap();
    let trace = dir.path().join("times.json");
    let all = results(run(
        &passages,
        &questions,
        &["--timings", trace.to_str().unwrap()],
    ));
    assert_eq!(
        all,
        json!({"system":"C0:native-lexical","results":{
            "q/fr":["p/a","p/z","p/é"],
            "q/2":[]
        }})
    );
    let times: Value = serde_json::from_slice(&fs::read(trace).unwrap()).unwrap();
    for id in ["q/fr", "q/2"] {
        assert!(times["warm_query_ms"][id].as_f64().unwrap() >= 0.0);
    }

    let mut reversed = passages;
    reversed["passages"].as_array_mut().unwrap().reverse();
    let limited = results(run(&reversed, &questions, &["--k", "1"]));
    assert_eq!(limited["results"], json!({"q/fr":["p/a"],"q/2":[]}));
}

#[test]
fn c0_rejects_ambiguous_seed_ids_in_either_bank() {
    let row = json!({"id":"same","text":"passage one"});
    let duplicate = json!({"id":"same","text":"different content"});
    let passages = json!({"passages":[row]});
    let questions = json!({"questions":[row]});
    for output in [
        run(&json!({"passages":[row,duplicate]}), &questions, &[]),
        run(&passages, &json!({"questions":[row,duplicate]}), &[]),
        run(&passages, &questions, &["--k", "0"]),
    ] {
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
}
