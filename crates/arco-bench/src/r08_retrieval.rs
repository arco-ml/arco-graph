use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufReader, Write};
use std::time::Instant;

use arco_core::{CorpusInput, PersistMode, SearchIndex, Segment, SourceLocation, Vault};
use arco_proto::{AccessRing, ReadContext};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Row {
    id: String,
    text: String,
}

#[derive(Deserialize)]
struct Passages {
    passages: Vec<Row>,
}

#[derive(Deserialize)]
struct Questions {
    questions: Vec<Row>,
}

fn check_ids(rows: &[Row], kind: &str) -> Result<(), Box<dyn Error>> {
    let mut ids = HashSet::new();
    for row in rows {
        if row.id.trim().is_empty() {
            return Err(format!("empty {kind} ID").into());
        }
        if !ids.insert(&row.id) {
            return Err(format!("duplicate {kind} ID: {}", row.id).into());
        }
    }
    Ok(())
}

fn import(vault: &Vault, passages: Vec<Row>) -> Result<(), Box<dyn Error>> {
    for passage in passages {
        let last = u32::try_from(passage.text.lines().count().max(1))?;
        vault.import_document(
            0,
            CorpusInput {
                key: passage.id,
                // The native index prefixes the first segment with the document title.
                // Punctuation satisfies the required title without adding ranking tokens.
                title: ".".to_owned(),
                original: passage.text.as_bytes().to_vec(),
                ring: AccessRing::Public,
                scope: 0,
                segments: vec![Segment {
                    location: SourceLocation::Lines { first: 1, last },
                    text: passage.text,
                }],
                claims: Vec::new(),
            },
        )?;
    }
    Ok(())
}

fn milliseconds(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1_000.0
}

pub fn run(mut args: impl Iterator<Item = OsString>) -> Result<(), Box<dyn Error>> {
    let passage_file = args.next().ok_or("missing passages.json")?;
    let question_file = args.next().ok_or("missing questions.json")?;
    let mut k = 50;
    let mut timings_file = None;
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--k") => {
                let value = args.next().ok_or("missing --k value")?;
                k = value.to_str().ok_or("invalid --k")?.parse::<usize>()?;
                if k == 0 {
                    return Err("--k must be positive".into());
                }
            }
            Some("--timings") => timings_file = Some(args.next().ok_or("missing timings path")?),
            _ => return Err(format!("unknown --r08-c0 option: {flag:?}").into()),
        }
    }

    let Passages { passages } = serde_json::from_reader(BufReader::new(File::open(passage_file)?))?;
    let Questions { questions } =
        serde_json::from_reader(BufReader::new(File::open(question_file)?))?;
    check_ids(&passages, "passage")?;
    check_ids(&questions, "question")?;
    let passage_count = passages.len();
    let directory = tempfile::tempdir()?;
    let start = Instant::now();
    {
        let vault = Vault::open(directory.path(), PersistMode::Buffer)?;
        import(&vault, passages)?;
        vault.flush()?;
    }
    let import_ms = milliseconds(start);

    let start = Instant::now();
    let vault = Vault::open(directory.path(), PersistMode::Buffer)?;
    let view = vault.snapshot_for(0, None, &ReadContext::default())?;
    let index = SearchIndex::load(&view)?;
    let reopen_index_ms = milliseconds(start);

    if timings_file.is_some() {
        for question in &questions {
            std::hint::black_box(index.similar(&question.text, k));
        }
    }
    let mut results = BTreeMap::new();
    let mut warm_query_ms = BTreeMap::new();
    for question in &questions {
        let start = Instant::now();
        let hits = index.similar(&question.text, k);
        if timings_file.is_some() {
            warm_query_ms.insert(&question.id, milliseconds(start));
        }
        let ids: Vec<_> = hits.into_iter().map(|hit| hit.source.key).collect();
        results.insert(&question.id, ids);
    }
    if let Some(path) = timings_file {
        let mut writer = File::create(path)?;
        serde_json::to_writer_pretty(
            &mut writer,
            &json!({
                "k": k,
                "passages": passage_count,
                "questions": questions.len(),
                "import_ms": import_ms,
                "reopen_index_ms": reopen_index_ms,
                "warm_query_ms": warm_query_ms,
            }),
        )?;
        writeln!(writer)?;
    }
    let mut stdout = std::io::stdout().lock();
    serde_json::to_writer(
        &mut stdout,
        &json!({"system": "C0:native-lexical", "results": results}),
    )?;
    writeln!(stdout)?;
    Ok(())
}
