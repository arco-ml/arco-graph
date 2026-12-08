//! What Ken needs from v0.3.0: per-call context, scopes registered while running, truncation
//! signals, entity lookup by kind and name, and a clear error for a vault held by another process.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

use super::{call, call_error};

fn config(path: &Path) {
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true,"main_branch_ring":"Operational"}},
        "sessions":{
            "ken":{"vaults":{"m":{"manage":true,"write":true,"all_scopes":true,
                "context":{"max_ring":"Operational","allowed_scopes":[]}}}},
            "lettore":{"vaults":{"m":{}}}
        }
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn note(key: &str, scope: u64, ring: &str, text: &str, claims: Value) -> Value {
    json!({"vault":"m","document":{
        "key": key, "title": key, "ring": ring, "scope": scope,
        "original": text.as_bytes(),
        "segments": [{"text": text, "location": {"Lines": {"first": 1, "last": 1}}}],
        "claims": claims
    }})
}

fn decision(project: &str, name: &str) -> Value {
    json!([{"subject":{"kind":"progetto","name":project},"predicate":"ha_decisione",
            "object":{"kind":"decisione","name":name},"segment":0}])
}

fn keys(hits: &Value) -> Vec<String> {
    let mut keys: Vec<String> = hits
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["key"].as_str().unwrap().to_owned())
        .collect();
    keys.sort();
    keys
}

pub(super) struct Mcp {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Mcp {
    pub(super) fn start(config: &Path, session: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .args(["stdio", config.to_str().unwrap(), session])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut mcp = Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            next: 0,
        };
        mcp.send(json!({"jsonrpc":"2.0","id":0,"method":"initialize",
            "params":{"protocolVersion":"2025-11-25"}}));
        writeln!(
            mcp.input,
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .unwrap();
        mcp
    }

    pub(super) fn send(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut reply = String::new();
        self.output.read_line(&mut reply).unwrap();
        serde_json::from_str(&reply).unwrap()
    }

    /// The tool's JSON result, or its error text.
    pub(super) fn tool(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        self.next += 1;
        let reply = self.send(json!({"jsonrpc":"2.0","id":self.next,"method":"tools/call",
            "params":{"name":name,"arguments":arguments}}));
        let text = reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned();
        if reply["result"]["isError"] == true {
            Err(text)
        } else {
            Ok(serde_json::from_str(&text).unwrap())
        }
    }

    pub(super) fn close(mut self) {
        drop(self.input);
        assert!(self.child.wait().unwrap().success());
    }
}

#[test]
fn a_call_narrows_the_session_and_sees_scopes_registered_while_running() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let mut ken = Mcp::start(&path, "ken");
    ken.tool("vault_mount", json!({"vault":"m"})).unwrap();
    // Two agents created after the process started.
    let a = ken
        .tool("scope_register", json!({"vault":"m","name":"agente-a"}))
        .unwrap()["scope"]
        .as_u64()
        .unwrap();
    let b = ken
        .tool("scope_register", json!({"vault":"m","name":"agente-b"}))
        .unwrap()["scope"]
        .as_u64()
        .unwrap();
    for (key, scope) in [("comune", 0), ("nota-a", a), ("nota-b", b)] {
        ken.tool(
            "corpus_import",
            note(key, scope, "Public", "consegna del modulo", json!([])),
        )
        .unwrap();
    }
    let search = |ken: &mut Mcp, context: Option<Value>| {
        let mut arguments = json!({"vault":"m","query":"consegna"});
        if let Some(context) = context {
            arguments["context"] = context;
        }
        ken.tool("corpus_search", arguments)
    };
    assert_eq!(
        keys(&search(&mut ken, None).unwrap()["hits"]),
        ["comune", "nota-a", "nota-b"]
    );
    let only_a = search(&mut ken, Some(json!({"allowed_scopes":[a]}))).unwrap();
    assert_eq!(keys(&only_a["hits"]), ["comune", "nota-a"]);
    let global = search(&mut ken, Some(json!({"allowed_scopes":[]}))).unwrap();
    assert_eq!(keys(&global["hits"]), ["comune"]);

    // A call can only narrow the session.
    let wider = search(&mut ken, Some(json!({"allowed_scopes":[a, 999]}))).unwrap_err();
    assert!(wider.contains("scope 999 is not allowed"), "{wider}");
    let ring = search(&mut ken, Some(json!({"max_ring":"Secret"}))).unwrap_err();
    assert!(ring.contains("ring exceeds the session"), "{ring}");
    let unknown = search(&mut ken, Some(json!({"scopes":[a]}))).unwrap_err();
    assert!(unknown.contains("unknown field"), "{unknown}");
    // Writes obey the call context too: agent A cannot write into agent B's scope.
    let mut foreign = note("intrusa", b, "Public", "consegna", json!([]));
    foreign["context"] = json!({"allowed_scopes":[a]});
    let refused = ken.tool("corpus_import", foreign).unwrap_err();
    assert!(refused.contains("outside this context"), "{refused}");
    let mut operational = note("riservata", a, "Operational", "consegna", json!([]));
    operational["context"] = json!({"allowed_scopes":[a],"max_ring":"Public"});
    let refused = ken.tool("corpus_import", operational).unwrap_err();
    assert!(refused.contains("outside this context"), "{refused}");
    let status = ken.tool("vault_status", json!({"vault":"m","context":{}}));
    assert!(status.unwrap_err().contains("does not take a call context"));

