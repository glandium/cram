#![cfg(unix)]

use cram::diff::unified_diff;
use cram::execution::{run, Shell};
use std::path::Path;

#[path = "support/fixtures.rs"]
mod fixtures;

// Captured from the original implementation with both sh and Bash. The cases
// cover shell state, skipped tests, escaped output, and generated transcripts.
#[test]
fn transcript_execution_fixtures() {
    let env = [
        ("LANG".into(), "C".into()),
        ("LC_ALL".into(), "C".into()),
        ("LANGUAGE".into(), "C".into()),
        ("TZ".into(), "GMT".into()),
        ("CDPATH".into(), "".into()),
        ("COLUMNS".into(), "80".into()),
        ("GREP_OPTIONS".into(), "".into()),
    ];
    for shell_path in ["/bin/sh", "/bin/bash"] {
        let cwd = tempfile::tempdir().unwrap();
        let shell = Shell {
            executable: Path::new(shell_path),
            args: &[],
            cwd: cwd.path(),
            env: &env,
        };
        for (index, line) in include_str!("fixtures/execution.txt").lines().enumerate() {
            let fields: Vec<_> = line.split('|').collect();
            assert_eq!(fields.len(), 4);
            let input = fixtures::decode(fields[0]);
            let expected_reference = fixtures::decode(fields[1]);
            let expected_actual = (fields[2] != "-").then(|| fixtures::decode(fields[2]));
            let expected_diff = fixtures::decode(fields[3]);
            let outcome = run(&input, 2, &shell).unwrap();
            assert_eq!(
                outcome.reference, expected_reference,
                "{shell_path}, fixture {index}"
            );
            assert_eq!(
                outcome.actual, expected_actual,
                "{shell_path}, fixture {index}"
            );
            let diff = outcome.actual.map_or_else(Vec::new, |actual| {
                unified_diff(&outcome.reference, &actual, b"case.t", b"case.t.err")
            });
            assert_eq!(diff, expected_diff, "{shell_path}, fixture {index}");
        }
    }
}
