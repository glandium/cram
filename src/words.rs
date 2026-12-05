//! Split shell-style arguments using Python shlex's POSIX rules.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};

/// Unlike a shell, shlex.split has comments disabled and performs no expansion.
/// Work on bytes so paths passed through environment variables retain their
/// original Unix encoding.
pub fn split(input: &OsStr) -> Result<Vec<OsString>, &'static str> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Quote {
        None,
        Single,
        Double,
    }
    let mut quote = Quote::None;
    let mut words = Vec::new();
    let mut word = Vec::new();
    let mut started = false;
    let mut bytes = input.as_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        match (quote, byte) {
            (Quote::None, b' ' | b'\t' | b'\r' | b'\n') => {
                if started {
                    words.push(OsString::from_vec(std::mem::take(&mut word)));
                    started = false;
                }
            }
            (Quote::None, b'\'') => {
                quote = Quote::Single;
                started = true;
            }
            (Quote::None, b'"') => {
                quote = Quote::Double;
                started = true;
            }
            (Quote::Single, b'\'') | (Quote::Double, b'"') => quote = Quote::None,
            (Quote::None, b'\\') => {
                started = true;
                word.push(bytes.next().ok_or("No escaped character")?);
            }
            (Quote::Double, b'\\') => {
                let escaped = bytes.next().ok_or("No escaped character")?;
                if escaped != b'\\' && escaped != b'"' {
                    word.push(b'\\');
                }
                word.push(escaped);
            }
            _ => {
                started = true;
                word.push(byte);
            }
        }
    }
    if quote != Quote::None {
        return Err("No closing quotation");
    }
    if started {
        words.push(OsString::from_vec(word));
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::split;
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    #[test]
    fn preserves_shell_words_and_non_utf8_bytes() {
        let input = OsStr::from_bytes(b"one 'two words' \\\xff \"\\$\" #tag '' a\\\nb");
        let result = split(input).unwrap();
        let actual: Vec<&[u8]> = result.iter().map(|s| s.as_bytes()).collect();
        assert_eq!(
            actual,
            vec![
                &b"one"[..],
                b"two words",
                b"\xff",
                b"\\$",
                b"#tag",
                b"",
                b"a\nb"
            ]
        );
        assert_eq!(split(OsStr::new("'unclosed")), Err("No closing quotation"));
        assert_eq!(split(OsStr::new("a\\")), Err("No escaped character"));
    }

    // Captured from the original argument splitter, including arbitrary Unix bytes.
    #[test]
    fn argument_splitting_fixtures() {
        let hex =
            |bytes: &[u8]| -> String { bytes.iter().map(|byte| format!("{byte:02x}")).collect() };
        for (index, line) in include_str!("../tests/fixtures/words.txt")
            .lines()
            .enumerate()
        {
            let (input, expected) = line.split_once('|').unwrap();
            assert_eq!(input.len() % 2, 0);
            let input: Vec<u8> = input
                .as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                .collect();
            let actual = match split(OsStr::from_bytes(&input)) {
                Ok(words) => format!(
                    "{}:{}",
                    words.len(),
                    words
                        .iter()
                        .map(|word| hex(word.as_bytes()))
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                Err(error) => format!("error:{error}"),
            };
            assert_eq!(actual, expected, "fixture {index}: {input:?}");
        }
    }
}
