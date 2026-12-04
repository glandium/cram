//! Preliminary Unix CLI for the Rust runner.

mod config;
mod report;

use cram::runner::{discover, Options, Runner, Status};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, BufRead, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const USAGE: &str = "Usage: cram [OPTIONS] TESTS...\n";
const HELP: &str = "Usage: cram [OPTIONS] TESTS...\n\nOptions:\n  -h, --help          show this help message and exit\n  -V, --version       show version information and exit\n  -q, --quiet         don't print diffs\n  -v, --verbose       show filenames and test status\n  -i, --interactive   interactively merge changed test output\n  -d, --debug         write script output directly to the terminal\n  -y, --yes           answer yes to all questions\n  -n, --no            answer no to all questions\n  -E, --preserve-env  don't reset common environment variables\n  --keep-tmpdir       keep temporary directories\n  --shell=PATH        shell to use for running tests (default: /bin/sh)\n  --shell-opts=OPTS   arguments to invoke shell with\n  --indent=NUM        number of spaces to use for indentation (default: 2)\n  --xunit-file=PATH   path to write xUnit XML output\n";

#[derive(Default)]
struct Cli {
    quiet: bool,
    verbose: bool,
    interactive: bool,
    debug: bool,
    xunit: Option<OsString>,
    yes: bool,
    no: bool,
    keep: bool,
    preserve: bool,
    shell: Option<OsString>,
    shell_opts: Option<String>,
    indent: Option<usize>,
    paths: Vec<PathBuf>,
    help: bool,
    version: bool,
}

fn indent(value: &str) -> Result<usize, String> {
    let (negative, digits) = match value.as_bytes().first() {
        Some(b'-') => (true, &value[1..]),
        Some(b'+') => (false, &value[1..]),
        _ => (false, value),
    };
    let (radix, digits) = if digits.starts_with("0x") || digits.starts_with("0X") {
        (16, &digits[2..])
    } else if digits.starts_with("0o") || digits.starts_with("0O") {
        (8, &digits[2..])
    } else if digits.starts_with("0b") || digits.starts_with("0B") {
        (2, &digits[2..])
    } else {
        (10, digits)
    };
    let parsed = usize::from_str_radix(digits, radix)
        .map_err(|_| format!("option --indent: invalid integer value: '{value}'"))?;
    Ok(if negative { 0 } else { parsed })
}

