use cram::matching::matches;

#[test]
fn matches_expected_output_annotations() {
    let cases: &[(&[u8], &[u8], bool)] = &[
        (b"  literal\n", b"  literal\n", true),
        (b"  123 (re)\n", b"  123 (re)\n", true),
        (b"  [a-z]+\\d (re)\n", b"  abc3\n", true),
        (b"  [a-z]+ (re)\n", b"  abc3\n", false),
        (b"  +++ (re)\n", b"  abc\n", false),
        (b"  \\* \\\\ fo?* (glob)\n", b"  * \\ foobar\n", true),
        (b"  a*b (glob)\n", b"  axxb\n", true),
        (b"  a?b (glob)\n", b"  ab\n", false),
        (b"  \\x68\\x69 (esc)\n", b"  hi\n", true),
        (b"  \\377 (esc)\n", b"  \\xff (esc)\n", true),
        (b"  hi\n", b"  \\x68\\x69 (esc)\n", true),
        (b"  abc (no-eol)\n", b"  abc (no-eol)\n", true),
    ];
    for &(expected, actual, result) in cases {
        assert_eq!(
            matches(expected, actual),
            result,
            "{expected:?} / {actual:?}"
        );
    }
}
