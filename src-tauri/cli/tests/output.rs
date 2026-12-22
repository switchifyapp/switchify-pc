use std::{fs::File, process::Command};

#[test]
fn the_cli_reports_an_unwritable_stdout() {
    let input = File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_switchify"))
        .arg("--version")
        .stdout(input)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    let failure: serde_json::Value = serde_json::from_slice(&result.stderr).unwrap();
    assert_eq!(failure["error"]["code"], "failed");
}

#[test]
fn the_cli_writes_to_a_pipe() {
    let result = Command::new(env!("CARGO_BIN_EXE_switchify"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(result.stdout.starts_with(b"switchify "));
}
