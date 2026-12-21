//! CommandLine tests: `--help` lists every form; `--version` prints the package version on stdout and exits
//! without asking for or reading any configuration; extra arguments after it are rejected.
//! `hash-token` prints the blake3 hash of the token read from stdin and rejects extra arguments
//! before touching stdin.

use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

fn graphd(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(args)
        .output()
        .unwrap()
}

/// Waits for `child` to exit, giving up after 30 seconds: a program that reads stdin before
/// checking its arguments would block here while the test keeps the stdin pipe open.
fn wait_or_panic(child: &mut Child, why: &str) -> ExitStatus {
    let start = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return status;
        }
        if start.elapsed() >= Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{why}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Runs `hash-token` with `args`, feeding `token` on stdin. When `keep_stdin_open` is true the
/// write end of stdin stays open after the token is written, so a program that reads stdin first
/// would block until the timeout. Returns (exit status, stdout, stderr).
fn hash_token(args: &[&str], token: &[u8], keep_stdin_open: bool) -> (ExitStatus, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !token.is_empty() {
        child.stdin.as_mut().unwrap().write_all(token).unwrap();
    }
    if !keep_stdin_open {
        drop(child.stdin.take());
    }
    let status = wait_or_panic(
        &mut child,
        "hash-token waited for stdin instead of rejecting its arguments",
    );
    let mut stdout = Vec::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut stdout)
        .unwrap();
    let mut stderr = Vec::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_end(&mut stderr)
        .unwrap();
    (
        status,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

// blake3 of 32 bytes «a», the token the tests below feed on stdin.
const TOKEN: &[u8] = b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TOKEN_HASH: &str = "fc1edcfa1065bc3a170fa5cda85c1cd6a3b7e73b3215e7a705c96e387910878f";

#[test]
fn version_prints_the_package_version_and_exits_without_configuration() {
    let out = graphd(&["--version"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout,
        format!("arco-graphd {}\n", env!("CARGO_PKG_VERSION")),
        "stdout must be exactly one line with the package version"
    );
}

#[test]
fn version_rejects_arguments_after_it() {
    let out = graphd(&["--version", "extra"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("unexpected arguments"),
        "stderr must contain «unexpected arguments», got: {stderr}"
    );
}

#[test]
fn help_prints_one_line_per_form_and_exits_without_configuration() {
    let out = graphd(&["--help"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "arco-graphd --version\n\
         arco-graphd --help\n\
         arco-graphd hash-token\n\
         arco-graphd cli CONFIG SESSION COMMAND [ARGS...]\n\
         arco-graphd stdio CONFIG SESSION\n\
         arco-graphd http CONFIG ADDRESS\n\
         arco-graphd https CONFIG\n"
    );
}

#[test]
fn help_rejects_arguments_after_it() {
    let out = graphd(&["--help", "extra"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("unexpected arguments"),
        "stderr must contain «unexpected arguments», got: {stderr}"
    );
}

#[test]
fn an_unknown_command_is_named_with_or_without_arguments() {
    for args in [&["pippo"][..], &["pippo", "config.json", "session"][..]] {
        let out = graphd(args);
        assert!(!out.status.success());
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(
            stderr.contains("unknown command: pippo"),
            "stderr must name the command, got: {stderr}"
        );
    }
}

#[test]
fn known_commands_still_ask_for_the_configuration() {
    for command in ["cli", "stdio", "http", "https"] {
        let out = graphd(&[command]);
        assert!(!out.status.success());
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(
            stderr.contains("missing configuration path"),
            "{command}: {stderr}"
        );
    }
}

#[test]
fn hash_token_rejects_extra_arguments_without_waiting_for_stdin() {
    let (status, stdout, stderr) = hash_token(&["hash-token", "extra"], TOKEN, true);
    assert!(
        !status.success(),
        "hash-token must not exit with 0 when it has extra arguments"
    );
    assert!(
        stderr.contains("unexpected arguments"),
        "stderr must contain «unexpected arguments», got: {stderr}"
    );
    assert!(
        !stdout.contains(TOKEN_HASH),
        "stdout must not contain the hash, got: {stdout}"
    );
}

#[test]
fn hash_token_rejects_more_than_one_extra_argument() {
    let (status, stdout, stderr) = hash_token(&["hash-token", "extra", "more"], TOKEN, true);
    assert!(
        !status.success(),
        "hash-token must not exit with 0 when it has extra arguments"
    );
    assert!(
        stderr.contains("unexpected arguments"),
        "stderr must contain «unexpected arguments», got: {stderr}"
    );
    assert!(
        !stdout.contains(TOKEN_HASH),
        "stdout must not contain the hash, got: {stdout}"
    );
}

#[test]
fn hash_token_rejects_extra_arguments_even_with_empty_stdin() {
    let (status, stdout, stderr) = hash_token(&["hash-token", "extra"], b"", false);
    assert!(!status.success());
    assert!(
        stderr.contains("unexpected arguments"),
        "stderr must contain «unexpected arguments», not the length error, got: {stderr}"
    );
    assert!(
        !stderr.contains("token must contain"),
        "the length error must not appear when the arguments are rejected, got: {stderr}"
    );
    assert!(
        !stdout.contains(TOKEN_HASH),
        "stdout must not contain the hash, got: {stdout}"
    );
}

#[test]
fn hash_token_without_arguments_prints_the_same_hash_even_with_crlf() {
    let mut token = TOKEN.to_vec();
    token.extend_from_slice(b"\r\n");
    let (status, stdout, stderr) = hash_token(&["hash-token"], &token, false);
    assert!(status.success(), "stderr: {stderr}");
    assert_eq!(
        stdout,
        format!("{TOKEN_HASH}\n"),
        "stdout must be exactly the hash of the token, without the CRLF"
    );
}

#[test]
fn hash_token_rejects_tokens_outside_the_length_limits() {
    for token in [vec![b'x'; 31], vec![b'x'; 1025]] {
        let (status, stdout, stderr) = hash_token(&["hash-token"], &token, false);
        assert!(
            !status.success(),
            "a token of {} bytes must be rejected",
            token.len()
        );
        assert!(
            !stdout.contains(TOKEN_HASH),
            "stdout must not contain the hash, got: {stdout}"
        );
        assert!(
            stderr.contains("token must contain"),
            "stderr must name the length problem, got: {stderr}"
        );
    }
}

#[test]
fn a_configuration_that_does_not_open_is_named_next_to_the_system_error() {
    let out = graphd(&["stdio", "non-esiste.json", "session"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("Cannot open configuration: non-esiste.json"),
        "stderr must name the file, got: {stderr}"
    );
    assert!(
        stderr.contains("(os error "),
        "stderr must keep the system error, got: {stderr}"
    );
}
