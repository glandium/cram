//! Byte-oriented output matchers for Cram transcript lines.
//!
//! Regular expressions use Rust syntax, which does not support every feature
//! of Python byte regexes, including lookaround and backreferences.

use regex::bytes::RegexBuilder;

/// Test whether two complete transcript lines match, including annotations.
/// Literal equality takes precedence over interpreting an annotation.
pub fn matches(expected: &[u8], actual: &[u8]) -> bool {
    expected == actual
        || escaped(expected, actual)
        || glob(expected, actual)
        || regex(expected, actual)
}

fn annotated<'a>(line: &'a [u8], annotation: &[u8]) -> Option<&'a [u8]> {
    line.strip_suffix(annotation)
}

fn escaped(expected: &[u8], actual: &[u8]) -> bool {
    let decoded_expected = annotated(expected, b" (esc)\n").and_then(decode_escapes);
    let mut expected_line = decoded_expected.unwrap_or_else(|| expected.to_vec());
    if expected.ends_with(b" (esc)\n") {
        expected_line.push(b'\n');
    }
    if expected_line == actual {
        return true;
    }
    if let Some(decoded) = annotated(actual, b" (esc)\n").and_then(decode_escapes) {
        let mut actual_line = decoded;
        actual_line.push(b'\n');
        return expected_line == actual_line;
    }
    false
}

fn decode_escapes(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] != b'\\' {
            output.push(input[i]);
            i += 1;
            continue;
        }
        i += 1;
        let c = *input.get(i)?;
        i += 1;
        match c {
            b'\\' | b'\'' | b'"' => output.push(c),
            b'a' => output.push(7),
            b'b' => output.push(8),
            b'f' => output.push(12),
            b'n' => output.push(b'\n'),
            b'r' => output.push(b'\r'),
            b't' => output.push(b'\t'),
            b'v' => output.push(11),
            b'\n' => (),
            b'x' => {
                let hi = (*input.get(i)? as char).to_digit(16)?;
                let lo = (*input.get(i + 1)? as char).to_digit(16)?;
                output.push((hi * 16 + lo) as u8);
                i += 2;
            }
            b'0'..=b'7' => {
                let mut value = u16::from(c - b'0');
                for _ in 0..2 {
                    match input.get(i) {
                        Some(d @ b'0'..=b'7') => {
                            value = value * 8 + u16::from(*d - b'0');
                            i += 1;
                        }
                        _ => break,
                    }
                }
                output.push(value as u8);
            }
            _ => {
                output.push(b'\\');
                output.push(c);
            }
        }
    }
    Some(output)
}

fn glob(expected: &[u8], actual: &[u8]) -> bool {
    let Some(pattern) = annotated(expected, b" (glob)\n") else {
        return false;
    };
    if actual.is_empty() {
        return false;
    }
    let text = &actual[..actual.len() - 1];
    let mut previous = vec![false; text.len() + 1];
    previous[0] = true;
    let mut i = 0;
    while i < pattern.len() {
        let c = pattern[i];
        i += 1;
        let literal = if c == b'\\' && i < pattern.len() && b"*?\\".contains(&pattern[i]) {
            let c = pattern[i];
            i += 1;
            Some(c)
        } else if c == b'*' || c == b'?' {
            None
        } else {
            Some(c)
        };
        let mut next = vec![false; text.len() + 1];
        if c == b'*' && literal.is_none() {
            next[0] = previous[0];
            for j in 1..=text.len() {
                next[j] = previous[j] || next[j - 1];
            }
        } else {
            for j in 1..=text.len() {
                next[j] = previous[j - 1] && literal.is_none_or(|byte| byte == text[j - 1]);
            }
        }
        previous = next;
    }
    previous[text.len()]
}

fn regex(expected: &[u8], actual: &[u8]) -> bool {
    let Some(pattern) = annotated(expected, b" (re)\n") else {
        return false;
    };
    if actual.is_empty() {
        return false;
    }
    // The regex crate accepts UTF-8 patterns, but transcript patterns are bytes.
    // Represent high bytes explicitly so they do not require UTF-8 decoding.
    let mut expression = String::from(r"\A(?:");
    for &b in pattern {
        if b.is_ascii() {
            expression.push(char::from(b));
        } else {
            use std::fmt::Write;
            write!(expression, r"\x{b:02x}").unwrap();
        }
    }
    expression.push_str(r")\z");
    RegexBuilder::new(&expression)
        .unicode(false)
        .build()
        .is_ok_and(|re| re.is_match(&actual[..actual.len() - 1]))
}
