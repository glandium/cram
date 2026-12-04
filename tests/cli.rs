#![cfg(unix)]

use std::process::Command;

// Some Unix filesystems, including APFS, reject filenames containing invalid
// UTF-8. Arguments and environment variables can still contain those bytes.
fn supports_non_utf8_names(dir: &std::path::Path) -> bool {
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;

    let path = dir.join(OsStr::from_bytes(b"filename-probe-\xff"));
    match fs::write(&path, b"") {
        Ok(()) => {
            fs::remove_file(path).unwrap();
            true
        }
        Err(error) if matches!(error.raw_os_error(), Some(libc::EILSEQ | libc::EINVAL)) => false,
        Err(error) => panic!("could not probe filename support: {error}"),
    }
}

#[cfg(feature = "python-oracle")]
#[test]
fn compares_cli_with_python() {
    let output = Command::new("python3")
        .arg("tests/support/compare.py")
        .arg(env!("CARGO_BIN_EXE_cram"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn config_defaults_and_environment_argument_precedence() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("case.t"), b"    $ echo ok\n    ok\n").unwrap();
    fs::write(
        dir.path().join("settings"),
        b"[cram]\nverbose = true\nindent = 2\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env("CRAMRC", "settings")
        .env("CRAM", "--indent=4")
        .args(["--indent=3", "case.t"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"case.t: passed\n# Ran 1 tests, 0 skipped, 0 failed.\n"
    );
}

#[test]
fn debug_streams_commands_without_changing_transcript() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let input = b"  $ value=hello\n  $ echo $value\n  wrong\n  $ echo error >&2\n  $ false\n";
    fs::write(dir.path().join("case.t"), input).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env_remove("CRAM")
        .env_remove("CRAMRC")
        .args(["--debug", "case.t"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"hello\n");
    assert_eq!(output.stderr, b"error\n");
    assert_eq!(fs::read(dir.path().join("case.t")).unwrap(), input);
    assert!(!dir.path().join("case.t.err").exists());
}

#[test]
fn writes_parseable_xunit_for_skips_and_special_characters() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("failure&.t"),
        b"  $ echo actual\n  expected ]]>\n",
    )
    .unwrap();
    fs::write(dir.path().join("empty.t"), b"").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env_remove("CRAM")
        .env_remove("CRAMRC")
        .args(["-q", "--xunit-file=result.xml", "failure&.t", "empty.t"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let xml = fs::read_to_string(dir.path().join("result.xml")).unwrap();
    let document = roxmltree::Document::parse(&xml).unwrap();
    let root = document.root_element();
    assert_eq!(root.attribute("tests"), Some("2"));
    assert_eq!(root.attribute("failures"), Some("1"));
    assert_eq!(root.attribute("skipped"), Some("1"));
    let cases: Vec<_> = root
        .children()
        .filter(|n| n.has_tag_name("testcase"))
        .collect();
    assert_eq!(cases.len(), 2);
    assert_eq!(cases[0].attribute("name"), Some("failure&.t"));
    let failure = cases[0]
        .children()
        .find(|n| n.has_tag_name("failure"))
        .unwrap();
    assert!(failure.text().unwrap().contains("expected ]]>"));
    assert!(cases[1].children().any(|n| n.has_tag_name("skipped")));
}

#[test]
fn runs_without_python_on_path() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("case.t"),
        b"  $ echo standalone\n  standalone\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env("PATH", dir.path())
        .env_remove("CRAM")
        .env_remove("CRAMRC")
        .arg("case.t")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b".\n# Ran 1 tests, 0 skipped, 0 failed.\n");
}

#[test]
fn config_path_preserves_non_utf8_bytes_and_expands_variables() {
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::ffi::OsStringExt;

    let dir = tempfile::tempdir().unwrap();
    let mut configs = vec![OsString::from("config-é")];
    if supports_non_utf8_names(dir.path()) {
        configs.push(OsString::from_vec(b"config-\xff".to_vec()));
    }
    fs::write(dir.path().join("case.t"), b"  $ true\n").unwrap();
    for config in configs {
        fs::write(dir.path().join(&config), b"[cram]\nverbose = true\n").unwrap();
        let mut home_config = OsString::from("~/");
        home_config.push(&config);
        for config_path in [
            config.clone(),
            OsString::from("${CONFIG_PATH}"),
            OsString::from("${INDIRECT}"),
        ] {
            let output = Command::new(env!("CARGO_BIN_EXE_cram"))
                .current_dir(dir.path())
                .env_remove("CRAM")
                .env("CRAMRC", config_path)
                .env("CONFIG_PATH", &config)
                .env("INDIRECT", &home_config)
                .env("HOME", dir.path())
                .arg("case.t")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                output.stdout,
                b"case.t: passed\n# Ran 1 tests, 0 skipped, 0 failed.\n"
            );
        }
    }

    // Even on filesystems that reject this name, CRAMRC must retain its bytes
    // instead of silently falling back to the existing default configuration.
    fs::write(dir.path().join(".cramrc"), b"[cram]\nverbose = true\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env_remove("CRAM")
        .env("CRAMRC", OsString::from_vec(b"missing-\xff".to_vec()))
        .arg("case.t")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b".\n# Ran 1 tests, 0 skipped, 0 failed.\n");
}

