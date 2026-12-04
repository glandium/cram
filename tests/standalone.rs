//! End-to-end checks with only a Unix shell available on PATH.

#![cfg(unix)]

use std::fs;
use std::process::{Command, Output};

fn cram(dir: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir)
        .env("PATH", dir)
        .env_remove("CRAM")
        .env_remove("CRAMRC")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn executes_and_classifies_tests_without_python() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("pass.t"),
        b"  $ value=hello\n  $ echo $value\n  hello\n",
    )
    .unwrap();
    fs::write(dir.join("skip.t"), b"  $ exit 80\n").unwrap();
    fs::write(dir.join("empty.t"), b"").unwrap();
    fs::write(dir.join("fail.t"), b"  $ printf actual\n  expected\n").unwrap();
    let output = cram(dir, &["-qv", "pass.t", "skip.t", "empty.t", "fail.t"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    assert_eq!(output.stdout, b"pass.t: passed\nskip.t: skipped\nempty.t: empty\nfail.t: failed\n# Ran 4 tests, 2 skipped, 1 failed.\n");
    assert_eq!(
        fs::read(dir.join("fail.t.err")).unwrap(),
        b"  $ printf actual\n  actual (no-eol)\n"
    );
    fs::copy(dir.join("fail.t.err"), dir.join("fail.t")).unwrap();
    let rerun = cram(dir, &["fail.t"]);
    assert!(rerun.status.success());
    assert!(!dir.join("fail.t.err").exists());
}

#[test]
fn processes_configuration_and_escaped_output_without_python() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join(".cramrc"), b"[cram]\nverbose = true\nindent = 4\n").unwrap();
    fs::write(
        dir.join("bytes.t"),
        b"    $ printf '\\377\\t\\n'\n    \\xff\\t (esc)\n",
    )
    .unwrap();
    let output = cram(dir, &["bytes.t"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"bytes.t: passed\n# Ran 1 tests, 0 skipped, 0 failed.\n"
    );
}
