//! G6: load test of arco-graphd from the real entrance (HTTP JSON-RPC), with the documents,
//! guards and retries of arco-plan's gestures (plan-01, messages 37203f4e and 9dc7e2c9).
//!
//! `arco-bench --g6 <arco-graphd> <test root> <port> [elements] [singole|insieme]` starts the given arco-graphd
//! on `127.0.0.1:<port>` with a fresh `compiti` vault under the test root (configured like
//! Ken's), loads `elements` elements with 8 versions of 8 claims each, then measures:
//! "my tasks" with `corpus_select`, a 3-hop `corpus_traverse`, 100 gestures in a row, and
//! concurrent creations with 1, 4 and 8 clients (same parent, other parents of the same
//! project, other projects), with the history counter (a) and with a graph sequence (b).
//! It refuses port 8780 and any root under `%LOCALAPPDATA%\arco-ken`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// A token for a throwaway test root only: it opens nothing else.
const TOKEN: &str = "g6-load-test-token-for-a-throwaway-test-root-only-0123456789";
const VAULT: &str = "compiti";
const PROJECTS: usize = 10;
const ACTORS: usize = 20;
const PARTICIPATIONS: usize = 15;
const VERSIONS: usize = 8;
const ATTEMPTS: usize = 5;
/// The gestures read with one corpus_documents call (G9) instead of one call per key.
static TOGETHER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const STATES: [&str; 5] = ["aperto", "in-corso", "eseguito", "verificato", "chiuso"];

