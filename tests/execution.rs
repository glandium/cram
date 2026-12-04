#![cfg(all(unix, feature = "python-oracle"))]

use cram::execution::{run, Shell};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn python_result(input: &[u8], indent: usize) -> (Vec<u8>, Option<Vec<u8>>) {
    let script = r#"
import sys
from cram import test
ref, actual, _ = test(sys.stdin.buffer.read(), indent=int(sys.argv[1]))
ref = b''.join(ref)
actual = None if actual is None else b''.join(actual)
sys.stdout.buffer.write(len(ref).to_bytes(8, 'big') + ref)
sys.stdout.buffer.write(b'\0' if actual is None else b'\1' + actual)
"#;
    let mut child = Command::new("python3")
        .args(["-c", script, &indent.to_string()])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let n = u64::from_be_bytes(output.stdout[..8].try_into().unwrap()) as usize;
    let reference = output.stdout[8..8 + n].to_vec();
    let actual = match output.stdout[8 + n] {
        0 => None,
        1 => Some(output.stdout[9 + n..].to_vec()),
        _ => panic!("invalid oracle output"),
    };
    (reference, actual)
}

#[test]
fn matches_python_reconstruction() {
    let shell = Shell {
        executable: Path::new("/bin/sh"),
        args: &[],
        cwd: Path::new(env!("CARGO_MANIFEST_DIR")),
        env: &[],
    };
    let cases: &[(&[u8], usize)] = &[
        (b"", 2),
        (b"Comments\n\n  $ x=hello\n  $ echo $x\n  hello\n", 2),
        (b"  $ foo() {\n  > echo hello\n  > }\n  $ foo\n  hello\n", 2),
        (b"  $ printf 'abc'\n  $ false\n  $ echo err >&2\n", 2),
        (b"  $ printf '\\377\\t\\r\\n'\n", 2),
        (b"  $ exit 80\n", 2),
        (b"  $ exit 0\n", 2),
        (b"  $ echo one\r\n  one\r\n", 2),
        (b"    $ echo hi\n    hi", 4),
        (b"  $ yes x | head -c 200000\n", 2),
    ];
    for &(input, indent) in cases {
        let outcome = run(input, indent, &shell).unwrap();
        let expected = python_result(input, indent);
        assert_eq!(
            (outcome.reference, outcome.actual),
            expected,
            "input: {input:?}"
        );
    }
}

#[test]
fn generated_transcripts_match_python_end_to_end() {
    use cram::diff::unified_diff;

    let fragments: &[&[u8]] = &[
        b"A comment\n\n",
        b"  $ value=hello\n",
        b"  $ echo \"$value\"\n  hello\n",
        b"  $ printf 'one\\ntwo\\n'\n  one\n  wrong\n",
        b"  $ printf 'abc'\n  abc (no-eol)\n",
        b"  $ printf 'a\\rb\\n'\n",
        b"  $ printf '\\r\\nmid\\rend'\n",
        b"  $ printf '\\377\\t\\n'\n  \\xff\\t (esc)\n",
        b"  $ echo stderr >&2\n  stderr\n",
        b"  $ false\n  [1]\n",
        b"  $ printf 'foo\\n1\\n'\n  foo\n  \\d (re)\n",
        b"  $ f() {\n  > echo function\n  > }\n  $ f\n  function\n",
        b"  $ printf 'glob\\n'\n  g* (glob)\n",
        b"  $ (exit 3)\n  [3]\n",
        b"  $ exit 80\n",
        b"  $ exit 0\n",
    ];
    let mut seed = 91u32;
    let mut cases = Vec::new();
    for index in 0..160 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let mut input = Vec::new();
        for _ in 0..2 + ((seed >> 16) % 8) {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            input.extend_from_slice(fragments[(seed as usize >> 16) % fragments.len()]);
        }
        if index % 7 == 0 {
            input = input
                .iter()
                .flat_map(|&b| {
                    if b == b'\n' {
                        vec![b'\r', b'\n']
                    } else {
                        vec![b]
                    }
                })
                .collect();
        }
        if index % 5 == 0 && input.last() == Some(&b'\n') {
            input.pop();
        }
        cases.push(input);
    }
    let all_bytes: String = (0..=255).map(|byte| format!("\\{byte:03o}")).collect();
    cases.push(format!("  $ printf '{all_bytes}'\n").into_bytes());
    let hex = |bytes: &[u8]| -> String { bytes.iter().map(|byte| format!("{byte:02x}")).collect() };
    let script = r#"import io, sys
from cram import test
for line in sys.stdin.buffer:
    reference, actual, diff = test(io.BytesIO(bytes.fromhex(line.decode())), shell=sys.argv[1], testname=b'case.t')
    reference = b''.join(reference)
    actual = b''.join(actual).hex() if actual is not None else '-'
    print(reference.hex() + '|' + actual + '|' + b''.join(diff).hex())
"#;
    for shell_path in ["/bin/sh", "/bin/bash"] {
        // CRLF input can change a shell redirection into a filename. Keep
        // both implementations away from the checkout when executing it.
        let python_cwd = tempfile::tempdir().unwrap();
        let rust_cwd = tempfile::tempdir().unwrap();
        let mut child = Command::new("python3")
            .args(["-c", script, shell_path])
            .current_dir(python_cwd.path())
            .env("PYTHONPATH", env!("CARGO_MANIFEST_DIR"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = cases
            .iter()
            .map(|case| format!("{}\n", hex(case)))
            .collect::<String>();
        let mut stdin = child.stdin.take().unwrap();
        let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
        let output = child.wait_with_output().unwrap();
        writer.join().unwrap().unwrap();
        assert!(output.status.success());
        let oracle = String::from_utf8(output.stdout).unwrap();
        let results: Vec<_> = oracle.lines().collect();
        assert_eq!(results.len(), cases.len());
        let env = [
            ("LANG".into(), "C".into()),
            ("LC_ALL".into(), "C".into()),
            ("LANGUAGE".into(), "C".into()),
            ("TZ".into(), "GMT".into()),
            ("CDPATH".into(), "".into()),
            ("COLUMNS".into(), "80".into()),
            ("GREP_OPTIONS".into(), "".into()),
        ];
        let shell = Shell {
            executable: Path::new(shell_path),
            args: &[],
            cwd: rust_cwd.path(),
            env: &env,
        };
        for (case, expected) in cases.iter().zip(results) {
            let outcome = run(case, 2, &shell).unwrap();
            let (actual, diff) = match outcome.actual {
                Some(actual) => (
                    hex(&actual),
                    hex(&unified_diff(
                        &outcome.reference,
                        &actual,
                        b"case.t",
                        b"case.t.err",
                    )),
                ),
                None => ("-".to_owned(), String::new()),
            };
            let result = format!("{}|{}|{}", hex(&outcome.reference), actual, diff);
            assert_eq!(
                result,
                expected,
                "shell: {shell_path}, transcript: {}",
                String::from_utf8_lossy(case)
            );
        }
    }
}
