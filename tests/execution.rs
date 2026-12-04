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