pub fn run(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<()> {
    let exe = PathBuf::from(args.next().ok_or("missing arco-graphd path")?);
    let root = PathBuf::from(args.next().ok_or("missing test root")?);
    let port: u16 = args
        .next()
        .ok_or("missing port")?
        .to_str()
        .ok_or("port")?
        .parse()?;
    let elements: usize = match args.next() {
        Some(v) => v.to_str().ok_or("elements")?.parse()?,
        None => 5_000,
    };
    // "insieme": the gestures read every key with one corpus_documents (G9), not one call each.
    match args.next() {
        Some(v) if v == "insieme" => TOGETHER.store(true, Ordering::Relaxed),
        Some(v) if v == "singole" => {}
        Some(_) => return Err("reads are singole or insieme".into()),
        None => {}
    }
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    if port == 8780 {
        return Err("port 8780 belongs to the working Ken".into());
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let ken = Path::new(&local).join("arco-ken");
        let lower = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
        if lower(&std::path::absolute(&root)?).starts_with(&lower(&ken)) {
            return Err("the root of the working Ken is not a test root".into());
        }
    }
    if root.exists() && std::fs::read_dir(&root)?.next().is_some() {
        return Err(format!("the test root {} must be empty", root.display()).into());
    }
    std::fs::create_dir_all(&root)?;
    if elements < PROJECTS * 10 {
        return Err("at least 100 elements".into());
    }
    let model = Model::new(elements);
    let config = root.join("arco-graphd.json");
    std::fs::write(
        &config,
        json!({
            "vaults":{VAULT:{"path":"vault-compiti","durability":"sync_data","create":true,
                "main_branch_ring":"Operational",
                "field_indexes":["progetto","stato","esecutore","tipo","padre"]}},
            "sessions":{"plan":{"token_hash":blake3::hash(TOKEN.as_bytes()).to_hex().to_string(),
                "vaults":{VAULT:{"write":true,"manage":true,"all_scopes":true,
                    "context":{"max_ring":"Public","allowed_scopes":[]}}}}}
        })
        .to_string(),
    )?;
    let server = Server::start(&exe, &config, port)?;
    let address = server.address.clone();
    println!("G6 arco-graphd {} on {address}", exe.display());
    let mut client = Client::new(&address);
    let init = client.raw(
        "initialize",
        json!({"protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"g6","version":"1"}}),
    )?;
    println!("serverInfo {}", init["result"]["serverInfo"]);

    // 1. Load: one client, versions known from the replies, no reads.
    let mut store = Store::default();
    let started = Instant::now();
    let mut bucket = Vec::new();
    for p in 0..PROJECTS {
        let setup = model.project_setup(p);
        store.transact(&mut client, setup, Vec::new())?;
    }
    let total = model.elements.len();
    for (n, element) in model.elements.iter().enumerate() {
        for version in 1..=VERSIONS {
            let (ops, guards) = model.gesture(element, version, &store, Counter::Document);
            let t = Instant::now();
            store.transact(&mut client, ops, guards)?;
            bucket.push(t.elapsed());
        }
        if (n + 1) % (total / 5).max(1) == 0 || n + 1 == total {
            println!(
                "load {:>5}/{total} elements, gesture {}",
                n + 1,
                Stats::of(&mut bucket)
            );
            bucket.clear();
        }
    }
    let load = started.elapsed();
    println!(
        "load done: {} gestures in {:.1} s, vault {} bytes",
        total * VERSIONS,
        load.as_secs_f64(),
        folder_bytes(&root.join("vault-compiti"))
    );

    // 2. "My tasks": every element of an actor that is not closed, page after page.
    let mut times = Vec::new();
    let mut rows = 0usize;
    let mut uids = Vec::new();
    for q in 0..100 {
        let actor = format!("attore-{:02}", q % ACTORS);
        let t = Instant::now();
        let mut after: Option<u64> = None;
        loop {
            let mut params = json!({"vault":VAULT,"kind":"elemento","limit":100,
                "where":{"all":[{"field":"esecutore","equals":actor},
                    {"not":{"field":"stato","equals":"chiuso"}}]}});
            if let Some(a) = after {
                params["after"] = json!(a);
            }
            let page = client.call("corpus_select", params)?;
            let entities = page["entities"].as_array().ok_or("entities")?;
            rows += entities.len();
            if q == 0 {
                uids.extend(entities.iter().filter_map(|e| e["uid"].as_u64()));
            }
            match page["next_after"].as_u64() {
                Some(next) if !entities.is_empty() => after = Some(next),
                _ => break,
            }
        }
        times.push(t.elapsed());
    }
    println!(
        "my tasks (corpus_select, all pages): {}, {:.0} rows per question",
        Stats::of(&mut times),
        rows as f64 / 100.0
    );

    // 3. A 3-hop traversal from elements of the first answer.
    let mut times = Vec::new();
    let (mut rows, mut cut) = (0usize, 0usize);
    if uids.is_empty() {
        return Err("my tasks gave no entity UID".into());
    }
    for q in 0..100 {
        let uid = uids[(q * 7) % uids.len()];
        let t = Instant::now();
        let reply = client.call(
            "corpus_traverse",
            json!({"vault":VAULT,"uid":uid,"hops":3,"direction":"Forward"}),
        )?;
        times.push(t.elapsed());
        rows += reply["relations"].as_array().map_or(0, Vec::len);
        cut += usize::from(reply["truncated"] == true);
    }
    println!(
        "traverse 3 hops: {}, {:.0} rows per question, truncated {cut}/100",
        Stats::of(&mut times),
        rows as f64 / 100.0
    );

    // 4. 100 gestures in a row, each read from graph first as plan does.
    let mut times = Vec::new();
    let mut calls = 0u64;
    for q in 0..100 {
        let element = &model.elements[(q * 37) % model.elements.len()];
        let t = Instant::now();
        let outcome =
            gesture_with_retries(&mut client, &model, Work::Move(element), Counter::Document)?;
        times.push(t.elapsed());
        calls += outcome.calls;
    }
    println!(
        "100 moves in a row (reads + corpus_transaction): {}, {:.0} calls per gesture",
        Stats::of(&mut times),
        calls as f64 / 100.0
    );

    // 5 and 6. Concurrent creations.
    let model = Arc::new(model);
    for (name, spread) in [
        ("5 same parent", Spread::SameParent),
        ("6a other parents, same project", Spread::SameProject),
        ("6b other projects", Spread::OtherProjects),
    ] {
        for counter in [Counter::Document, Counter::Sequence] {
            for clients in [1usize, 4, 8] {
                let report = concurrent(&address, &model, spread, counter, clients, 25)?;
                println!("{name} {counter:?} clients {clients}: {report}");
            }
        }
    }
    println!(
        "vault at the end {} bytes",
        folder_bytes(&root.join("vault-compiti"))
    );
    drop(server);
    println!("G6 done");
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Counter {
    /// `plan/contatore/storia` rewritten by every gesture (a).
    Document,
    /// The step number from a graph sequence: one numbered document, no counter (b).
    Sequence,
}

#[derive(Clone, Copy)]
enum Spread {
    SameParent,
    SameProject,
    OtherProjects,
}

enum Work<'a> {
    Move(&'a Element),
    Create {
        project: usize,
        parent: usize,
        id: String,
    },
}

struct Element {
    id: String,
    project: usize,
    index: usize,
    parent: Option<usize>,
    actor: usize,
}

struct Model {
    elements: Vec<Element>,
    per_project: usize,
    stories: usize,
    gesture: AtomicU64,
}

impl Model {
    fn new(elements: usize) -> Self {
        let per_project = elements / PROJECTS;
        let stories = (per_project / 10).max(1);
        let mut list = Vec::new();
        for p in 0..PROJECTS {
            for i in 0..per_project {
                list.push(Element {
                    id: format!("E-{p}-{i}"),
                    project: p,
                    index: i,
                    parent: (i >= stories).then_some(i % stories),
                    actor: (p * 3 + i) % ACTORS,
                });
            }
        }
        Self {
            elements: list,
            per_project,
            stories,
            gesture: AtomicU64::new(0),
        }
    }

    fn next(&self) -> u64 {
        self.gesture.fetch_add(1, Ordering::Relaxed)
    }

    fn project_setup(&self, p: usize) -> Vec<Op> {
        let mut ops = vec![
            Op::plain(document(
                &format!("plan/progetto/PRG-{p}"),
                &format!("progetto {p}"),
                "{}".into(),
                vec![],
                None,
            )),
            Op::plain(document(
                &format!("plan/indice/partecipazioni/PRG-{p}"),
                "partecipazioni",
                (0..PARTICIPATIONS)
                    .map(|k| format!("PAR-{p}-{k}"))
                    .collect::<Vec<_>>()
                    .join(","),
                vec![],
                None,
            )),
        ];
        for k in 0..PARTICIPATIONS {
            ops.push(Op::plain(document(
                &format!("plan/partecipazione/PAR-{p}-{k}"),
                "partecipazione",
                format!(
                    "{{\"attore\":\"attore-{:02}\",\"ruolo\":\"esecutore\"}}",
                    (p * 3 + k) % ACTORS
                ),
                vec![],
                None,
            )));
        }
        ops
    }

    /// The documents a gesture writes and the ones it guards: version 1 creates the element
    /// (elemento.crea), the next ones move it (elemento.sposta).
    fn gesture(
        &self,
        e: &Element,
        version: usize,
        versions: &impl Versions,
        counter: Counter,
    ) -> (Vec<Op>, Vec<String>) {
        let n = self.next();
        let p = e.project;
        let state = STATES[(version + e.index) % STATES.len()];
        let mut ops = vec![Op::plain(self.element(e, version, state, n))];
        let mut guards = vec![
            format!("plan/progetto/PRG-{p}"),
            format!("plan/indice/partecipazioni/PRG-{p}"),
            format!("plan/fermi/{}", e.id),
            format!("plan/dipendenze/{}", e.id),
            format!("plan/indice/waits/{}", e.id),
            format!("plan/indice/regole/PRG-{p}"),
        ];
        guards.extend((0..PARTICIPATIONS).map(|k| format!("plan/partecipazione/PAR-{p}-{k}")));
        let story = versions
            .text(&format!("plan/storia/{}", e.id))
            .unwrap_or_default();
        ops.push(Op::plain(document(
            &format!("plan/storia/{}", e.id),
            "storia",
            format!("{story}[{n},{state}]"),
            vec![],
            None,
        )));
        if version == 1 {
            if let Some(parent) = e.parent {
                let key = format!("plan/figlie/E-{p}-{parent}");
                let list = versions.text(&key).unwrap_or_default();
                ops.push(Op::plain(document(
                    &key,
                    "figlie",
                    format!("{list}{},", e.id),
                    vec![],
                    None,
                )));
            }
            ops.push(Op::plain(document(
                &format!("plan/ordini/PRG-{p}"),
                "ordini",
                format!("{n}"),
                vec![],
                None,
            )));
        } else if let (2, Some(parent)) = (version, e.parent) {
            // "iniziare" also reads the parent.
            guards.push(format!("plan/elemento/E-{p}-{parent}"));
        }
        ops.extend(self.tail(n, counter, versions));
        (ops, guards)
    }

    fn create(
        &self,
        project: usize,
        parent: usize,
        id: &str,
        versions: &impl Versions,
        counter: Counter,
    ) -> (Vec<Op>, Vec<String>) {
        let e = Element {
            id: id.to_owned(),
            project,
            index: self.per_project + parent,
            parent: Some(parent),
            actor: parent % ACTORS,
        };
        self.gesture(&e, 1, versions, counter)
    }

    fn tail(&self, n: u64, counter: Counter, versions: &impl Versions) -> Vec<Op> {
        let mut ops = vec![
            Op::plain(document(
                &format!("plan/operazione/g6/{n}"),
                "esito",
                "{\"esito\":\"Fatto\"}".into(),
                vec![],
                None,
            )),
            Op::numbered(
                document(
                    "plan/fatto/{n}",
                    "fatto {n}",
                    format!("{{\"gesto\":{n}}}"),
                    vec![],
                    None,
                ),
                "plan/fatti",
            ),
            Op::numbered(
                document(
                    "plan/registro/{n}",
                    "riga {n}",
                    format!("{{\"gesto\":{n}}}"),
                    vec![],
                    None,
                ),
                "plan/registro",
            ),
        ];
        match counter {
            Counter::Document => {
                let now: u64 = versions
                    .text("plan/contatore/storia")
                    .and_then(|t| t.parse().ok())
                    .unwrap_or(0);
                ops.push(Op::plain(document(
                    "plan/contatore/storia",
                    "contatore",
                    format!("{}", now + 1),
                    vec![],
                    None,
                )));
            }
            Counter::Sequence => ops.push(Op::numbered(
                document(
                    "plan/passo/{n}",
                    "passo {n}",
                    format!("{{\"gesto\":{n}}}"),
                    vec![],
                    None,
                ),
                "plan/passi",
            )),
        }
        ops
    }

    fn element(&self, e: &Element, version: usize, state: &str, n: u64) -> Value {
        let p = e.project;
        let entity = |name: String| json!({"kind":"elemento","name":name});
        let mut claims = vec![
            (
                entity(e.id.clone()),
                "in_progetto",
                json!({"kind":"progetto","name":format!("PRG-{p}")}),
            ),
            (
                entity(e.id.clone()),
                "affidato_a",
                json!({"kind":"attore","name":format!("attore-{:02}", e.actor)}),
            ),
            (
                entity(e.id.clone()),
                "figlio_di",
                match e.parent {
                    Some(parent) => entity(format!("E-{p}-{parent}")),
                    None => json!({"kind":"progetto","name":format!("PRG-{p}")}),
                },
            ),
        ];
        let mut targets = Vec::new();
        for k in 0..5 {
            let mut t = (e.index + 1 + k * 7 + version) % self.per_project;
            while t == e.index || targets.contains(&t) {
                t = (t + 1) % self.per_project;
            }
            targets.push(t);
            claims.push((
                entity(e.id.clone()),
                "dipende_da",
                entity(format!("E-{p}-{t}")),
            ));
        }
        let fields = json!({
            "tipo": if e.index < self.stories { "storia" } else { "task" },
            "stato": state,
            "progetto": format!("PRG-{p}"),
            "esecutore": format!("attore-{:02}", e.actor),
            "padre": e.parent.map(|parent| format!("E-{p}-{parent}")),
            "ultimo_passo": format!("2026-12-12T10:{:02}:00Z", n % 60),
            "ultimo_gesto": if version == 1 { "creare" } else { "spostare" },
            "ultimo_attore": format!("attore-{:02}", e.actor),
            "dipende_da": serde_json::to_string(&targets.iter().map(|t| format!("E-{p}-{t}")).collect::<Vec<_>>()).unwrap_or_default(),
        });
        let original = json!({"id":e.id,"versione":version,"stato":state,"gesto":n,
            "titolo":format!("elemento {} del progetto {p}", e.id)})
        .to_string();
        document(
            &format!("plan/elemento/{}", e.id),
            &format!("elemento {}", e.id),
            original,
            claims,
            Some((entity(e.id.clone()), fields)),
        )
    }
}

fn document(
    key: &str,
    title: &str,
    original: String,
    claims: Vec<(Value, &str, Value)>,
    subject: Option<(Value, Value)>,
) -> Value {
    let mut doc = json!({"key":key,"title":title,"ring":"Public","scope":0,
        "original":original.as_bytes(),
        "segments":[{"text":title,"location":{"Lines":{"first":1,"last":1}}}],
        "claims":claims.into_iter().map(|(s, p, o)| json!({"subject":s,"predicate":p,"object":o,"segment":0})).collect::<Vec<_>>()});
    if let Some((entity, fields)) = subject {
        doc["subject"] = entity;
        doc["fields"] = fields;
    }
    doc
}

struct Op {
    document: Value,
    sequence: Option<&'static str>,
}

impl Op {
    fn plain(document: Value) -> Self {
        Self {
            document,
            sequence: None,
        }
    }
    fn numbered(document: Value, sequence: &'static str) -> Self {
        Self {
            document,
            sequence: Some(sequence),
        }
    }
}

/// What a gesture knows of the documents before it writes: version and text.
trait Versions {
    fn version(&self, key: &str) -> Option<u64>;
    fn text(&self, key: &str) -> Option<String>;
}

/// The load keeps versions and texts from its own replies (one client, nobody else writes).
#[derive(Default)]
struct Store {
    docs: HashMap<String, (u64, String)>,
}

impl Versions for Store {
    fn version(&self, key: &str) -> Option<u64> {
        self.docs.get(key).map(|d| d.0)
    }
    fn text(&self, key: &str) -> Option<String> {
        self.docs.get(key).map(|d| d.1.clone())
    }
}

impl Store {
    fn transact(&mut self, client: &mut Client, ops: Vec<Op>, guards: Vec<String>) -> Result<()> {
        let texts: Vec<(String, String)> = ops
            .iter()
            .filter(|op| op.sequence.is_none())
            .map(|op| {
                (
                    op.document["key"].as_str().unwrap_or_default().to_owned(),
                    original_text(&op.document),
                )
            })
            .collect();
        let reply = transaction(client, &ops, &guards, self)?;
        for d in reply["documents"].as_array().ok_or("documents")? {
            let key = d["key"].as_str().unwrap_or_default();
            if let Some((_, text)) = texts.iter().find(|(k, _)| k == key) {
                self.docs.insert(
                    key.to_owned(),
                    (d["document"].as_u64().ok_or("uid")?, text.clone()),
                );
            }
        }
        Ok(())
    }
}

fn original_text(doc: &Value) -> String {
    let bytes: Vec<u8> = doc["original"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|b| b.as_u64())
                .map(|b| b as u8)
                .collect()
        })
        .unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn expected(versions: &impl Versions, key: &str) -> Value {
    versions
        .version(key)
        .map_or(json!("absent"), |uid| json!(uid))
}

fn transaction(
    client: &mut Client,
    ops: &[Op],
    guards: &[String],
    versions: &impl Versions,
) -> std::result::Result<Value, RpcError> {
    let operations: Vec<Value> = ops
        .iter()
        .map(|op| match op.sequence {
            Some(sequence) => json!({"document":op.document,"sequence":sequence}),
            None => {
                let key = op.document["key"].as_str().unwrap_or_default();
                json!({"document":op.document,"expected":expected(versions, key)})
            }
        })
        .collect();
    let guards: Vec<Value> = guards
        .iter()
        .map(|key| json!({"key":key,"expected":expected(versions, key)}))
        .collect();
    client.call(
        "corpus_transaction",
        json!({"vault":VAULT,"operations":operations,"guards":guards}),
    )
}

/// A gesture as plan makes it: read every key (corpus_document, and get_raw_blob for the texts it
/// needs), write everything in one transaction, start again from scratch on a conflict.
struct Read {
    docs: HashMap<String, (Option<u64>, Option<String>)>,
}

impl Versions for Read {
    fn version(&self, key: &str) -> Option<u64> {
        self.docs.get(key).and_then(|d| d.0)
    }
    fn text(&self, key: &str) -> Option<String> {
        self.docs.get(key).and_then(|d| d.1.clone())
    }
}

struct Outcome {
    attempts: usize,
    calls: u64,
}

fn gesture_with_retries(
    client: &mut Client,
    model: &Model,
    work: Work<'_>,
    counter: Counter,
) -> Result<Outcome> {
    let before = client.calls;
    for attempt in 1..=ATTEMPTS {
        // First pass with nothing read, to learn the keys; then read them all and build again.
        let empty = Read {
            docs: HashMap::new(),
        };
        let build = |read: &Read| match &work {
            Work::Move(e) => model.gesture(e, 3, read, counter),
            Work::Create {
                project,
                parent,
                id,
            } => model.create(*project, *parent, id, read, counter),
        };
        let (ops, guards) = build(&empty);
        let mut read = Read {
            docs: HashMap::new(),
        };
        let texts = [
            "plan/storia/",
            "plan/figlie/",
            "plan/contatore/",
            "plan/elemento/",
        ];
        let keys: Vec<String> = ops
            .iter()
            .filter(|op| op.sequence.is_none())
            .filter_map(|op| op.document["key"].as_str().map(str::to_owned))
            .chain(guards.iter().cloned())
            .collect();
        if TOGETHER.load(Ordering::Relaxed) {
            let reply = client.call(
                "corpus_documents",
                json!({"vault":VAULT,"keys":keys,"originals":true}),
            )?;
            for row in reply["documents"].as_array().ok_or("documents")? {
                let key = row["key"].as_str().ok_or("key")?.to_owned();
                let text = row["original_base64"].as_str().map(|b| {
                    use base64::Engine;
                    String::from_utf8_lossy(
                        &base64::engine::general_purpose::STANDARD
                            .decode(b)
                            .unwrap_or_default(),
                    )
                    .into_owned()
                });
                read.docs.insert(key, (row["document"].as_u64(), text));
            }
        }
        for key in keys
            .into_iter()
            .filter(|_| !TOGETHER.load(Ordering::Relaxed))
        {
            let reply = client.call("corpus_document", json!({"vault":VAULT,"key":key}))?;
            let uid = reply["document"].as_u64();
            let text = match uid {
                Some(uid) if texts.iter().any(|t| key.starts_with(t)) => {
                    let blob = client.call("get_raw_blob", json!({"vault":VAULT,"uid":uid}))?;
                    Some(
                        String::from_utf8_lossy(
                            &blob["bytes"]
                                .as_array()
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|b| b.as_u64())
                                        .map(|b| b as u8)
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default(),
                        )
                        .into_owned(),
                    )
                }
                _ => None,
            };
            read.docs.insert(key, (uid, text));
        }
        let (ops, guards) = build(&read);
        match transaction(client, &ops, &guards, &read) {
            Ok(_) => {
                return Ok(Outcome {
                    attempts: attempt,
                    calls: client.calls - before,
                });
            }
            Err(RpcError::Conflict) => continue,
            Err(RpcError::Other(e)) => return Err(e.into()),
        }
    }
    Ok(Outcome {
        attempts: ATTEMPTS + 1,
        calls: client.calls - before,
    })
}

fn concurrent(
    address: &str,
    model: &Arc<Model>,
    spread: Spread,
    counter: Counter,
    clients: usize,
    each: usize,
) -> Result<String> {
    static RUN: AtomicU64 = AtomicU64::new(0);
    let run = RUN.fetch_add(1, Ordering::Relaxed);
    let started = Instant::now();
    let handles: Vec<_> = (0..clients)
        .map(|c| {
            let model = Arc::clone(model);
            let address = address.to_owned();
            std::thread::spawn(move || -> Result<Vec<(Duration, usize)>> {
                let mut client = Client::new(&address);
                let mut out = Vec::new();
                for g in 0..each {
                    let (project, parent) = match spread {
                        Spread::SameParent => (0, 0),
                        Spread::SameProject => (0, c % model.stories),
                        Spread::OtherProjects => (c % PROJECTS, 0),
                    };
                    let id = format!("N-{run}-{c}-{g}");
                    let t = Instant::now();
                    let o = gesture_with_retries(
                        &mut client,
                        &model,
                        Work::Create {
                            project,
                            parent,
                            id,
                        },
                        counter,
                    )?;
                    out.push((t.elapsed(), o.attempts));
                }
                Ok(out)
            })
        })
        .collect();
    let mut all = Vec::new();
    for h in handles {
        all.extend(h.join().map_err(|_| "client thread panicked")??);
    }
    let wall = started.elapsed();
    let gestures = all.len();
    let conflicted = all.iter().filter(|(_, a)| *a > 1).count();
    let retries: usize = all.iter().map(|(_, a)| a.min(&ATTEMPTS) - 1).sum();
    let dropped = all.iter().filter(|(_, a)| *a > ATTEMPTS).count();
    let mut times: Vec<Duration> = all.iter().map(|(t, _)| *t).collect();
    Ok(format!(
        "{gestures} gestures in {:.2} s ({:.1}/s), gesture {}, with a conflict {conflicted} ({:.0}%), retries {retries}, dropped {dropped}",
        wall.as_secs_f64(),
        gestures as f64 / wall.as_secs_f64(),
        Stats::of(&mut times),
        100.0 * conflicted as f64 / gestures as f64
    ))
}

enum RpcError {
    Conflict,
    Other(String),
}

impl From<RpcError> for Box<dyn std::error::Error + Send + Sync> {
    fn from(e: RpcError) -> Self {
        match e {
            RpcError::Conflict => "unexpected conflict".into(),
            RpcError::Other(text) => text.into(),
        }
    }
}

struct Client {
    agent: ureq::Agent,
    url: String,
    calls: u64,
}

impl Client {
    fn new(address: &str) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(120)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            agent,
            url: format!("http://{address}/rpc"),
            calls: 0,
        }
    }

    fn raw(&mut self, method: &str, params: Value) -> std::result::Result<Value, RpcError> {
        self.calls += 1;
        let body =
            json!({"jsonrpc":"2.0","id":self.calls,"method":method,"params":params}).to_string();
        let mut response = self
            .agent
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {TOKEN}"))
            .send(body.as_bytes())
            .map_err(|e| RpcError::Other(format!("{method}: {e}")))?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .with_config()
            .limit(64 << 20)
            .read_to_string()
            .map_err(|e| RpcError::Other(format!("{method}: {e}")))?;
        if status != 200 {
            return Err(RpcError::Other(format!("{method}: HTTP {status} {text}")));
        }
        serde_json::from_str(&text).map_err(|e| RpcError::Other(format!("{method}: {e}")))
    }

    fn call(&mut self, method: &str, params: Value) -> std::result::Result<Value, RpcError> {
        let reply = self.raw(method, params)?;
        if let Some(error) = reply.get("error") {
            if error["code"] == -32010 {
                return Err(RpcError::Conflict);
            }
            return Err(RpcError::Other(format!("{method}: {error}")));
        }
        Ok(reply["result"].clone())
    }
}

