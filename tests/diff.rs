#![cfg(feature = "python-oracle")]

use cram::diff::unified_diff;
use std::io::Write;
use std::process::{Command, Stdio};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn matches_python_diff_and_alignment() {
    let mut cases: Vec<(Vec<u8>, Vec<u8>)> = vec![
        (b"".to_vec(), b"".to_vec()),
        (
            b"  $ echo hi\n  hi\n".to_vec(),
            b"  $ echo hi\n  hi\n".to_vec(),
        ),
        (b"a\n? (glob)\nz\n".to_vec(), b"a\nb\nz\n".to_vec()),
        (b"a\n\\d (re)\nz\n".to_vec(), b"extra\na\n1\nz\n".to_vec()),
        (b"a\nb\nc\n".to_vec(), b"a\nx\nc\n".to_vec()),
        (b"a\n".to_vec(), b"".to_vec()),
        (b"".to_vec(), b"a\n".to_vec()),
    ];
    let alphabet: [&[u8]; 5] = [b"a\n", b"b\n", b"c\n", b". (re)\n", b"? (glob)\n"];
    let mut seed = 42u32;
    for _ in 0..200 {
        let mut pair = (Vec::new(), Vec::new());
        for side in [&mut pair.0, &mut pair.1] {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            for _ in 0..(seed % 14) {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                side.extend_from_slice(alphabet[(seed as usize) % alphabet.len()]);
            }
        }
        cases.push(pair);
    }
    let mut long = b"repeated\n".repeat(240);
    let long_actual = long.clone();
    long.splice(100..100, b"extra\n".iter().copied());
    cases.push((long, long_actual));
    let script = r#"
import sys
from cram._diff import unified_diff, esc, glob, regex
for line in sys.stdin.buffer:
    a, b = (bytes.fromhex(s.decode()) if s != b"-" else b"" for s in line.split())
    diff = unified_diff(a.splitlines(True), b.splitlines(True), b'case.t', b'case.t.err', matchers=[esc, glob, regex])
    print(b''.join(diff).hex())
"#;
    let mut child = Command::new("python3")
        .args(["-c", script])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let input = cases
        .iter()
        .map(|(a, b)| {
            let encode = |v: &[u8]| {
                if v.is_empty() {
                    "-".to_string()
                } else {
                    hex(v)
                }
            };
            format!("{} {}\n", encode(a), encode(b))
        })
        .collect::<String>();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    assert!(output.status.success());
    let oracle = String::from_utf8(output.stdout).unwrap();
    let results: Vec<_> = oracle.lines().collect();
    assert_eq!(results.len(), cases.len());
    for ((a, b), expected) in cases.iter().zip(results) {
        let actual = unified_diff(a, b, b"case.t", b"case.t.err");
        assert_eq!(
            hex(&actual),
            expected,
            "expected input: {a:?}; actual input: {b:?}"
        );
    }
}

#[test]
fn runs_and_diffs_existing_failure_fixture() {
    use cram::execution::{run, Shell};
    use std::path::Path;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let input = std::fs::read(root.join("examples/fail.t")).unwrap();
    let shell = Shell {
        executable: Path::new("/bin/sh"),
        args: &[],
        cwd: root,
        env: &[],
    };
    let result = run(&input, 2, &shell).unwrap();
    let actual = unified_diff(
        &result.reference,
        &result.actual.unwrap(),
        b"examples/fail.t",
        b"examples/fail.t.err",
    );
    let script = "import sys; from cram import test; _, _, d = test(open('examples/fail.t','rb'), testname=b'examples/fail.t'); sys.stdout.buffer.write(b''.join(d))";
    let expected = Command::new("python3")
        .args(["-c", script])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        expected.status.success(),
        "{}",
        String::from_utf8_lossy(&expected.stderr)
    );
    assert!(!actual.is_empty());
    assert_eq!(actual, expected.stdout);
}
