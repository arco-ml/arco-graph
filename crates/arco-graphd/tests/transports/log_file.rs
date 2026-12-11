//! ISS-028 · L4: with `ARCOML_LOG_DIR` the service writes its events as JSON lines with the
//! common fields; without it nothing is written.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const SECRET: &str = "log-test-token-never-written-0123456789abcdef";

fn config(path: &Path) {
    let config = json!({
        "vaults":{"m":{"path":"m","durability":"buffer","create":true}},
        "sessions":{"agente":{
            "token_hash":blake3::hash(SECRET.as_bytes()).to_hex().to_string(),
            "vaults":{"m":{"write":true,"manage":true}}
        }}
    });
    std::fs::write(path, config.to_string()).unwrap();
}

fn lines(root: &Path) -> Vec<Value> {
    let dir = root.join("arco-graph");
    let mut lines = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        assert!(
            name.starts_with("arco-graph-") && name.ends_with(".jsonl") && name.len() == 25,
            "{name}"
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains(SECRET));
        lines.extend(
            text.lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap()),
        );
    }
    lines
}

fn with_code<'a>(lines: &'a [Value], code: &str) -> Vec<&'a Value> {
    lines.iter().filter(|line| line["codice"] == code).collect()
}

#[test]
fn a_stdio_session_logs_start_refusals_requests_and_stop() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("graph.json");
    config(&path);
    let logs = dir.path().join("log");
    let mut child = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["stdio", path.to_str().unwrap(), "agente"])
        .env("ARCOML_LOG_DIR", &logs)
        .env("ARCOML_LOG_LEVEL", "dettaglio")
        .env("ARCOML_AVVIO", "avvio-di-prova")
        .env("ARCOKEN_START", "ricevuta-di-ken")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut send = |request: Value, answered: bool| {
        writeln!(input, "{request}").unwrap();
        input.flush().unwrap();
        if !answered {
            return Value::Null;
        }
        let mut reply = String::new();
        output.read_line(&mut reply).unwrap();
        serde_json::from_str::<Value>(&reply).unwrap()
    };
    send(
        json!({"jsonrpc":"2.0","id":0,"method":"initialize",
        "params":{"protocolVersion":"2025-11-25"}}),
        true,
    );
    let early = send(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}), true);
    assert_eq!(early["error"]["code"], -32002);
    send(
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        false,
    );
    let refused = send(
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
        "params":{"name":"vault_status","arguments":{"vault":"altro","token":SECRET}}}),
        true,
    );
    assert_eq!(refused["result"]["isError"], true);
    send(json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}), true);
    drop(input);
    assert!(child.wait().unwrap().success());

    let lines = lines(&logs);
    for line in &lines {
        for field in [
            "ts",
            "livello",
            "prodotto",
            "versione",
            "componente",
            "messaggio",
        ] {
            assert!(line[field].is_string(), "{field} in {line}");
        }
        assert_eq!(line["prodotto"], "arco-graph");
        assert_eq!(line["versione"], env!("CARGO_PKG_VERSION"));
        assert_eq!(line["avvio"], "avvio-di-prova");
        assert!(line["pid"].is_u64());
        let ts = line["ts"].as_str().unwrap();
        assert!(ts.len() == 24 && ts.ends_with('Z'), "{ts}");
    }
    let start = with_code(&lines, "graph.avvio");
    assert_eq!(start.len(), 1);
    assert_eq!(start[0]["livello"], "info");
    assert_eq!(start[0]["dati"]["comando"], "stdio");
    let stop = with_code(&lines, "graph.arresto");
    assert_eq!(stop.len(), 1);

    let refusals = with_code(&lines, "graph.rifiuto");
    assert_eq!(refusals.len(), 2, "{refusals:?}");
    assert!(refusals.iter().all(|line| line["livello"] == "avviso"));
    assert_eq!(refusals[0]["dati"]["codice_rpc"], "-32002");
    assert_eq!(refusals[0]["messaggio"], "MCP session is not initialized");
    assert_eq!(refusals[1]["dati"]["strumento"], "vault_status");
    assert_eq!(refusals[1]["dati"]["richiesta"], "2");
    assert!(!refusals[1]["messaggio"].as_str().unwrap().is_empty());

    let served = with_code(&lines, "graph.richiesta");
    assert_eq!(
        served.len(),
        3,
        "initialize, the notification and tools/list: {served:?}"
    );
    assert!(served.iter().all(|line| line["livello"] == "dettaglio"));
    assert!(served.iter().all(|line| line["dati"]["durata_ms"].is_u64()));
}