    // The tool catalog advertises the field.
    let tools = ken.send(json!({"jsonrpc":"2.0","id":99,"method":"tools/list"}));
    let search_tool = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "corpus_search")
        .unwrap()
        .clone();
    assert_eq!(
        search_tool["inputSchema"]["properties"]["context"]["properties"]["max_ring"]["enum"][3],
        "Secret"
    );

    // A second process finds the vault held and is told by whom.
    let held = call_error(
        &path,
        "lettore",
        "corpus_search",
        json!({"vault":"m","query":"consegna"}),
    );
    assert!(
        held.contains(&format!(
            "vault is in use by another process: arco-graphd {} pid {} (service)",
            env!("CARGO_PKG_VERSION"),
            ken.child.id()
        )),
        "{held}"
    );
    ken.close();
    // Once released, the vault opens again, the owner note does not get in the way.
    let reader = call(
        &path,
        "lettore",
        "corpus_search",
        json!({"vault":"m","query":"consegna"}),
    );
    assert_eq!(keys(&reader["hits"]), ["comune"]);
}

#[test]
fn search_relations_and_entity_lookup_say_when_they_cut() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    for i in 1..=3 {
        call(
            &path,
            "ken",
            "corpus_import",
            note(
                &format!("decisioni/{i}"),
                0,
                "Public",
                &format!("decisione {i} del progetto"),
                decision("arco-graph", &format!("D{i}")),
            ),
        );
    }
    call(
        &path,
        "ken",
        "corpus_import",
        note(
            "altro",
            0,
            "Public",
            "decisione di un altro progetto",
            decision("arco-mr", "D9"),
        ),
    );
    let search = |limit: u64| {
        call(
            &path,
            "lettore",
            "corpus_search",
            json!({"vault":"m","query":"decisione","limit":limit}),
        )
    };
    let cut = search(3);
    assert_eq!(
        (cut["hits"].as_array().unwrap().len(), &cut["truncated"]),
        (3, &json!(true))
    );
    let whole = search(4);
    assert_eq!(
        (whole["hits"].as_array().unwrap().len(), &whole["truncated"]),
        (4, &json!(false))
    );
    let relations = |limit: u64| {
        call(
            &path,
            "lettore",
            "corpus_relations",
            json!({"vault":"m","limit":limit}),
        )
    };
    assert_eq!(relations(3)["truncated"], true);
    let all = relations(10);
    assert_eq!(
        (
            all["relations"].as_array().unwrap().len(),
            &all["truncated"]
        ),
        (4, &json!(false))
    );

    let lookup = |arguments: Value| {
        let mut request = json!({"vault":"m","entity":{"kind":"progetto","name":"arco-graph"}});
        for (key, value) in arguments.as_object().unwrap() {
            request[key] = value.clone();
        }
        call(&path, "lettore", "corpus_entity_relations", request)
    };
    let found = lookup(json!({}));
    assert_eq!(found["truncated"], false);
    assert_eq!(found["entities"].as_array().unwrap().len(), 1);
    let objects: Vec<_> = found["relations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["object"]["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(objects, ["D1", "D2", "D3"]);
    assert_eq!(
        found["relations"][0]["sources"][0]["key"], "decisioni/1",
        "{found}"
    );
    let cut = lookup(json!({"limit":2}));
    assert_eq!(
        (
            cut["relations"].as_array().unwrap().len(),
            &cut["truncated"]
        ),
        (2, &json!(true))
    );
    assert_eq!(
        lookup(json!({"predicate":"altro_predicato"}))["relations"],
        json!([])
    );
    // Incoming relations: which project took decision D2.
    let incoming = call(
        &path,
        "lettore",
        "corpus_entity_relations",
        json!({"vault":"m","entity":{"kind":"decisione","name":"D2"},"direction":"Reverse"}),
    );
    assert_eq!(incoming["relations"][0]["subject"]["name"], "arco-graph");
    let missing = call(
        &path,
        "lettore",
        "corpus_entity_relations",
        json!({"vault":"m","entity":{"kind":"progetto","name":"sconosciuto"}}),
    );
    assert_eq!(
        (&missing["entities"], &missing["truncated"]),
        (&json!([]), &json!(false))
    );
    let error = call_error(
        &path,
        "lettore",
        "corpus_entity_relations",
        json!({"vault":"m","entity":{"kind":"progetto","name":"arco-graph"},"limit":1001}),
    );
    assert!(error.contains("between 1 and 1000"), "{error}");
}

