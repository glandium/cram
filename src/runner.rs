//! Test discovery, isolation, and result classification.

use crate::{diff, execution};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

/// Options shared by the tests in a run.
pub struct Options {
    pub shell: PathBuf,
    pub shell_args: Vec<OsString>,
    pub indent: usize,
    pub preserve_env: bool,
    pub debug: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            shell: PathBuf::from("/bin/sh"),
            shell_args: Vec::new(),
            indent: 2,
            preserve_env: false,
            debug: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Empty,
    Skipped,
    Passed,
    Failed,
}

#[derive(Debug)]
pub struct TestResult {
    pub path: PathBuf,
    pub status: Status,
    pub actual: Option<Vec<u8>>,
    pub diff: Vec<u8>,
}

/// An isolated run. Its temporary directory is removed on drop.
pub struct Runner {
    options: Options,
    temporary: tempfile::TempDir,
    basenames: HashSet<OsString>,
    count: usize,
}

impl Runner {
    pub fn new(options: Options) -> io::Result<Self> {
        let temporary = tempfile::Builder::new().prefix("cramtests-").tempdir()?;
        fs::create_dir(temporary.path().join("tmp"))?;
        Ok(Self {
            options,
            temporary,
            basenames: HashSet::new(),
            count: 0,
        })
    }

    pub fn temp_dir(&self) -> &Path {
        self.temporary.path()
    }

    /// Retain the temporary directory after the runner is dropped.
    pub fn keep(self) -> PathBuf {
        self.temporary.keep()
    }

    pub fn run(&mut self, path: &Path) -> io::Result<TestResult> {
        let index = self.count;
        self.count += 1;
        let absolute = normalize(&std::env::current_dir()?.join(path));
        let input = fs::read(&absolute)?;
        if input.is_empty() {
            return Ok(TestResult {
                path: path.to_owned(),
                status: Status::Empty,
                actual: None,
                diff: Vec::new(),
            });
        }
        let basename = absolute
            .file_name()
            .ok_or_else(|| io::Error::other("test path has no filename"))?
            .to_os_string();
        let work_name = if self.basenames.insert(basename.clone()) {
            basename
        } else {
            let mut name = basename;
            name.push(format!("-{index}"));
            name
        };
        let workdir = self.temporary.path().join(work_name);
        fs::create_dir(&workdir)?;
        let testdir = absolute
            .parent()
            .ok_or_else(|| io::Error::other("test path has no parent"))?;
        let tmp = self.temporary.path().join("tmp");
        let mut env: Vec<(OsString, OsString)> = vec![
            ("CRAMTMP".into(), self.temporary.path().into()),
            ("TESTDIR".into(), testdir.into()),
            ("TESTFILE".into(), absolute.file_name().unwrap().into()),
        ];
        for key in ["TMPDIR", "TEMP", "TMP"] {
            env.push((key.into(), tmp.as_os_str().into()));
        }
        if !self.options.preserve_env {
            for (key, value) in [
                ("LANG", "C"),
                ("LC_ALL", "C"),
                ("LANGUAGE", "C"),
                ("TZ", "GMT"),
                ("CDPATH", ""),
                ("COLUMNS", "80"),
                ("GREP_OPTIONS", ""),
            ] {
                env.push((key.into(), value.into()));
            }
        }
        let shell = execution::Shell {
            executable: &self.options.shell,
            args: &self.options.shell_args,
            cwd: &workdir,
            env: &env,
        };
        if self.options.debug {
            execution::run_debug(&input, self.options.indent, &shell)?;
            return Ok(TestResult {
                path: path.to_owned(),
                status: Status::Passed,
                actual: None,
                diff: Vec::new(),
            });
        }
        let outcome = execution::run(&input, self.options.indent, &shell)?;
        let (status, diff) = match &outcome.actual {
            None => (Status::Skipped, Vec::new()),
            Some(actual) => {
                let from = path.as_os_str().as_bytes();
                let mut to = from.to_vec();
                to.extend_from_slice(b".err");
                let diff = diff::unified_diff(&outcome.reference, actual, from, &to);
                (
                    if diff.is_empty() {
                        Status::Passed
                    } else {
                        Status::Failed
                    },
                    diff,
                )
            }
        };
        Ok(TestResult {
            path: path.to_owned(),
            status,
            actual: outcome.actual,
            diff,
        })
    }
}

/// Discover tests in input order, omitting duplicate absolute paths.
/// Explicit files are accepted regardless of their extension or name.
pub fn discover(paths: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for path in paths {
        if path.is_dir() {
            walk(path, &mut found)?;
        } else {
            fs::metadata(path)?;
            found.push(normalize(path));
        }
    }
    let cwd = std::env::current_dir()?;
    let mut seen = HashSet::new();
    found.retain(|path| seen.insert(normalize(&cwd.join(path))));
    Ok(found)
}

fn walk(path: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    for entry in entries {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            dirs.push(entry.path());
        } else if !ty.is_symlink() || !entry.path().is_dir() {
            // os.walk classifies symlinks to directories as directories, but
            // does not descend into them when followlinks is false.
            files.push(entry.file_name());
        }
    }
    let root_name = path
        .as_os_str()
        .as_bytes()
        .rsplit(|&b| b == b'/')
        .next()
        .unwrap_or_default();
    if !root_name.starts_with(b".") {
        files.sort();
        for file in files {
            if !hidden(&file) && file.as_bytes().ends_with(b".t") {
                found.push(normalize(&path.join(file)));
            }
        }
    }
    for dir in dirs {
        walk(&dir, found)?;
    }
    Ok(())
}

fn hidden(name: &OsStr) -> bool {
    name.as_bytes().starts_with(b".")
}

fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => (),
            Component::ParentDir if result.file_name().is_some_and(|s| s != "..") => {
                result.pop();
            }
            Component::ParentDir if result.has_root() => (),
            other => result.push(other.as_os_str()),
        }
    }
    if result.as_os_str().is_empty() {
        result.push(".");
    }
    result
}
