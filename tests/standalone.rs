//! End-to-end checks with only a Unix shell available on PATH.

#![cfg(unix)]

use std::fs;
use std::process::{Command, Output};

fn cram(dir: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir)
        .env("PATH", dir)
        .env_remove("CRAM")
        .env_remove("CRAMRC")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn executes_and_classifies_tests_without_python() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("pass.t"),
        b"  $ value=hello\n  $ echo $value\n  hello\n",
    )
    .unwrap();
    fs::write(dir.join("skip.t"), b"  $ exit 80\n").unwrap();
    fs::write(dir.join("empty.t"), b"").unwrap();
    fs::write(dir.join("fail.t"), b"  $ printf actual\n  expected\n").unwrap();
    let output = cram(dir, &["-qv", "pass.t", "skip.t", "empty.t", "fail.t"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    assert_eq!(output.stdout, b"pass.t: passed\nskip.t: skipped\nempty.t: empty\nfail.t: failed\n# Ran 4 tests, 2 skipped, 1 failed.\n");
    assert_eq!(
        fs::read(dir.join("fail.t.err")).unwrap(),
        b"  $ printf actual\n  actual (no-eol)\n"
    );
    fs::copy(dir.join("fail.t.err"), dir.join("fail.t")).unwrap();
    let rerun = cram(dir, &["fail.t"]);
    assert!(rerun.status.success());
    assert!(!dir.join("fail.t.err").exists());
}

#[test]
fn processes_configuration_and_escaped_output_without_python() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join(".cramrc"), b"[cram]\nverbose = true\nindent = 4\n").unwrap();
    fs::write(
        dir.join("bytes.t"),
        b"    $ printf '\\377\\t\\n'\n    \\xff\\t (esc)\n",
    )
    .unwrap();
    let output = cram(dir, &["bytes.t"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"bytes.t: passed\n# Ran 1 tests, 0 skipped, 0 failed.\n"
    );
}

#[test]
fn existing_behavioral_suite_runs_without_python() {
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    fn executable(name: &str) -> Option<PathBuf> {
        std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|part| part.join(name))
            .find(|path| path.is_file())
    }

    let tools = tempfile::tempdir().unwrap();
    for name in [
        "cat", "chmod", "cp", "cut", "find", "head", "ls", "mkdir", "mv", "patch", "rm", "sort",
    ] {
        let source =
            executable(name).unwrap_or_else(|| panic!("required test utility {name} not found"));
        symlink(source, tools.path().join(name)).unwrap();
    }
    let checksum = if executable("md5").is_some() {
        "md5"
    } else {
        "md5sum"
    };
    symlink(
        executable(checksum).expect("md5 or md5sum required"),
        tools.path().join(checksum),
    )
    .unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let binary = env!("CARGO_BIN_EXE_cram");
    // Discover top-level .t files independently of the runner under test.
    let mut transcripts: Vec<_> = fs::read_dir(root.join("tests"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "t"))
        .filter(|path| {
            !path
                .file_name()
                .unwrap()
                .as_encoded_bytes()
                .starts_with(b".")
        })
        .collect();
    transcripts.sort();
    assert!(!transcripts.is_empty(), "no transcript fixtures found");
    for shell in ["/bin/sh", "/bin/bash"] {
        let output = Command::new(binary)
            .current_dir(root)
            .env("PATH", tools.path())
            .env("CRAM_EXEC", binary)
            .env_remove("CRAM")
            .env_remove("CRAMRC")
            .env_remove("COVERAGE")
            .env_remove("PYTHON")
            .env_remove("PYTHONPATH")
            .args(["--shell", shell, "-q"])
            .args(&transcripts)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{shell}:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        let (progress, summary) = stdout.split_once('\n').expect("missing test summary");
        assert_eq!(progress.len(), transcripts.len());
        assert!(progress.bytes().all(|byte| matches!(byte, b'.' | b's')));
        assert!(summary.starts_with(&format!("# Ran {} tests, ", transcripts.len())));
    }
}

#[test]
fn discovery_ignores_symlinked_directories_and_dot_root_files() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::create_dir(dir.join("suite")).unwrap();
    fs::create_dir(dir.join("target")).unwrap();
    fs::write(dir.join("suite/real.t"), b"  $ true\n").unwrap();
    fs::write(dir.join("target/hidden-from-link.t"), b"  $ false\n").unwrap();
    symlink("../target", dir.join("suite/link.t")).unwrap();
    let output = cram(dir, &["-qv", "suite"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"suite/real.t: passed\n# Ran 1 tests, 0 skipped, 0 failed.\n"
    );

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("root.t"), b"  $ false\n").unwrap();
    fs::create_dir(dir.join("nested")).unwrap();
    fs::write(dir.join("nested/pass.t"), b"  $ true\n").unwrap();
    let output = cram(dir, &["-qv", "."]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"nested/pass.t: passed\n# Ran 1 tests, 0 skipped, 0 failed.\n"
    );

    fs::create_dir(dir.join(".hidden")).unwrap();
    fs::write(dir.join(".hidden/visible.t"), b"  $ true\n").unwrap();
    let output = cram(dir, &["-qv", ".hidden/"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b".hidden/visible.t: passed\n# Ran 1 tests, 0 skipped, 0 failed.\n"
    );
}

#[test]
fn preserves_cr_and_missing_newline_output() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("output.t"),
        b"  $ printf 'a\\rb\\n'\n  a\\r (no-eol) (esc)\n  b\n  $ printf end\n  end (no-eol)\n",
    )
    .unwrap();
    let output = cram(dir, &["output.t"]);
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b".\n# Ran 1 tests, 0 skipped, 0 failed.\n");
}
