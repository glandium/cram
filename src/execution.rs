//! Execute one transcript in a persistent Unix shell and reconstruct its output.

use crate::transcript::{parse, LineKind};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_MARKER: AtomicU64 = AtomicU64::new(0);

/// Shell settings supplied by the caller. Environment variables are inherited;
/// the runner can apply its own environment and working-directory policy here.
#[derive(Debug)]
pub struct Shell<'a> {
    pub executable: &'a Path,
    pub args: &'a [OsString],
    pub cwd: &'a Path,
    pub env: &'a [(OsString, OsString)],
}

/// A skipped test has no reconstructed output, matching Cram's exit-80 rule.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub reference: Vec<u8>,
    pub actual: Option<Vec<u8>>,
}

fn marker() -> String {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "CRAM{time}{}{}",
        std::process::id(),
        NEXT_MARKER.fetch_add(1, Ordering::Relaxed)
    )
}

/// Run a transcript, preserving shell state between commands.
pub fn run(input: &[u8], indent: usize, shell: &Shell<'_>) -> io::Result<Outcome> {
    let marker = marker();
    let lines = parse(input, indent);
    let mut reference = Vec::new();
    let mut after: BTreeMap<isize, Vec<u8>> = BTreeMap::new();
    let mut script = Vec::new();
    let (mut pos, mut prepos) = (-1, -1);
    for (index, line) in lines.iter().enumerate() {
        let mut bytes = line.bytes.to_vec();
        if !bytes.ends_with(b"\n") {
            bytes.push(b'\n');
        }
        reference.extend_from_slice(&bytes);
        match line.kind {
            LineKind::Command => {
                after.entry(pos).or_default().extend_from_slice(&bytes);
                prepos = pos;
                pos = index as isize;
                writeln!(script, "echo {marker} {index} $?")?;
                script.extend_from_slice(&bytes[indent + 2..]);
            }
            LineKind::Continuation => {
                after.entry(prepos).or_default().extend_from_slice(&bytes);
                script.extend_from_slice(&bytes[indent + 2..]);
            }
            LineKind::Comment => after.entry(pos).or_default().extend_from_slice(&bytes),
            LineKind::ExpectedOutput => (),
        }
    }
    writeln!(script, "echo {marker} {} $?", lines.len())?;

    // Both streams must share one pipe to retain their relative ordering.
    let (mut reader, writer) = os_pipe::pipe()?;
    let stderr = writer.try_clone()?;
    let mut command = Command::new(shell.executable);
    command
        .args(shell.args)
        .arg("-")
        .current_dir(shell.cwd)
        .envs(shell.env.iter().cloned())
        .env("TESTSHELL", shell.executable)
        .stdin(Stdio::piped())
        .stdout(Stdio::from(writer))
        .stderr(Stdio::from(stderr));
    // Python resets its ignored SIGPIPE disposition in test processes.
    // signal() is async-signal-safe, and this closure runs after fork.
    unsafe {
        command.pre_exec(|| {
            if libc::signal(libc::SIGPIPE, libc::SIG_DFL) == libc::SIG_ERR {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    drop(command);
    let reader_thread = std::thread::spawn(move || {
        let mut output = Vec::new();
        reader.read_to_end(&mut output).map(|_| output)
    });
    let write_result = child.stdin.take().unwrap().write_all(&script);
    let status = child.wait()?;
    let output = reader_thread
        .join()
        .map_err(|_| io::Error::other("output reader panicked"))??;
    if let Err(err) = write_result {
        if err.kind() != io::ErrorKind::BrokenPipe {
            return Err(err);
        }
    }
    if status.code() == Some(80) {
        return Ok(Outcome {
            reference,
            actual: None,
        });
    }
    let actual = reconstruct(&output, marker.as_bytes(), indent, after)?;
    Ok(Outcome {
        reference,
        actual: Some(actual),
    })
}

/// Execute only transcript commands, inheriting the terminal streams.
pub fn run_debug(input: &[u8], indent: usize, shell: &Shell<'_>) -> io::Result<()> {
    let mut script = Vec::new();
    for line in parse(input, indent) {
        if matches!(line.kind, LineKind::Command | LineKind::Continuation) {
            script.extend_from_slice(&line.bytes[indent + 2..]);
            if !line.bytes.ends_with(b"\n") {
                script.push(b'\n');
            }
        }
    }
    let mut command = Command::new(shell.executable);
    command
        .args(shell.args)
        .arg("-")
        .current_dir(shell.cwd)
        .envs(shell.env.iter().cloned())
        .env("TESTSHELL", shell.executable)
        .stdin(Stdio::piped());
    // Restore the shell's usual handling of broken pipes.
    unsafe {
        command.pre_exec(|| {
            if libc::signal(libc::SIGPIPE, libc::SIG_DFL) == libc::SIG_ERR {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    let written = child.stdin.take().unwrap().write_all(&script);
    child.wait()?;
    if let Err(err) = written {
        if err.kind() != io::ErrorKind::BrokenPipe {
            return Err(err);
        }
    }
    Ok(())
}

fn reconstruct(
    output: &[u8],
    marker: &[u8],
    indent: usize,
    mut after: BTreeMap<isize, Vec<u8>>,
) -> io::Result<Vec<u8>> {
    let mut result = Vec::new();
    let mut pos = -1;
    // The Python runner removes the final byte before splitting captured output.
    let captured = output
        .get(..output.len().saturating_sub(1))
        .unwrap_or_default();
    for line in split_output_lines(captured) {
        let found = line
            .windows(marker.len())
            .position(|window| window == marker);
        let (out, command) = match found {
            Some(offset) => (&line[..offset], Some(&line[offset + marker.len()..])),
            None => (line, None),
        };
        if !out.is_empty() {
            append_output(&mut result, out, indent);
        }
        if let Some(command) = command {
            let fields: Vec<_> = command
                .split(|b| b.is_ascii_whitespace())
                .filter(|s| !s.is_empty())
                .collect();
            let number = |i: usize| -> io::Result<isize> {
                std::str::from_utf8(
                    fields
                        .get(i)
                        .ok_or_else(|| io::Error::other("invalid shell marker"))?,
                )
                .ok()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| io::Error::other("invalid shell marker"))
            };
            let next = number(0)?;
            let code = number(1)?;
            if code != 0 {
                result.extend(std::iter::repeat_n(b' ', indent));
                writeln!(result, "[{code}]")?;
            }
            if let Some(bytes) = after.remove(&pos) {
                result.extend(bytes);
            }
            pos = next;
        }
    }
    if let Some(bytes) = after.remove(&pos) {
        result.extend(bytes);
    }
    Ok(result)
}

// Python bytes.splitlines(True) recognizes CR, LF, and CRLF in captured output.
fn split_output_lines(bytes: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' || bytes[i] == b'\n' {
            if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
            lines.push(&bytes[start..=i]);
            start = i + 1;
        }
        i += 1;
    }
    if start < bytes.len() {
        lines.push(&bytes[start..]);
    }
    lines
}

fn append_output(result: &mut Vec<u8>, out: &[u8], indent: usize) {
    let mut line = out.to_vec();
    if !line.ends_with(b"\n") {
        line.extend_from_slice(b" (no-eol)\n");
    }
    let escape = line
        .iter()
        .any(|b| matches!(b, 0..=9 | 11..=31 | 127..=255));
    result.extend(std::iter::repeat_n(b' ', indent));
    if escape {
        for b in &line[..line.len() - 1] {
            match b {
                b'\\' => result.extend_from_slice(b"\\\\"),
                b'\t' => result.extend_from_slice(b"\\t"),
                b'\r' => result.extend_from_slice(b"\\r"),
                0..=9 | 11..=31 | 127..=255 => write!(result, "\\x{b:02x}").unwrap(),
                _ => result.push(*b),
            }
        }
        result.extend_from_slice(b" (esc)\n");
    } else {
        result.extend(line);
    }
}