struct Server {
    child: Child,
    address: String,
}

impl Server {
    fn start(exe: &Path, config: &Path, port: u16) -> Result<Self> {
        let mut child = Command::new(exe)
            .args([
                "http".as_ref(),
                config.as_os_str(),
                format!("127.0.0.1:{port}").as_ref(),
            ])
            .stderr(Stdio::piped())
            .spawn()?;
        let mut line = String::new();
        BufReader::new(child.stderr.take().ok_or("stderr")?).read_line(&mut line)?;
        if !line.contains("listening on") {
            let _ = child.kill();
            return Err(format!("arco-graphd did not start: {line}").into());
        }
        let address = line.split_whitespace().last().ok_or("address")?.to_owned();
        Ok(Self { child, address })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Stats;

impl Stats {
    fn of(times: &mut [Duration]) -> String {
        if times.is_empty() {
            return "no samples".into();
        }
        times.sort();
        let at =
            |q: f64| times[((times.len() as f64 * q).ceil() as usize).clamp(1, times.len()) - 1];
        format!(
            "p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms (n {})",
            at(0.50).as_secs_f64() * 1e3,
            at(0.95).as_secs_f64() * 1e3,
            times[times.len() - 1].as_secs_f64() * 1e3,
            times.len()
        )
    }
}

fn folder_bytes(path: &Path) -> u64 {
    let mut total = 0;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            match entry.metadata() {
                Ok(m) if m.is_dir() => total += folder_bytes(&entry.path()),
                Ok(m) => total += m.len(),
                Err(_) => {}
            }
        }
    }
    total
}

