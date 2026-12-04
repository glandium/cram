use cram::diff::unified_diff;

#[path = "support/fixtures.rs"]
mod fixtures;

// Captured from the original implementation, including repetitive inputs that
// exercise sequence alignment and matcher-aware diff generation.
#[test]
fn diff_fixtures() {
    for (index, line) in include_str!("fixtures/diff.txt").lines().enumerate() {
        let fields: Vec<_> = line.split('|').map(fixtures::decode).collect();
        assert_eq!(fields.len(), 3);
        assert_eq!(
            unified_diff(&fields[0], &fields[1], b"case.t", b"case.t.err"),
            fields[2],
            "fixture {index}"
        );
    }
}

#[test]
fn runs_and_diffs_existing_failure_fixture() {
    use cram::execution::{run, Shell};
    use std::path::Path;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let input = std::fs::read(root.join("examples/fail.t")).unwrap();
    let cwd = tempfile::tempdir().unwrap();
    let shell = Shell {
        executable: Path::new("/bin/sh"),
        args: &[],
        cwd: cwd.path(),
        env: &[],
    };
    let result = run(&input, 2, &shell).unwrap();
    let actual = unified_diff(
        &result.reference,
        &result.actual.unwrap(),
        b"examples/fail.t",
        b"examples/fail.t.err",
    );
    assert_eq!(actual, include_bytes!("fixtures/fail.diff"));
}
