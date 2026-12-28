//! K4: editable Markdown with a JSON-valued YAML front matter. The body is literal original
//! text, not a second source of relations. E1 and E2 share collection and import staging.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use arco_core::Vault;
use arco_proto::ReadContext;
use serde_json::{Value, json};

use crate::Result;
use crate::knowledge::{canonical, file_of, publish_folder};
use crate::knowledge_import::{files_under, import_entries, read_knowledge};
use crate::{KnowledgeExport, KnowledgeImport};

const FOLDER: &str = "conoscenza/testo";
const FORMAT: &str = "arco-conoscenza-testo/1";
/// As in E1: the index of a folder with retirements or restores.
const FORMAT_RETIREMENTS: &str = "arco-conoscenza-testo/2";

fn markdown_file(key: &str) -> Result<String> {
    let file = file_of(key)?;
    Ok(format!(
        "{}.md",
        file.strip_suffix(".json").unwrap_or(&file)
    ))
}

// Escape only the delimiters of the property notation, reversibly, not the whole key.
fn property_target(text: &str) -> String {
    text.replace('%', "%25")
        .replace('[', "%5B")
        .replace(']', "%5D")
        .replace('\n', "%0A")
        .replace('\r', "%0D")
}

fn property_part(text: &str) -> String {
    property_target(text).replace(':', "%3A")
}

fn unescape(text: &str) -> Result<String> {
    Ok(percent_encoding::percent_decode_str(text)
        .decode_utf8()?
        .into_owned())
}

fn render(entry: &Value) -> Result<String> {
    let mut header = entry.as_object().ok_or("E2 needs an object")?.clone();
    if crate::knowledge_import::is_retirement(entry)? {
        header.insert("formato".into(), json!(FORMAT));
        let mut out = String::from("---\n");
        for (field, value) in BTreeMap::from_iter(header) {
            out.push_str(&format!(
                "{field}: {}\n",
                canonical(&value).trim_end_matches('\n')
            ));
        }
        out.push_str("---\n");
        return Ok(out);
    }
    let body = header
        .remove("testo")
        .and_then(|v| v.as_str().map(str::to_owned));
    header.remove("blake3");
    let edges = header.remove("archi").ok_or("E2 needs archi")?;
    let mut relations = Vec::new();
    for edge in edges.as_array().ok_or("E2 archi must be an array")? {
        let mut relation = edge
            .as_object()
            .ok_or("E2 needs a relation object")?
            .clone();
        let predicate = relation.remove("predicato").ok_or("E2 needs predicato")?;
        let target = relation.remove("a").ok_or("E2 needs a target")?;
        relation.insert(
            "collegamento".into(),
            json!(format!(
                "{}:: [[{}]]",
                property_part(predicate.as_str().ok_or("E2 predicato is not text")?),
                property_target(target.as_str().ok_or("E2 target is not text")?)
            )),
        );
        relations.push(Value::Object(relation));
    }
    header.insert("relazioni".into(), json!(relations));
    let origin = header
        .get("campi")
        .and_then(|v| v["valori"].get("origine"))
        .cloned()
        .unwrap_or(Value::Null);
    header.insert("origine".into(), origin);
    header.insert("formato".into(), json!(FORMAT));
    let mut out = String::from("---\n");
    for (field, value) in BTreeMap::from_iter(header) {
        out.push_str(&field);
        out.push_str(": ");
        out.push_str(canonical(&value).trim_end_matches('\n'));
        out.push('\n');
    }
    out.push_str("---\n");
    if let Some(body) = body {
        out.push_str(&body);
    }
    Ok(out)
}

fn parse(markdown: &str) -> Result<Value> {
    let mut rest = markdown
        .strip_prefix("---\n")
        .or_else(|| markdown.strip_prefix("---\r\n"))
        .ok_or("E2 needs YAML front matter")?;
    let mut header = serde_json::Map::new();
    loop {
        let (line, next) = rest
            .split_once('\n')
            .ok_or("E2 front matter is not closed")?;
        rest = next;
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line == "---" {
            break;
        }
        let (field, text) = line
            .split_once(": ")
            .ok_or("E2 expects field: JSON-value")?;
        if header
            .insert(field.to_owned(), serde_json::from_str(text)?)
            .is_some()
        {
            return Err("E2 has a duplicate front matter field".into());
        }
    }
    if header.remove("formato") != Some(json!(FORMAT)) {
        return Err("E2 format is not arco-conoscenza-testo/1".into());
    }
    if header.get("stato") == Some(&json!(crate::knowledge::RETIRED)) && header.len() == 3 {
        return Ok(Value::Object(header));
    }
    let origin = header
        .remove("origine")
        .ok_or("E2 needs origine (null when absent)")?;
    let had_origin = header
        .get("campi")
        .and_then(|v| v["valori"].get("origine"))
        .is_some();
    if !origin.is_null() || had_origin {
        header
            .get_mut("campi")
            .and_then(|v| v["valori"].as_object_mut())
            .ok_or("E2 origine requires document fields (campi)")?
            .insert("origine".into(), origin);
    }
    if header.contains_key("testo") || header.contains_key("blake3") || header.contains_key("archi")
    {
        return Err("E2 testo is the body, archi are relazioni, blake3 is derived".into());
    }
    let relations = header.remove("relazioni").ok_or("E2 needs relazioni")?;
    let mut edges = Vec::new();
    for relation in relations
        .as_array()
        .ok_or("E2 relazioni must be an array")?
    {
        let mut edge = relation
            .as_object()
            .ok_or("E2 needs a relation object")?
            .clone();
        let link = edge.remove("collegamento").ok_or("E2 needs collegamento")?;
        let (predicate, target) = link
            .as_str()
            .and_then(|s| s.strip_suffix("]]"))
            .and_then(|s| s.split_once(":: [["))
            .ok_or("E2 relation needs predicato:: [[chiave]]")?;
        if edge.contains_key("predicato") || edge.contains_key("a") {
            return Err("E2 relation has two sources for its endpoints".into());
        }
        edge.insert("predicato".into(), json!(unescape(predicate)?));
        edge.insert("a".into(), json!(unescape(target)?));
        edges.push(Value::Object(edge));
    }
    header.insert("archi".into(), json!(edges));
    let bytes = if let Some(encoded) = header.get("testo_base64") {
        use base64::Engine;
        if !rest.is_empty() {
            return Err("E2 base64 original requires an empty body".into());
        }
        base64::engine::general_purpose::STANDARD
            .decode(encoded.as_str().ok_or("E2 base64 is not text")?)?
    } else {
        header.insert("testo".into(), json!(rest));
        rest.as_bytes().to_vec()
    };
    header.insert(
        "blake3".into(),
        json!(blake3::hash(&bytes).to_hex().to_string()),
    );
    Ok(Value::Object(header))
}