#[test]
fn ignores_unreadable_config_paths_and_validates_config_booleans() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("case.t"), b"  $ true\n").unwrap();
    let command = |config: &std::ffi::OsStr| {
        Command::new(env!("CARGO_BIN_EXE_cram"))
            .current_dir(dir.path())
            .env_remove("CRAM")
            .env("CRAMRC", config)
            .arg("case.t")
            .output()
            .unwrap()
    };
    // A directory cannot be read as an INI file and is ignored by the oracle.
    let output = command(std::ffi::OsStr::new("."));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b".\n# Ran 1 tests, 0 skipped, 0 failed.\n");
    for key in ["preserve-env", "keep-tmpdir"] {
        fs::write(dir.path().join("config"), format!("[cram]\n{key}=maybe\n")).unwrap();
        let output = command(std::ffi::OsStr::new("config"));
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr)
            .contains(&format!("--{key}: invalid boolean value: 'maybe'")));
    }
}

#[test]
fn expands_named_users_and_missing_home_from_passwd() {
    use std::ffi::OsString;
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("config"), b"[cram]\nverbose = true\n").unwrap();
    fs::write(dir.path().join("case.t"), b"  $ true\n").unwrap();
    let id = Command::new("/usr/bin/id").arg("-un").output().unwrap();
    assert!(id.status.success());
    let name = String::from_utf8(id.stdout).unwrap();
    let name = name.trim();
    for prefix in [format!("~{name}"), "~".to_owned()] {
        // Traverse back to the root from the passwd home, then into the fixture.
        let mut config = OsString::from(format!("{prefix}/../../../../../../.."));
        config.push(dir.path().join("config"));
        let output = Command::new(env!("CARGO_BIN_EXE_cram"))
            .current_dir(dir.path())
            .env_remove("HOME")
            .env_remove("CRAM")
            .env("CRAMRC", config)
            .arg("case.t")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            output.stdout,
            b"case.t: passed\n# Ran 1 tests, 0 skipped, 0 failed.\n"
        );
    }
}

#[test]
fn rejects_malformed_config_without_running_tests() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("case.t"),
        b"  $ echo ran > \"$TESTDIR/marker\"\n",
    )
    .unwrap();
    for config in [
        "[cram]\nverbose = no\nVERBOSE = yes\n",
        "[cram]\nverbose = no\n[cram]\nquiet = yes\n",
        "[other]\nx = 1\nX = 2\n[cram]\n",
        "[DEFAULT]\nx = 1\n[DEFAULT]\nx = 2\n[cram]\n",
        "[cram]\n= value\n",
    ] {
        fs::write(dir.path().join(".cramrc"), config).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_cram"))
            .current_dir(dir.path())
            .env_remove("CRAM")
            .env_remove("CRAMRC")
            .arg("case.t")
            .output()
            .unwrap();
        assert!(
            !output.status.success(),
            "accepted invalid config: {config:?}"
        );
        assert!(!dir.path().join("marker").exists());
        assert!(!output.stderr.is_empty());
    }
}

#[test]
fn parses_non_utf8_arguments_and_hash_words() {
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let supports_non_utf8 = supports_non_utf8_names(dir.path());
    for path in ["case.t", "#tag"] {
        fs::write(dir.path().join(path), b"  $ true\n").unwrap();
    }
    let mut names = vec![OsString::from("unicode-é.t")];
    if supports_non_utf8 {
        names.push(OsString::from_vec(b"non-utf8-\xff.t".to_vec()));
    }
    for name in names {
        fs::write(dir.path().join(&name), b"  $ true\n").unwrap();
        let mut cram_env = OsString::from("'");
        cram_env.push(&name);
        cram_env.push("' #tag");
        let output = Command::new(env!("CARGO_BIN_EXE_cram"))
            .current_dir(dir.path())
            .env_remove("CRAMRC")
            .env("CRAM", cram_env)
            .arg("case.t")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"...\n# Ran 3 tests, 0 skipped, 0 failed.\n");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env_remove("CRAMRC")
        .env("CRAM", OsString::from_vec(b"missing-\xff.t".to_vec()))
        .arg("case.t")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stderr, b"no such file: missing-\xff.t\n");

    let shell_option = OsString::from_vec(b"--shell=missing-\xff".to_vec());
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env_remove("CRAM")
        .env_remove("CRAMRC")
        .args([shell_option, OsString::from("case.t")])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stderr, b"shell not found: missing-\xff\n");

    let shell = dir.path().join("shell-wrapper");
    fs::write(
        &shell,
        b"#!/bin/sh\nprintf '%s' \"$1\" > \"$TESTDIR/shell-arg\"\nexec /bin/sh -\n",
    )
    .unwrap();
    fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).unwrap();
    let shell_arg = OsString::from_vec(b"--shell-opts=arg-\xff".to_vec());
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .current_dir(dir.path())
        .env_remove("CRAM")
        .env_remove("CRAMRC")
        .arg("--shell")
        .arg(shell)
        .arg(shell_arg)
        .arg("case.t")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read(dir.path().join("shell-arg")).unwrap(), b"arg-\xff");

    let mut reports = vec![OsString::from("report-é.xml")];
    if supports_non_utf8 {
        reports.push(OsString::from_vec(b"report-\xff.xml".to_vec()));
    }
    for report_name in reports {
        let mut report_option = OsString::from("--xunit-file=");
        report_option.push(&report_name);
        let output = Command::new(env!("CARGO_BIN_EXE_cram"))
            .current_dir(dir.path())
            .env_remove("CRAM")
            .env_remove("CRAMRC")
            .args([report_option, OsString::from("case.t")])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(dir.path().join(report_name).is_file());
    }
}

