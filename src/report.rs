//! xUnit reporting for the command line runner.

use cram::runner::{Status, TestResult};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{Duration, Instant};

pub struct Report {
    start: Instant,
    timestamp: String,
    hostname: String,
    cases: Vec<Case>,
}
struct Case {
    path: String,
    name: String,
    status: Status,
    diff: String,
    elapsed: Duration,
}

impl Report {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            timestamp: timestamp(),
            hostname: hostname(),
            cases: Vec::new(),
        }
    }

    pub fn add(&mut self, result: &TestResult, elapsed: Duration) {
        let path = String::from_utf8_lossy(result.path.as_os_str().as_bytes()).into_owned();
        let name = result
            .path
            .file_name()
            .map(|name| String::from_utf8_lossy(name.as_bytes()).into_owned())
            .unwrap_or_default();
        let status = result.status;
        self.cases.push(Case {
            path,
            name,
            status,
            diff: String::from_utf8_lossy(&result.diff).into_owned(),
            elapsed,
        });
    }

    pub fn write(&self, path: &Path) -> io::Result<()> {
        let mut file = std::fs::File::create(path)?;
        let failed = self
            .cases
            .iter()
            .filter(|case| case.status == Status::Failed)
            .count();
        let skipped = self
            .cases
            .iter()
            .filter(|case| matches!(case.status, Status::Empty | Status::Skipped))
            .count();
        write!(file, "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<testsuite name=\"cram\"\n           tests=\"{}\"\n           failures=\"{}\"\n           skipped=\"{}\"\n           timestamp={}\n           hostname={}\n           time=\"{:.6}\">\n", self.cases.len(), failed, skipped, attribute(&self.timestamp), attribute(&self.hostname), self.start.elapsed().as_secs_f64())?;
        for case in &self.cases {
            write!(
                file,
                "  <testcase classname={}\n            name={}\n            time=\"{:.6}\"",
                attribute(&case.path),
                attribute(&case.name),
                case.elapsed.as_secs_f64()
            )?;
            match case.status {
                Status::Passed => writeln!(file, "/>")?,
                Status::Empty | Status::Skipped => {
                    write!(file, ">\n    <skipped/>\n  </testcase>\n")?
                }
                Status::Failed => write!(
                    file,
                    ">\n    <failure>{}</failure>\n  </testcase>\n",
                    cdata(&case.diff)
                )?,
            }
        }
        writeln!(file, "</testsuite>")
    }
}

fn valid_xml(c: char) -> bool {
    matches!(c, '\u{9}' | '\u{a}' | '\u{d}' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}
fn attribute(value: &str) -> String {
    let mut result = String::from("\"");
    for c in value.chars() {
        match c {
            '\t' => result.push_str("&#9;"),
            '\n' => result.push_str("&#10;"),
            '\r' => result.push_str("&#13;"),
            '"' => result.push_str("&quot;"),
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            c if valid_xml(c) => result.push(c),
            _ => result.push('\u{fffd}'),
        }
    }
    result.push('"');
    result
}
fn cdata(value: &str) -> String {
    let sanitized: String = value
        .chars()
        .map(|c| if valid_xml(c) { c } else { '\u{fffd}' })
        .collect();
    format!(
        "<![CDATA[{}]]>",
        sanitized.replace("]]>", "]]>]]&gt;<![CDATA[")
    )
}
fn hostname() -> String {
    let mut buf = [0u8; 256];
    // gethostname writes at most the provided buffer size.
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
        return String::new();
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}
fn timestamp() -> String {
    let mut raw: libc::time_t = 0;
    let mut local: libc::tm = unsafe { std::mem::zeroed() };
    let mut buf = [0u8; 64];
    // These calls use stack-owned buffers and libc's local time conversion.
    unsafe {
        libc::time(&mut raw);
        if libc::localtime_r(&raw, &mut local).is_null() {
            return String::new();
        }
        let format = c"%Y-%m-%dT%H:%M:%S%z";
        let size = libc::strftime(buf.as_mut_ptr().cast(), buf.len(), format.as_ptr(), &local);
        let mut value = String::from_utf8_lossy(&buf[..size]).into_owned();
        if value.len() >= 5 {
            value.insert(value.len() - 2, ':');
        }
        value
    }
}
