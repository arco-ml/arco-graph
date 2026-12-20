//! CommandLine tests: `--help` lists every form; `--version` prints the package version on stdout and exits
//! without asking for or reading any configuration; extra arguments after it are rejected.

use std::process::{Command, Output};

fn graphd(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arco-graphd"))
        .args(args)
        .output()
        .unwrap()
}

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
