use std::process::{Command, Output};

fn flitbar(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_flitbar")).args(args).output().expect("flitbar starts")
}

#[test]
fn version_matches_the_manifest() {
    let output = flitbar(&["--version"]);
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), concat!("flitbar ", env!("CARGO_PKG_VERSION")));
}

#[test]
fn unknown_options_fail_without_touching_stdout() {
    let output = flitbar(&["--nope"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}
