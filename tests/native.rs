//! Focused compatibility checks that do not require the Python implementation.

use cram::{diff::unified_diff, matching::matches};

#[test]
fn output_annotations_match_bytes_and_literals() {
    for (expected, actual) in [
        (&b"  [a-z]+\\d (re)\n"[..], &b"  abc3\n"[..]),
        (b"  \\* \\\\ fo?* (glob)\n", b"  * \\ foobar\n"),
        (b"  \\377 (esc)\n", b"  \\xff (esc)\n"),
        (b"  123 (re)\n", b"  123 (re)\n"),
    ] {
        assert!(
            matches(expected, actual),
            "{expected:?} should match {actual:?}"
        );
    }
    assert!(!matches(b"  +++ (re)\n", b"  abc\n"));
    assert!(!matches(b"  a?b (glob)\n", b"  ab\n"));
}

#[test]
fn unified_diff_preserves_annotations_and_reports_changes() {
    assert!(unified_diff(b"a\n? (glob)\nz\n", b"a\nb\nz\n", b"test", b"test.err").is_empty());
    assert_eq!(
        unified_diff(b"a\nb\nc\n", b"a\nx\nc\n", b"test", b"test.err"),
        b"--- test\n+++ test.err\n@@ -1,3 +1,3 @@\n a\n-b\n+x\n c\n"
    );
}
