#![cfg(unix)]

use cram::runner::{discover, Options, Runner, Status};
use std::fs;

#[test]
fn discovers_tests_and_deduplicates_explicit_paths() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("suite");
    fs::create_dir(&dir).unwrap();
    fs::create_dir(dir.join(".hidden")).unwrap();
    fs::write(dir.join("z.t"), b"").unwrap();
    fs::write(dir.join("a.t"), b"").unwrap();
    fs::write(dir.join(".hidden.t"), b"").unwrap();
    fs::write(dir.join(".hidden/nested.t"), b"").unwrap();
    fs::write(dir.join("explicit"), b"").unwrap();
    let found = discover(&[
        dir.clone(),
        dir.join("a.t"),
        dir.join("explicit"),
        dir.join(".hidden.t"),
    ])
    .unwrap();
    assert_eq!(
        found,
        vec![
            dir.join("a.t"),
            dir.join("z.t"),
            dir.join("explicit"),
            dir.join(".hidden.t")
        ]
    );
}

#[test]
fn isolates_tests_and_sets_environment() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::create_dir(dir.join("other")).unwrap();
    fs::write(dir.join("test.t"), b"  $ test -p /dev/stdout && test \"$TESTFILE\" = test.t && test \"$TESTDIR\" = \"$(dirname \"$TESTDIR/test.t\")\" && test \"$TZ\" = GMT && test -d \"$TMPDIR\" && test \"$TMP\" = \"$TEMP\" && touch local\n").unwrap();
    fs::write(
        dir.join("other/test.t"),
        b"  $ test ! -e local && echo isolated\n  isolated\n",
    )
    .unwrap();
    fs::write(dir.join("empty.t"), b"").unwrap();
    fs::write(dir.join("skip.t"), b"  $ exit 80\n").unwrap();
    fs::write(dir.join("fail.t"), b"  $ echo actual\n  expected\n").unwrap();
    let mut runner = Runner::new(Options::default()).unwrap();
    let temp = runner.temp_dir().to_owned();
    assert_eq!(
        runner.run(&dir.join("test.t")).unwrap().status,
        Status::Passed
    );
    assert_eq!(
        runner.run(&dir.join("other/test.t")).unwrap().status,
        Status::Passed
    );
    assert_eq!(
        runner.run(&dir.join("empty.t")).unwrap().status,
        Status::Empty
    );
    assert_eq!(
        runner.run(&dir.join("skip.t")).unwrap().status,
        Status::Skipped
    );
    let failed = runner.run(&dir.join("fail.t")).unwrap();
    assert_eq!(failed.status, Status::Failed);
    assert!(failed
        .diff
        .windows(b"+  actual\n".len())
        .any(|line| line == b"+  actual\n"));
    assert!(!dir.join("local").exists());
    drop(runner);
    assert!(!temp.exists());
}

#[test]
fn can_keep_temporary_directory() {
    let runner = Runner::new(Options::default()).unwrap();
    let path = runner.keep();
    assert!(path.join("tmp").is_dir());
    fs::remove_dir_all(path).unwrap();
}
