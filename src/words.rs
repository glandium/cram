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

    #[cfg(feature = "python-oracle")]
    #[test]
    fn agrees_with_python_shlex() {
        use std::process::Command;

        let cases: &[&[u8]] = &[
            b"",
            b" a\tb\n",
            b"'' \"\"",
            b"x#y #tag",
            b"foo'bar baz'",
            b"'\xff'",
            b"\xc3\xb1 \\\xff",
            br#""\$ \` \" \\""#,
            b"a\\\nb",
            b"'unfinished",
            b"unfinished\\",
            b"\"unfinished\\",
        ];
        let hex =
            |bytes: &[u8]| -> String { bytes.iter().map(|byte| format!("{byte:02x}")).collect() };
        let script = r#"import os, shlex, sys
for encoded in sys.argv[1:]:
    try:
        words = shlex.split(os.fsdecode(bytes.fromhex(encoded)))
        print(str(len(words)) + ':' + ','.join(os.fsencode(w).hex() for w in words))
    except ValueError as exc:
        print('error:' + str(exc))
"#;
        let mut inputs: Vec<Vec<u8>> = cases.iter().map(|s| s.to_vec()).collect();
        let alphabet = b"ab #\t\n'\"\\$\xff";
        let mut seed = 7u32;
        for _ in 0..256 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let mut input = Vec::new();
            for _ in 0..seed % 20 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                input.push(alphabet[seed as usize % alphabet.len()]);
            }
            inputs.push(input);
        }
        let mut command = Command::new("python3");
        command.args(["-c", script]);
        for input in &inputs {
            command.arg(hex(input));
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let oracle = String::from_utf8(output.stdout).unwrap();
        for (input, expected) in inputs.iter().zip(oracle.lines()) {
            let actual = match split(OsStr::from_bytes(input)) {
                Ok(words) => format!(
                    "{}:{}",
                    words.len(),
                    words
                        .iter()
                        .map(|w| hex(w.as_bytes()))
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                Err(error) => format!("error:{error}"),
            };
            assert_eq!(actual, expected, "input: {input:?}");
        }
    }
}