#[test]
fn the_default_level_keeps_only_events_and_a_fatal_error_carries_its_exception() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("log");
    let missing = dir.path().join("manca.json");
    let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args([
            "cli",
            missing.to_str().unwrap(),
            "agente",
            "call",
            "vault_status",
            "{}",
        ])
        .env("ARCOML_LOG_DIR", &logs)
        .env_remove("ARCOML_LOG_LEVEL")
        .env_remove("ARCOML_AVVIO")
        .env("ARCOKEN_START", "ricevuta-di-ken")
        .output()
        .unwrap();
    assert!(!output.status.success());
    // stderr is unchanged for whoever reads it.
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("Error: "));

    let lines = lines(&logs);
    assert_eq!(lines.len(), 2, "{lines:?}");
    // Without ARCOML_AVVIO the start id comes from ARCOKEN_START.
    assert!(lines.iter().all(|line| line["avvio"] == "ricevuta-di-ken"));
    assert_eq!(lines[0]["codice"], "graph.avvio");
    let error = &lines[1];
    assert_eq!(error["codice"], "graph.errore");
    assert_eq!(error["livello"], "errore");
    assert_eq!(error["eccezione"]["tipo"], "arco-graphd");
    assert!(!error["eccezione"]["messaggio"].as_str().unwrap().is_empty());
    assert!(
        error["eccezione"]["stack"]
            .as_str()
            .unwrap()
            .starts_with(error["eccezione"]["messaggio"].as_str().unwrap())
    );
}

#[test]
fn without_the_variable_nothing_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("graph.json");
    config(&path);
    let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args([
            "cli",
            path.to_str().unwrap(),
            "agente",
            "call",
            "vault_status",
            r#"{"vault":"m"}"#,
        ])
        .env_remove("ARCOML_LOG_DIR")
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(output.status.success());
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(
        !names
            .iter()
            .any(|name| name == "arco-graph" || name == "log"),
        "{names:?}"
    );
}

