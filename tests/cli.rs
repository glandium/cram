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
