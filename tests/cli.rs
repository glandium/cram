#![cfg(unix)]

use std::process::Command;

#[test]
fn compares_cli_with_python() {
    let output = Command::new("python3")
        .arg("tests/support/compare.py")
        .arg(env!("CARGO_BIN_EXE_cram"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn config_defaults_and_environment_argument_precedence() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("case.t"), b"    $ echo ok\n    ok\n").unwrap();
    fs::write(
        dir.path().join("settings"),
        b"[cram]\nverbose = true\nindent = 2\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env("CRAMRC", "settings")
        .env("CRAM", "--indent=4")
        .args(["--indent=3", "case.t"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"case.t: passed\n# Ran 1 tests, 0 skipped, 0 failed.\n"
    );
}