#[test]
fn nothing_the_caller_sends_reaches_a_refusal_in_the_log() {
    const MARK: &str = "ECHOSEGRETO42";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("graph.json");
    config(&path);
    let logs = dir.path().join("log");
    let mut child = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(["stdio", path.to_str().unwrap(), "agente"])
        .env("ARCOML_LOG_DIR", &logs)
        .env("ARCOML_LOG_LEVEL", "dettaglio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    // The handshake first: one reply, for initialize.
    for line in [
        json!({"jsonrpc":"2.0","id":0,"method":"initialize",
            "params":{"protocolVersion":"2025-11-25"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    ] {
        writeln!(input, "{line}").unwrap();
    }
    input.flush().unwrap();
    output.read_line(&mut String::new()).unwrap();
    let mut send = |request: Value| {
        writeln!(input, "{request}").unwrap();
        input.flush().unwrap();
        let mut reply = String::new();
        output.read_line(&mut reply).unwrap();
        reply
    };
    let call = |id: Value, name: &str, arguments: Value| {
        json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":name,"arguments":arguments}})
    };
    // Each reply quotes the marker back to the caller; the log must not.
    let replies = [
        // A value of the wrong type: serde quotes it.
        send(call(
            json!(1),
            "corpus_sequence",
            json!({"vault":"m","sequence":"s","after":MARK}),
        )),
        // An unknown field: serde quotes its name.
        send(call(
            json!(2),
            "scope_register",
            json!({"vault":"m","name":"x",MARK:1}),
        )),
        // An unknown tool, an unknown method, a long string id.
        send(call(json!(3), MARK, json!({"vault":"m"}))),
        send(json!({"jsonrpc":"2.0","id":4,"method":MARK})),
        send(call(
            json!(format!("{MARK}-0123456789abcdef")),
            "vault_status",
            json!({"vault":"altro"}),
        )),
    ];
    drop(input);
    assert!(child.wait().unwrap().success());
    assert!(
        replies[..2].iter().all(|reply| reply.contains(MARK)),
        "{replies:?}"
    );

    let text = std::fs::read_dir(logs.join("arco-graph"))
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect::<String>();
    assert!(!text.contains(MARK), "{text}");
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let refusals = with_code(&lines, "graph.rifiuto");
    assert_eq!(refusals.len(), 5, "{refusals:?}");
    assert_eq!(refusals[0]["messaggio"], "parametri non validi");
    assert_eq!(refusals[0]["dati"]["strumento"], "corpus_sequence");
    assert_eq!(refusals[1]["messaggio"], "parametri non validi");
    assert_eq!(refusals[2]["dati"]["strumento"], "sconosciuto");
    assert_eq!(refusals[3]["dati"]["metodo"], "sconosciuto");
    assert_eq!(refusals[4]["dati"]["richiesta"], "non-scritto");
    assert_eq!(refusals[4]["messaggio"], "vault not authorized");
}

/// The whole log of one run, as text and as lines.
fn log_text(root: &Path) -> (String, Vec<Value>) {
    let text = std::fs::read_dir(root.join("arco-graph"))
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect::<String>();
    let lines = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (text, lines)
}

#[test]
fn https_refusals_are_logged_with_their_status_and_nothing_the_caller_sent() {
    use ureq::tls::{Certificate, RootCerts, TlsConfig};
    const MARK: &str = "ECHOSEGRETO42-wrong-token-0123456789abcdef";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("graph.json");
    let ca = super::test_tls_files(dir.path());
    let settings = json!({
        "federation":{"authority":"software"},
        "https":{"bind":"127.0.0.1:0","host":"127.0.0.1",
                 "certificate":"server.pem","private_key":"server.key"},
        "vaults":{"m":{"path":"m","durability":"buffer","create":true}},
        "sessions":{"agente":{
            "token_hash":blake3::hash(SECRET.as_bytes()).to_hex().to_string(),
            "vaults":{"m":{}}
        }}
    });
    std::fs::write(&path, settings.to_string()).unwrap();
    let logs = dir.path().join("log");
    let mut server = super::Running(
        Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .args(["https", path.to_str().unwrap()])
            .env("ARCOML_LOG_DIR", &logs)
            .env_remove("ARCOML_LOG_LEVEL")
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut startup = String::new();
    BufReader::new(server.0.stderr.take().unwrap())
        .read_line(&mut startup)
        .unwrap();
    assert!(startup.contains("listening on"), "{startup}");
    let address = startup.split_whitespace().last().unwrap().to_owned();

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(6)))
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::new_with_certs(&[Certificate::from_pem(
                    ca.as_bytes(),
                )
                .unwrap()]))
                .unversioned_rustls_crypto_provider(rustls_pure::provider().into())
                .build(),
        )
        .build()
        .into();
    let status = |route: &str, headers: &[(&str, &str)], body: &[u8]| {
        let mut request = agent
            .post(format!("https://{address}{route}"))
            .header("Content-Type", "application/json");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.send(body).unwrap().status().as_u16()
    };
    let rpc =
        json!({"jsonrpc":"2.0","id":1,"method":"vault_status","params":{"vault":"m"}}).to_string();
    let bearer = |token: &str| format!("Bearer {token}");
    let good = bearer(SECRET);
    let wrong = bearer(MARK);
    let oversized = vec![b' '; 2 * 1024 * 1024 + 1];
    let answers = [
        status("/rpc", &[], rpc.as_bytes()),
        status("/rpc", &[("Authorization", &wrong)], rpc.as_bytes()),
        status(
            "/rpc",
            &[("Authorization", &good), ("Origin", "https://example.test")],
            rpc.as_bytes(),
        ),
        status("/altro", &[("Authorization", &good)], rpc.as_bytes()),
        status("/rpc", &[("Authorization", &good)], &oversized),
        status("/rpc", &[("Authorization", &good)], rpc.as_bytes()),
    ];
    assert_eq!(answers, [401, 401, 403, 404, 413, 200]);
    drop(server);

    let (text, lines) = log_text(&logs);
    assert!(!text.contains(MARK) && !text.contains(SECRET), "{text}");
    assert!(
        !text.contains("example.test") && !text.contains("altro"),
        "{text}"
    );
    assert_eq!(with_code(&lines, "graph.ascolto").len(), 1, "{text}");
    let refusals = with_code(&lines, "graph.http-rifiuto");
    assert!(refusals.iter().all(|line| line["livello"] == "avviso"));
    let statuses: Vec<_> = refusals
        .iter()
        .map(|line| line["dati"]["stato"].as_u64().unwrap())
        .collect();
    assert_eq!(statuses, [401, 401, 403, 404, 413], "{text}");
}

// The trigger exists only in debug builds (see `prova-panico` in main.rs).
#[cfg(debug_assertions)]
#[test]
fn a_panic_is_logged_with_its_exception_and_the_process_still_stops() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("log");
    let output = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .arg("prova-panico")
        .env("ARCOML_LOG_DIR", &logs)
        .env_remove("ARCOML_LOG_LEVEL")
        .env("ARCOML_AVVIO", "avvio-panico")
        .env("RUST_BACKTRACE", "0")
        .output()
        .unwrap();
    // The usual panic: exit code 101 and the standard message on stderr.
    assert_eq!(output.status.code(), Some(101));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("panic di prova"), "{stderr}");

    let (text, lines) = log_text(&logs);
    assert_eq!(lines.len(), 2, "{text}");
    assert_eq!(lines[0]["codice"], "graph.avvio");
    let panic = &lines[1];
    assert_eq!(panic["codice"], "graph.panico");
    assert_eq!(panic["livello"], "errore");
    assert_eq!(panic["avvio"], "avvio-panico");
    assert_eq!(panic["eccezione"]["tipo"], "panic");
    assert_eq!(
        panic["eccezione"]["messaggio"],
        "panic di prova (solo nelle build di debug)"
    );
    let stack = panic["eccezione"]["stack"].as_str().unwrap();
    assert!(stack.contains("main.rs:"), "{stack}");
    // The backtrace is taken even when RUST_BACKTRACE asks for none.
    assert!(stack.lines().count() > 1, "{stack}");
}