/// `arco-bench --g10 <arco-graphd> <G6 root> <port> [cache_mb]` (G10): reads a vault that a
/// `--g6` run loaded and closed, so its data are in the tables, as after any restart. It
/// writes `cache_mb` into the root's configuration (or removes it, for the default), starts
/// arco-graphd and measures the first question, "my tasks" (all pages) and point reads of
/// element documents. Nothing is written in the vault. Same refusals as `--g6`.
pub fn reopened(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<()> {
    let exe = PathBuf::from(args.next().ok_or("missing arco-graphd path")?);
    let root = PathBuf::from(args.next().ok_or("missing G6 root")?);
    let port: u16 = args
        .next()
        .ok_or("missing port")?
        .to_str()
        .ok_or("port")?
        .parse()?;
    let cache: Option<u64> = match args.next() {
        Some(v) => Some(v.to_str().ok_or("cache_mb")?.parse()?),
        None => None,
    };
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    if port == 8780 {
        return Err("port 8780 belongs to the working Ken".into());
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let ken = Path::new(&local).join("arco-ken");
        let lower = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
        if lower(&std::path::absolute(&root)?).starts_with(&lower(&ken)) {
            return Err("the root of the working Ken is not a test root".into());
        }
    }
    let config = root.join("arco-graphd.json");
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    let vault = settings["vaults"][VAULT]
        .as_object_mut()
        .ok_or("the root has no compiti vault: run --g6 first")?;
    match cache {
        Some(mb) => vault.insert("cache_mb".into(), json!(mb)),
        None => vault.remove("cache_mb"),
    };
    std::fs::write(&config, serde_json::to_vec(&settings)?)?;
    println!(
        "reopened vault {} with cache_mb {}",
        root.join("vault-compiti").display(),
        cache.map_or("default".into(), |mb| mb.to_string())
    );
    let server = Server::start(&exe, &config, port)?;
    let mut client = Client::new(&server.address);
    let question = |client: &mut Client, actor: usize| -> Result<usize> {
        let mut rows = 0;
        let mut after: Option<u64> = None;
        loop {
            let mut params = json!({"vault":VAULT,"kind":"elemento","limit":100,
                "where":{"all":[{"field":"esecutore","equals":format!("attore-{actor:02}")},
                    {"not":{"field":"stato","equals":"chiuso"}}]}});
            if let Some(a) = after {
                params["after"] = json!(a);
            }
            let page = client.call("corpus_select", params)?;
            rows += page["entities"].as_array().ok_or("entities")?.len();
            match page["next_after"].as_u64() {
                Some(next) => after = Some(next),
                None => return Ok(rows),
            }
        }
    };
    let t = Instant::now();
    let rows = question(&mut client, 0)?;
    println!(
        "first question after the start: {:.2} ms, {rows} rows",
        t.elapsed().as_secs_f64() * 1e3
    );
    let mut times = Vec::new();
    let mut rows = 0;
    for q in 0..40 {
        let t = Instant::now();
        rows += question(&mut client, q % ACTORS)?;
        times.push(t.elapsed());
    }
    println!(
        "my tasks (corpus_select, all pages): {}, {:.0} rows per question",
        Stats::of(&mut times),
        rows as f64 / 40.0
    );
    // Point reads: one element document of each project and position, in a spread order.
    let mut times = Vec::new();
    let mut found = 0;
    for i in 0..200usize {
        let key = format!("plan/elemento/E-{}-{}", i % PROJECTS, (i * 37) % 400);
        let t = Instant::now();
        let reply = client.call("corpus_document", json!({"vault":VAULT,"key":key}))?;
        times.push(t.elapsed());
        found += usize::from(reply["document"].is_u64());
    }
    println!(
        "point reads (corpus_document): {}, {found} of 200 found",
        Stats::of(&mut times)
    );
    Ok(())
}
