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

#[test]
fn debug_streams_commands_without_changing_transcript() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let input = b"  $ value=hello\n  $ echo $value\n  wrong\n  $ echo error >&2\n  $ false\n";
    fs::write(dir.path().join("case.t"), input).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env_remove("CRAM")
        .env_remove("CRAMRC")
        .args(["--debug", "case.t"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"hello\n");
    assert_eq!(output.stderr, b"error\n");
    assert_eq!(fs::read(dir.path().join("case.t")).unwrap(), input);
    assert!(!dir.path().join("case.t.err").exists());
}

#[test]
fn writes_parseable_xunit_for_skips_and_special_characters() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("failure&.t"),
        b"  $ echo actual\n  expected ]]>\n",
    )
    .unwrap();
    fs::write(dir.path().join("empty.t"), b"").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env_remove("CRAM")
        .env_remove("CRAMRC")
        .args(["-q", "--xunit-file=result.xml", "failure&.t", "empty.t"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let script = r#"import xml.etree.ElementTree as ET
r = ET.parse('result.xml').getroot()
assert (r.attrib['tests'], r.attrib['failures'], r.attrib['skipped']) == ('2', '1', '1')
a, b = r.findall('testcase')
assert a.attrib['name'] == 'failure&.t' and 'expected ]]>' in a.find('failure').text
assert b.find('skipped') is not None
"#;
    let check = Command::new("python3")
        .current_dir(dir.path())
        .args(["-c", script])
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
}

#[test]
fn runs_without_python_on_path() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("case.t"),
        b"  $ echo standalone\n  standalone\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env("PATH", dir.path())
        .env_remove("CRAM")
        .env_remove("CRAMRC")
        .arg("case.t")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b".\n# Ran 1 tests, 0 skipped, 0 failed.\n");
}
