//! CommandLine tests: `--version` prints the package version on stdout and exits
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