pub fn export_knowledge_text(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    names: bool,
) -> Result<KnowledgeExport> {
    crate::export_knowledge_with_operational(
        vault,
        context,
        repo,
        true,
        None,
        names,
        &[],
        &Default::default(),
        &[],
    )
}

pub(crate) fn write_knowledge_text(
    mut data: crate::knowledge::ExportData,
    repo: &Path,
) -> Result<KnowledgeExport> {
    crate::knowledge::add_retired(&mut data)?;
    crate::knowledge_forbidden::guard(&mut data, repo, FOLDER, "md")?;
    let mut files = BTreeMap::new();
    let mut nodes = Vec::new();
    for (key, (_, entry)) in data.files {
        let file = markdown_file(&key)?;
        files.insert(file.clone(), render(&entry)?.into_bytes());
        nodes.push(json!({"chiave":key,"file":file}));
    }
    let format = if data.retired.is_empty() && data.restored.is_empty() {
        FORMAT
    } else {
        FORMAT_RETIREMENTS
    };
    files.insert(
        "indice.json".into(),
        canonical(&json!({"formato":format,
        "progetto":data.report.progetto,"nodi":nodes,"sequenze":data.sequences}))
        .into_bytes(),
    );
    publish_folder(repo, "testo", &files)?;
    data.report.cartella = FOLDER;
    Ok(data.report)
}

pub fn import_knowledge_text(
    vault: &Vault,
    context: &ReadContext,
    repo: &Path,
    by: &str,
) -> Result<KnowledgeImport> {
    let (index, entries) = read_knowledge_text(repo)?;
    let mut done = import_entries(vault, context, by, &index, &entries)?;
    done.cartella = FOLDER;
    Ok(done)
}

pub(crate) fn read_knowledge_text(repo: &Path) -> Result<(Value, BTreeMap<String, Value>)> {
    let folder = repo.join(FOLDER);
    let index: Value = serde_json::from_slice(&std::fs::read(folder.join("indice.json"))?)?;
    if index["formato"] != FORMAT && index["formato"] != FORMAT_RETIREMENTS {
        return Err("the folder is not arco-conoscenza-testo/1".into());
    }
    let mut entries = BTreeMap::new();
    let mut retired = BTreeMap::new();
    let mut restored = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut present = BTreeSet::new();
    files_under(&folder, "", &mut present)?;
    present.remove("indice.json");
    for item in index["nodi"]
        .as_array()
        .ok_or("E2 indice.json needs nodi")?
    {
        let key = item["chiave"].as_str().ok_or("E2 needs chiave")?;
        let file = markdown_file(key)?;
        if item["file"] != file {
            return Err("E2 file does not match its key".into());
        }
        if !names.insert(file.to_lowercase()) {
            return Err("E2 duplicate key or file ignoring case".into());
        }
        if !present.remove(&file) {
            return Err("E2 indexed file is missing".into());
        }
        let mut entry = parse(&std::fs::read_to_string(folder.join(file))?)?;
        if entry["chiave"] != key {
            return Err("E2 front matter key differs from indice.json".into());
        }
        if crate::knowledge_import::take_restored(&mut entry) {
            restored.insert(key.to_owned());
        }
        if crate::knowledge_import::is_retirement(&entry)? {
            retired.insert(key.to_owned(), entry["quando"].clone());
        } else {
            entries.insert(key.to_owned(), entry);
        }
    }
    if !present.is_empty() {
        return Err("E2 files not named by indice.json; no import written".into());
    }
    let index = crate::knowledge_import::with_retired(index, retired, restored);
    // Both representations in one repository must agree; importing the chosen one cannot
    // silently discard an edit in the other. The full three-way comparison belongs to K5.
    if repo.join("conoscenza/arco/indice.json").exists() {
        let (e1, original) = read_knowledge(repo)?;
        if e1["progetto"] != index["progetto"]
            || e1["sequenze"] != index["sequenze"]
            || e1["ritirate"] != index["ritirate"]
            || e1["ripristinate"] != index["ripristinate"]
            || original != entries
        {
            return Err("E1/E2 conflict: the two representations differ; no import written".into());
        }
    }
    Ok((index, entries))
}
