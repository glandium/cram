//! Parse a Cram transcript while preserving its original byte content.

/// A line of a transcript, including its original line ending if present.
#[derive(Debug, PartialEq, Eq)]
pub struct Line<'a> {
    pub bytes: &'a [u8],
    pub kind: LineKind,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LineKind {
    Command,
    Continuation,
    ExpectedOutput,
    Comment,
}

/// Split a transcript on LF and classify each line using Cram's indentation.
///
/// The final unterminated line is preserved. No text encoding is assumed.
pub fn parse(input: &[u8], indent: usize) -> Vec<Line<'_>> {
    let prefix = vec![b' '; indent];
    input
        .split_inclusive(|&byte| byte == b'\n')
        .map(|bytes| {
            let kind = match bytes.strip_prefix(prefix.as_slice()) {
                Some(rest) if rest.starts_with(b"$ ") => LineKind::Command,
                Some(rest) if rest.starts_with(b"> ") => LineKind::Continuation,
                Some(_) => LineKind::ExpectedOutput,
                None => LineKind::Comment,
            };
            Line { bytes, kind }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{parse, LineKind::*};

    #[test]
    fn preserves_bytes_and_classifies_lines() {
        let input = b"Comment\n  $ printf '\\377'\n  > continued\n  \xff\n  trailing";
        let lines = parse(input, 2);
        assert_eq!(
            lines.iter().map(|l| &l.kind).collect::<Vec<_>>(),
            vec![
                &Comment,
                &Command,
                &Continuation,
                &ExpectedOutput,
                &ExpectedOutput
            ]
        );
        assert_eq!(
            lines
                .iter()
                .flat_map(|l| l.bytes.iter().copied())
                .collect::<Vec<_>>(),
            input
        );
    }

    #[test]
    fn custom_indentation_and_empty_input() {
        assert!(parse(b"", 2).is_empty());
        let lines = parse(b"  $ comment\n    $ command\r\n", 4);
        assert_eq!(lines[0].kind, Comment);
        assert_eq!(lines[1].kind, Command);
        assert_eq!(lines[1].bytes, b"    $ command\r\n");
    }
}