fn long_option(name: &str) -> Result<&'static str, String> {
    const OPTIONS: &[&str] = &[
        "debug",
        "help",
        "indent",
        "interactive",
        "keep-tmpdir",
        "no",
        "preserve-env",
        "quiet",
        "shell",
        "shell-opts",
        "verbose",
        "version",
        "xunit-file",
        "yes",
    ];
    if let Some(&exact) = OPTIONS.iter().find(|&&option| option == name) {
        return Ok(exact);
    }
    let matches: Vec<_> = OPTIONS
        .iter()
        .copied()
        .filter(|option| option.starts_with(name))
        .collect();
    match matches.as_slice() {
        [] => Err(format!("no such option: --{name}")),
        [option] => Ok(option),
        _ => Err(format!(
            "ambiguous option: --{name} ({}?)",
            matches
                .iter()
                .map(|v| format!("--{v}"))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

fn parse_args(args: impl Iterator<Item = OsString>) -> Result<Cli, String> {
    let defaults = config::read()?;
    let mut options = Cli::default();
    for (key, target) in [
        ("quiet", &mut options.quiet),
        ("verbose", &mut options.verbose),
        ("interactive", &mut options.interactive),
        ("debug", &mut options.debug),
        ("yes", &mut options.yes),
        ("no", &mut options.no),
    ] {
        if let Some(value) = defaults.get(key) {
            *target = config::boolean(key, value)?;
        }
    }
    // Python validates these hyphenated settings but does not apply them to
    // the corresponding underscore-named destinations. Preserve that behavior
    // until the CLI's configuration contract is intentionally changed.
    for key in ["preserve-env", "keep-tmpdir"] {
        if let Some(value) = defaults.get(key) {
            config::boolean(key, value)?;
        }
    }
    options.shell = defaults.get("shell").map(OsString::from);
    let mut all_args: Vec<OsString> = args.collect();
    if let Some(value) = std::env::var_os("CRAM") {
        let value = value
            .to_str()
            .ok_or_else(|| "CRAM must be valid UTF-8".to_owned())?;
        all_args.extend(
            shell_words::split(value)
                .map_err(|err| format!("invalid CRAM: {err}"))?
                .into_iter()
                .map(OsString::from),
        );
    }
    let mut args = all_args.into_iter().peekable();
    let mut positional = false;
    while let Some(arg) = args.next() {
        let Some(s) = arg.to_str() else {
            options.paths.push(arg.into());
            continue;
        };
        if positional || !s.starts_with('-') || s == "-" {
            options.paths.push(arg.into());
            continue;
        }
        if s == "--" {
            positional = true;
            continue;
        }
        if let Some(long) = s.strip_prefix("--") {
            let (name, inline) = match long.split_once('=') {
                Some((a, b)) => (a, Some(b)),
                None => (long, None),
            };
            let name = long_option(name)?;
            if inline.is_some() && !matches!(name, "shell" | "shell-opts" | "indent" | "xunit-file")
            {
                return Err(format!("--{name} option does not take a value"));
            }
            match name {
                "help" if inline.is_none() => options.help = true,
                "version" if inline.is_none() => options.version = true,
                "quiet" if inline.is_none() => options.quiet = true,
                "verbose" if inline.is_none() => options.verbose = true,
                "interactive" if inline.is_none() => options.interactive = true,
                "debug" if inline.is_none() => options.debug = true,
                "yes" if inline.is_none() => options.yes = true,
                "no" if inline.is_none() => options.no = true,
                "preserve-env" if inline.is_none() => options.preserve = true,
                "keep-tmpdir" if inline.is_none() => options.keep = true,
                "shell" | "shell-opts" | "indent" | "xunit-file" => {
                    let value = match inline {
                        Some(v) => OsString::from(v),
                        None => args
                            .next()
                            .ok_or_else(|| format!("option --{name} requires an argument"))?,
                    };
                    match name {
                        "shell" => options.shell = Some(value),
                        "xunit-file" => options.xunit = Some(value),
                        "shell-opts" => {
                            options.shell_opts = Some(
                                value
                                    .into_string()
                                    .map_err(|_| "invalid --shell-opts".to_owned())?,
                            )
                        }
                        "indent" => {
                            options.indent = Some(indent(&value.to_string_lossy())?);
                        }
                        _ => unreachable!(),
                    }
                }
                _ => return Err(format!("no such option: --{long}")),
            }
        } else {
            for flag in s[1..].chars() {
                match flag {
                    'h' => options.help = true,
                    'V' => options.version = true,
                    'q' => options.quiet = true,
                    'v' => options.verbose = true,
                    'i' => options.interactive = true,
                    'd' => options.debug = true,
                    'y' => options.yes = true,
                    'n' => options.no = true,
                    'E' => options.preserve = true,
                    _ => return Err(format!("no such option: -{flag}")),
                }
            }
        }
    }
    if options.indent.is_none() && !options.help {
        if let Some(value) = defaults.get("indent") {
            options.indent = Some(indent(value)?);
        }
    }
    Ok(options)
}

fn which(cmd: &OsStr) -> Option<PathBuf> {
    let cmd = Path::new(cmd);
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(cmd))
        .find(|path| {
            fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
        .and_then(|path| std::path::absolute(path).ok())
}

fn prompt(answer: Option<bool>) -> io::Result<bool> {
    loop {
        print!("Accept this change? [yN] ");
        io::stdout().flush()?;
        if let Some(answer) = answer {
            println!("{}", if answer { "y" } else { "n" });
            return Ok(answer);
        }
        let mut line = String::new();
        if io::stdin().lock().read_line(&mut line)? == 0 {
            return Ok(false);
        }
        let answer = line.trim().to_ascii_lowercase();
        match answer.as_str() {
            "" | "n" => return Ok(false),
            "y" => return Ok(true),
            _ => (),
        }
    }
}

fn patch(path: &Path, diff: &[u8]) -> io::Result<bool> {
    let mut child = Command::new(path)
        .arg("-p0")
        .stdin(Stdio::piped())
        .spawn()?;
    let write = child.stdin.take().unwrap().write_all(diff);
    let result = child.wait()?;
    if let Err(err) = write {
        if err.kind() != io::ErrorKind::BrokenPipe {
            return Err(err);
        }
    }
    Ok(result.success())
}

fn run() -> io::Result<u8> {
    let cli = match parse_args(std::env::args_os().skip(1)) {
        Ok(cli) => cli,
        Err(error) => {
            eprintln!("{USAGE}\ncram: error: {error}");
            return Ok(2);
        }
    };
    if cli.help {
        print!("{HELP}");
        return Ok(0);
    }
    if cli.version {
        print!("Cram CLI testing framework (version 0.8)\n\nCopyright (C) 2010-2021 Brodie Rao <brodie@bitheap.org> and others\nThis is free software; see the source for copying conditions. There is NO\nwarranty; not even for MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.\n");
        return Ok(0);
    }
    for (bad, message) in [
        (
            cli.yes && cli.no,
            "options --yes and --no are mutually exclusive",
        ),
        (
            cli.quiet && cli.interactive,
            "options --quiet and --interactive are mutually exclusive",
        ),
        (
            cli.debug && cli.quiet,
            "options --debug and --quiet are mutually exclusive",
        ),
        (
            cli.debug && cli.interactive,
            "options --debug and --interactive are mutually exclusive",
        ),
        (
            cli.debug && cli.verbose,
            "options --debug and --verbose are mutually exclusive",
        ),
        (
            cli.debug && cli.xunit.is_some(),
            "options --debug and --xunit-file are mutually exclusive",
        ),
    ] {
        if bad {
            eprintln!("{message}");
            return Ok(2);
        }
    }
    let shell_name = cli.shell.as_deref().unwrap_or(OsStr::new("/bin/sh"));
    let Some(shell) = which(shell_name) else {
        let mut stderr = io::stderr().lock();
        stderr.write_all(b"shell not found: ")?;
        stderr.write_all(shell_name.as_bytes())?;
        stderr.write_all(b"\n")?;
        return Ok(2);
    };
    let patch_cmd = if cli.interactive {
        match which(OsStr::new("patch")) {
            Some(p) => Some(p),
            None => {
                eprintln!("patch(1) required for -i");
                return Ok(2);
            }
        }
    } else {
        None
    };
    if cli.paths.is_empty() {
        print!("{USAGE}");
        return Ok(2);
    }
    for path in &cli.paths {
        if !path.exists() {
            let mut stderr = io::stderr().lock();
            stderr.write_all(b"no such file: ")?;
            stderr.write_all(path.as_os_str().as_bytes())?;
            stderr.write_all(b"\n")?;
            return Ok(2);
        }
    }
    let paths = discover(&cli.paths)?;
    let shell_args = match &cli.shell_opts {
        Some(s) => match shell_words::split(s) {
            Ok(args) => args.into_iter().map(OsString::from).collect(),
            Err(e) => {
                eprintln!("{e}");
                return Ok(2);
            }
        },
        None => Vec::new(),
    };
    let mut runner = Runner::new(Options {
        shell,
        shell_args,
        indent: cli.indent.unwrap_or(2),
        preserve_env: cli.preserve,
        debug: cli.debug,
    })?;
    let mut report = cli.xunit.as_ref().map(|_| report::Report::new());
    let mut skipped = 0;
    let mut failed = 0;
    for path in &paths {
        if cli.verbose && !cli.debug {
            let mut out = io::stdout().lock();
            out.write_all(path.as_os_str().as_bytes())?;
            out.write_all(b": ")?;
            out.flush()?;
        }
        let started = std::time::Instant::now();
        let result = runner.run(path)?;
        if let Some(report) = &mut report {
            report.add(&result, started.elapsed());
        }
        if cli.debug {
            continue;
        }
        let (symbol, description) = match result.status {
            Status::Empty => {
                skipped += 1;
                ("s", "empty\n")
            }
            Status::Skipped => {
                skipped += 1;
                ("s", "skipped\n")
            }
            Status::Passed => (".", "passed\n"),
            Status::Failed => {
                failed += 1;
                ("!", "failed\n")
            }
        };
        print!("{}", if cli.verbose { description } else { symbol });
        io::stdout().flush()?;
        let mut errname = path.as_os_str().to_os_string();
        errname.push(".err");
        let errpath = PathBuf::from(errname);
        if result.status == Status::Passed && errpath.exists() {
            fs::remove_file(&errpath)?;
        }
        if result.status == Status::Failed {
            fs::write(&errpath, result.actual.as_ref().unwrap())?;
            if !cli.quiet {
                if !cli.verbose {
                    println!();
                }
                io::stdout().write_all(&result.diff)?;
                io::stdout().flush()?;
                if let Some(patch_cmd) = &patch_cmd {
                    let auto = if cli.yes {
                        Some(true)
                    } else if cli.no {
                        Some(false)
                    } else {
                        None
                    };
                    if prompt(auto)? {
                        if patch(patch_cmd, &result.diff)? {
                            if cli.verbose {
                                let mut out = io::stdout().lock();
                                out.write_all(path.as_os_str().as_bytes())?;
                                out.write_all(b": merged output\n")?;
                            }
                            fs::remove_file(&errpath)?;
                        } else {
                            let mut out = io::stdout().lock();
                            out.write_all(path.as_os_str().as_bytes())?;
                            out.write_all(b": merge failed\n")?;
                        }
                    }
                }
            }
        }
    }
    if !paths.is_empty() && !cli.debug {
        if !cli.verbose {
            println!();
        }
        println!(
            "# Ran {} tests, {} skipped, {} failed.",
            paths.len(),
            skipped,
            failed
        );
    } else if paths.is_empty() {
        eprintln!("no tests found");
    }
    if let (Some(report), Some(path)) = (&report, &cli.xunit) {
        report.write(Path::new(path))?;
    }
    if cli.keep {
        let path = runner.keep();
        let mut out = io::stdout().lock();
        out.write_all(b"# Kept temporary directory: ")?;
        out.write_all(path.as_os_str().as_bytes())?;
        out.write_all(b"\n")?;
    }
    Ok(if paths.is_empty() {
        2
    } else if failed > 0 {
        1
    } else {
        0
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cram: {e}");
            ExitCode::from(2)
        }
    }
}