#[test]
fn connector_failures_are_logged_without_the_query_or_the_tool_words() {
    const MARK: &str = "ECHOSEGRETO42";
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("server.json");
    super::fixture(&config);
    super::call(&config, "staff", "vault_mount", json!({"vault":"alpha"}));
    super::import_note(&config, "note", &format!("passage {MARK}"));
    let logs = dir.path().join("log");
    let ask = || {
        Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
            .args([
                "cli",
                config.to_str().unwrap(),
                "visitor",
                "call",
                "corpus_knowledge_path",
                &json!({"vault":"alpha","query":format!("passage {MARK}")}).to_string(),
            ])
            .env("ARCOML_LOG_DIR", &logs)
            .env_remove("ARCOML_LOG_LEVEL")
            .output()
            .unwrap()
    };
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
    settings["connectors"] = json!({"e5":{"command":"missing/arco-e5"}});
    settings["vaults"]["alpha"]["semantic"] = json!({"connector":"e5"});
    std::fs::write(&config, settings.to_string()).unwrap();
    let mut failed = vec![!ask().status.success()];
    for (args, timeout) in [
        (&["--mode", "old-protocol"][..], 30),
        (&["--mode", "error"][..], 30),
        (&["--mode", "slow"][..], 1),
    ] {
        super::connect_fake(&config, args, timeout);
        failed.push(!ask().status.success());
    }
    super::connect_fake(&config, &[], 30);
    let answered = ask();
    assert!(answered.status.success(), "{answered:?}");
    assert_eq!(failed, [true; 4]);

    let (text, lines) = log_text(&logs);
    assert!(!text.contains(MARK), "{text}");
    assert!(!text.contains("tool detail"), "{text}");
    let errors: Vec<_> = lines
        .iter()
        .filter(|line| {
            line["codice"]
                .as_str()
                .unwrap()
                .starts_with("graph.connettore-")
        })
        .collect();
    let codes: Vec<_> = errors
        .iter()
        .map(|line| line["codice"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        [
            "graph.connettore-avvio",
            "graph.connettore-avvio",
            "graph.connettore-pronto",
            "graph.connettore-ordine",
            "graph.connettore-pronto",
            "graph.connettore-ordine",
            "graph.connettore-pronto",
        ],
        "{text}"
    );
    for line in errors.iter().filter(|line| line["livello"] == "errore") {
        assert_eq!(line["eccezione"]["tipo"], "connector", "{line}");
        assert!(!line["eccezione"]["messaggio"].as_str().unwrap().is_empty());
    }
    assert!(
        errors[0]["eccezione"]["messaggio"]
            .as_str()
            .unwrap()
            .contains("connector program not found")
    );
    assert!(
        errors[5]["eccezione"]["messaggio"]
            .as_str()
            .unwrap()
            .contains("timed out")
    );
    let ready = errors[6];
    assert_eq!(ready["livello"], "info");
    assert_eq!(ready["dati"]["strumento"], "arco-connector-fake");
    assert_eq!(ready["dati"]["dimensioni"], 8);
    // The CLI errors in the log keep the client's fixed words, not the tool's.
    for line in with_code(&lines, "graph.errore") {
        let message = line["eccezione"]["messaggio"].as_str().unwrap();
        assert!(message.contains("semantic encoder"), "{message}");
    }
}