#[cfg(feature = "python-oracle")]
#[test]
fn runs_all_transcript_fixtures_with_python_available() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let binary = env!("CARGO_BIN_EXE_cram");
    for shell in ["/bin/sh", "/bin/bash"] {
        let output = Command::new(binary)
            .current_dir(root)
            .env("CRAM_EXEC", binary)
            .env("PYTHONPATH", root)
            .env_remove("CRAM")
            .env_remove("CRAMRC")
            .env_remove("COVERAGE")
            .env_remove("PYTHON")
            .args(["--shell", shell, "-v", "tests"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{shell}:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("tests/doctest.t: passed\n"));
    }
}

#[test]
fn version_matches_cargo_package() {
    let output = Command::new(env!("CARGO_BIN_EXE_cram"))
        .env_remove("CRAM")
        .env_remove("CRAMRC")
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8(output.stdout)
        .unwrap()
        .starts_with(&format!(
            "Cram CLI testing framework (version {})\n",
            env!("CARGO_PKG_VERSION")
        )));
}

#[test]
fn config_options_accept_hyphens_and_underscores() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    for separator in ['-', '_'] {
        let dir = tempfile::tempdir().unwrap();
        let shell = dir.path().join("shell-wrapper");
        fs::write(
            &shell,
            b"#!/bin/sh\nprintf '%s' \"$1\" > \"$TESTDIR/shell-arg\"\nexec /bin/sh -\n",
        )
        .unwrap();
        fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(
            dir.path().join("case.t"),
            b"  $ echo \"$TZ\"\n  custom-zone\n",
        )
        .unwrap();
        fs::write(dir.path().join(".cramrc"), format!(
            "[cram]\npreserve{separator}env = true\nkeep{separator}tmpdir = true\nshell{separator}opts = configured\nxunit{separator}file = configured.xml\nshell = {}\n", shell.display()
        )).unwrap();
        let run = |extra: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_cram"))
                .current_dir(dir.path())
                .env_remove("CRAM")
                .env_remove("CRAMRC")
                .env("TZ", "custom-zone")
                .env("TMPDIR", dir.path())
                .args(extra)
                .arg("case.t")
                .output()
                .unwrap()
        };
        let output = run(&[]);
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("# Kept temporary directory:"));
        assert_eq!(
            fs::read(dir.path().join("shell-arg")).unwrap(),
            b"configured"
        );
        assert!(dir.path().join("configured.xml").is_file());

        let output = run(&["--shell-opts=explicit", "--xunit-file=explicit.xml"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(fs::read(dir.path().join("shell-arg")).unwrap(), b"explicit");
        assert!(dir.path().join("explicit.xml").is_file());
    }
}

#[test]
fn config_aliases_share_duplicate_and_default_rules() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("case.t"), b"  $ true\n").unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_cram"))
            .current_dir(dir.path())
            .env_remove("CRAM")
            .env_remove("CRAMRC")
            .env("TMPDIR", dir.path())
            .arg("case.t")
            .output()
            .unwrap()
    };
    fs::write(
        dir.path().join(".cramrc"),
        b"[cram]\nkeep-tmpdir=true\nkeep_tmpdir=false\n",
    )
    .unwrap();
    let output = run();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr)
        .contains("duplicate configuration option 'keep-tmpdir'"));
    fs::write(
        dir.path().join(".cramrc"),
        b"[DEFAULT]\nkeep_tmpdir=true\n[cram]\nkeep-tmpdir=false\n",
    )
    .unwrap();
    let output = run();
    assert!(output.status.success());
    assert_eq!(output.stdout, b".\n# Ran 1 tests, 0 skipped, 0 failed.\n");
}
