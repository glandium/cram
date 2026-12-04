#![cfg(feature = "python-oracle")]

use cram::matching::matches;
use std::process::Command;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn compares_matchers_with_python() {
    let cases: &[(&[u8], &[u8])] = &[
        (b"  literal\n", b"  literal\n"),
        (b"  123 (re)\n", b"  123 (re)\n"),
        (b"  [a-z]+\\d (re)\n", b"  abc3\n"),
        (b"  [a-z]+ (re)\n", b"  abc3\n"),
        (b"  +++ (re)\n", b"  abc\n"),
        (b"  \\* \\\\ fo?* (glob)\n", b"  * \\ foobar\n"),
        (b"  a*b (glob)\n", b"  axxb\n"),
        (b"  a?b (glob)\n", b"  ab\n"),
        (b"  \\x68\\x69 (esc)\n", b"  hi\n"),
        (b"  \\377 (esc)\n", b"  \\xff (esc)\n"),
        (b"  hi\n", b"  \\x68\\x69 (esc)\n"),
        (b"  abc (no-eol)\n", b"  abc (no-eol)\n"),
    ];
    let script = r#"import sys
from cram._diff import esc, glob, regex
for i in range(1, len(sys.argv), 2):
    a, b = (bytes.fromhex(x) for x in sys.argv[i:i+2])
    print(int(bool(a == b or esc(a,b) or glob(a,b) or regex(a,b))))
"#;
    let mut cmd = Command::new("python3");
    cmd.args(["-c", script])
        .current_dir(env!("CARGO_MANIFEST_DIR"));
    for (expected, actual) in cases {
        cmd.arg(hex(expected)).arg(hex(actual));
    }
    let output = cmd.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let oracle = String::from_utf8(output.stdout).unwrap();
    for ((expected, actual), answer) in cases.iter().zip(oracle.lines()) {
        assert_eq!(
            matches(expected, actual),
            answer == "1",
            "{expected:?} / {actual:?}"
        );
    }
}