#[test]
fn another_agent_scope_stays_hidden_on_an_open_main_branch() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    config(&path);
    let scope = |name: &str| {
        call(
            &path,
            "ken",
            "scope_register",
            json!({"vault":"m","name":name}),
        )["scope"]
            .as_u64()
            .unwrap()
    };
    let (a, b) = (scope("agente-a"), scope("agente-b"));
    let claim = |agent: &str, secret: &str| {
        json!([{"subject":{"kind":"agente","name":agent},"predicate":"ha_nota",
                "object":{"kind":"nota","name":secret},"segment":0}])
    };
    call(
        &path,
        "ken",
        "corpus_import",
        note("nota-a", a, "Public", "promemoria alfa", claim("a", "alfa")),
    );
    let hidden = call(
        &path,
        "ken",
        "corpus_import",
        note(
            "nota-b",
            b,
            "Operational",
            "promemoria segretissimo",
            claim("b", "segretissimo"),
        ),
    )["document"]
        .clone();
    // Agent A's context, given per call to the all-scopes session.
    let as_a = |method: &str, mut arguments: Value| {
        arguments["vault"] = json!("m");
        arguments["context"] = json!({"allowed_scopes":[a],"max_ring":"Public"});
        super::cli_output(&path, "ken", method, arguments)
    };
    let text = |output: std::process::Output| {
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    };
    for (method, arguments) in [
        ("corpus_search", json!({"query":"promemoria"})),
        (
            "corpus_search",
            json!({"query":"segretissimo","include_native":true}),
        ),
        ("corpus_relations", json!({})),
        (
            "corpus_entity_relations",
            json!({"entity":{"kind":"agente","name":"b"}}),
        ),
        (
            "corpus_entity_relations",
            json!({"entity":{"kind":"nota","name":"segretissimo"},"direction":"Both"}),
        ),
        ("graph_get_node", json!({"uid":hidden})),
        ("get_raw_blob", json!({"uid":hidden})),
        (
            "branch_control",
            json!({"action":"diff","branch":0,"revision":0,"against_branch":0}),
        ),
    ] {
        let seen = text(as_a(method, arguments.clone()));
        assert!(
            !seen.contains("segretissimo") && !seen.contains("nota-b"),
            "{method} {arguments}: {seen}"
        );
    }
    let mine = text(as_a("corpus_search", json!({"query":"promemoria"})));
    assert!(mine.contains("nota-a"), "{mine}");

    // An export by a session that cannot see every scope is refused as a whole, so it never
    // carries agent B's notes; the all-scopes session exports everything.
    let pack = folder.path().join("lettore.arcopack");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","main_branch_ring":"Operational"}},
        "sessions":{"lettore":{"vaults":{"m":{"manage":true}}}}
    });
    let reader = folder.path().join("lettore.json");
    std::fs::write(&reader, config.to_string()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args([
            "cli",
            reader.to_str().unwrap(),
            "lettore",
            "export",
            "m",
            "0",
        ])
        .arg(&pack)
        .arg("prova")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let refused = text(output);
    assert!(
        refused.contains("export needs a session that sees every document"),
        "{refused}"
    );
    assert!(!pack.exists());
    let full = folder.path().join("ken.arcopack");
    let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["cli", path.to_str().unwrap(), "ken", "export", "m", "0"])
        .arg(&full)
        .arg("prova")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(output));

    // A session branch for agent A merges its scoped notes into the open main branch.
    let fork = call(
        &path,
        "ken",
        "branch_control",
        json!({"vault":"m","action":"fork","branch":0,"name":"sessione-a","premise":"lavoro di oggi",
               "policy":{"ring":"Public","scopes":[a]}}),
    );
    let branch = fork["branch_id"].as_u64().unwrap();
    let mut session_note = note(
        "sessione-a/1",
        a,
        "Public",
        "promemoria della sessione",
        json!([]),
    );
    session_note["branch"] = json!(branch);
    call(&path, "ken", "corpus_import", session_note);
    call(
        &path,
        "ken",
        "branch_control",
        json!({"vault":"m","action":"merge","branch":branch}),
    );
    let merged = text(as_a("corpus_search", json!({"query":"sessione"})));
    assert!(merged.contains("sessione-a/1"), "{merged}");
}

#[test]
fn without_the_option_the_main_branch_keeps_its_policy() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true}},
        "sessions":{"ken":{"vaults":{"m":{"manage":true,"write":true,"all_scopes":true}}}}
    });
    std::fs::write(&path, config.to_string()).unwrap();
    let a = call(
        &path,
        "ken",
        "scope_register",
        json!({"vault":"m","name":"agente-a"}),
    )["scope"]
        .as_u64()
        .unwrap();
    let error = call_error(
        &path,
        "ken",
        "corpus_import",
        note("nota-a", a, "Public", "promemoria", json!([])),
    );
    assert!(
        error.contains("branch access policy") || error.contains("AclBranchViolation"),
        "{error}"
    );
}
