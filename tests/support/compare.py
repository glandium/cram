#!/usr/bin/env python3
"""Compare a candidate Cram executable with the repository's Python CLI.

Example: python3 tests/support/compare.py /absolute/path/to/cram
The candidate is one executable path; fixtures run in isolated directories.
"""

import argparse
import errno
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
CASES = {
    "pass": (b"  $ value=hello\n  $ echo $value\n  hello\n", []),
    "failure": (b"  $ printf actual\n  expected\n", []),
    "escaped": (b"  $ printf '\\377\\n'\n  \\xff (esc)\n", []),
    "skip": (b"  $ exit 80\n", []),
    "indent": (b"    $ echo hello\n    hello\n", ["--indent=4"]),
    "interactive": (b"  $ echo actual\n  expected\n", ["-i", "-y"]),
    "abbreviated-option": (b"  $ echo ok\n  ok\n", ["--verb"]),
    "ambiguous-option": (b"  $ true\n", ["--ver"]),
    "unexpected-option-value": (b"  $ true\n", ["--quiet=foo"]),
    "help-before-unknown": (b"", ["--help", "--unknown"]),
    "short-help-before-unknown": (b"", ["-hz"]),
    "negative-indent": (b"$ echo ok\nok\n", ["--indent=-1"]),
    "hex-indent": (b"    $ echo ok\n    ok\n", ["--indent=0x4"]),
    "carriage-return": (b"  $ printf 'a\\rb\\n'\n", []),
    "shell-early-exit": (b"  $ echo before\n  $ exit 1\n  $ echo after\n", []),
    "shell-options": (b"  $ echo ok\n  ok\n", ["--shell-opts=-s"]),
}


CONFIG_CASES = {
    "config-multiline": b"[cram]\nverbose =\n    true\n",
    "config-multiline-blank": b"[cram]\nverbose =\n\n    true\n",
    "config-trailing-blank": b"[cram]\nverbose = true\n\nquiet = false\n",
    "config-defaults": b"[DEFAULT]\nverbose = true\n[cram]\nindent = 2\n",
    "config-repeated-default": (b"[DEFAULT]\nverbose = true\n"
                                b"[DEFAULT]\nindent = 2\n[cram]\n"),
    "config-comments": b"[cram] # section\nverbose: yes\n",
    "config-invalid-preserve-env": b"[cram]\npreserve-env = maybe\n",
    "config-invalid-keep-tmpdir": b"[cram]\nkeep-tmpdir = maybe\n",
}


def supports_non_utf8_names(directory):
    path = directory / os.fsdecode(b"filename-probe-\xff")
    try:
        path.touch(exist_ok=False)
    except OSError as error:
        if error.errno in (errno.EILSEQ, errno.EINVAL):
            return False
        raise
    path.unlink()
    return True


def run(command, fixture, options, directory, config=None, filename="case.t"):
    path = directory / filename
    path.write_bytes(fixture)
    if config is not None:
        (directory / ".cramrc").write_bytes(config)
    env = os.environ.copy()
    env.pop("CRAM", None)
    env.pop("CRAMRC", None)
    env["PYTHONPATH"] = str(ROOT)
    result = subprocess.run(command + options + [filename], cwd=directory,
                            env=env, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, stdin=subprocess.DEVNULL)
    files = {p.name: p.read_bytes() for p in directory.iterdir()
             if p.is_file()}
    return result.returncode, result.stdout, result.stderr, files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", help="path to candidate executable")
    args = parser.parse_args()
    candidate = str(Path(args.candidate).resolve())
    oracle = [sys.executable, str(ROOT / "scripts/cram")]
    failed = False
    with tempfile.TemporaryDirectory(prefix="cram-compare-") as tmp:
        cases = [(name, fixture, options, None, "case.t")
                 for name, (fixture, options) in CASES.items()]
        cases += [(name, b"  $ echo ok\n  ok\n", [], config, "case.t")
                  for name, config in CONFIG_CASES.items()]
        cases.append(("non-utf8-shell", b"  $ true\n",
                      ["--shell", os.fsdecode(b"missing-\xff")],
                      None, "case.t"))
        if supports_non_utf8_names(Path(tmp)):
            cases.append(("non-utf8-filename", b"  $ echo ok\n  ok\n", ["-v"],
                          None, os.fsdecode(b"non-utf8-\xff.t")))
        else:
            print("non-utf8-filename: skipped (filesystem rejects the name)")
        for name, fixture, options, config, filename in cases:
            base = Path(tmp) / name
            expected_dir, actual_dir = base / "python", base / "candidate"
            expected_dir.mkdir(parents=True)
            actual_dir.mkdir()
            expected = run(oracle, fixture, options, expected_dir,
                           config, filename)
            actual = run([candidate], fixture, options, actual_dir,
                         config, filename)
            if expected == actual:
                print(f"{name}: match")
            else:
                failed = True
                print(f"{name}: mismatch")
                labels = ("exit status", "stdout", "stderr", "files")
                for label, left, right in zip(labels, expected, actual):
                    if left != right:
                        print(f"  {label}:\n    Python: {left!r}\n"
                              f"    candidate: {right!r}")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
