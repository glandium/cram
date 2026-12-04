======================
 Cram: It's test time
======================

Cram is a functional testing framework for command line applications.
Cram tests look like snippets of interactive shell sessions. Cram runs
each command and compares the command output in the test with the
command's actual output.

Installation
------------

Cram's Rust implementation targets Unix. It needs a Unix shell to run
commands and ``patch`` for interactive acceptance of changed output. Python
is not required at runtime.

From a checkout, build and install with Cargo::

    cargo install --path . --locked

The executable is installed as ``cram`` in Cargo's bin directory. You can
also build it without installing::

    cargo build --release --locked
    ./target/release/cram path/to/tests

Alternatively, install with make. For a user-local installation::

    make install PREFIX="$HOME/.local"

The Makefile supports ``DESTDIR`` for staged installations. ``make dist``
creates a Cargo source package in ``target/package``; the package is not
currently published to a registry.

Test format
-----------

A Cram test contains commands, expected output, and explanatory text::

    A simple command:

      $ printf 'hello\n'
      hello

    Shell state persists within a test:

      $ value=world
      $ echo "$value"
      world

The format in a nutshell:

* Cram tests use the ``.t`` file extension.

* Lines beginning with two spaces, a dollar sign, and a space are run
  in the shell.

* Lines beginning with two spaces, a greater than sign, and a space
  allow multi-line commands.

* All other lines beginning with two spaces are considered command
  output.

* Output lines ending with a space and the keyword ``(re)`` are
  matched as `Rust byte regular expressions`_.

* Lines ending with a space and the keyword ``(glob)`` are matched
  with a glob-like syntax. The only special characters supported are
  ``*`` and ``?``. Both characters can be escaped using ``\``, and the
  backslash can be escaped itself.

* Output lines ending with either of the above keywords are always
  first matched literally with actual command output.

* Lines ending with a space and the keyword ``(no-eol)`` will match
  actual output that doesn't end in a newline.

* Actual output lines containing unprintable characters are escaped
  and suffixed with a space and the keyword ``(esc)``. Lines matching
  unprintable output must also contain the keyword.

* Anything else is a comment.

.. _Rust byte regular expressions: https://docs.rs/regex/latest/regex/#syntax


Usage
-----

Cram will print a dot for each passing test. If a test fails, a
`unified context diff`_ is printed showing the test's expected output
and the actual output. Skipped tests (empty tests and tests that exit
with return code ``80``) are marked with ``s`` instead of a dot.

For example, running a passing and an empty test::

    $ cram examples/bare.t examples/empty.t
    .s
    # Ran 2 tests, 1 skipped, 0 failed.

Cram will also write the test with its actual output to
``examples/fail.t.err``, allowing you to use other diff tools. This
file is automatically removed the next time the test passes.

When you're first writing a test, you might just write the commands
and run the test to see what happens. If you run Cram with ``-i`` or
``--interactive``, you'll be prompted to merge the actual output back
into the test. This makes it easy to quickly prototype new tests.

You can specify a default set of options by creating a ``.cramrc``
file. For example::

    [cram]
    verbose = True
    indent = 4

Is the same as invoking Cram with ``--verbose`` and ``--indent=4``.

To change what configuration file Cram loads, you can set the
``CRAMRC`` environment variable. You can also specify command line
options in the ``CRAM`` environment variable.

Configuration option names accept either hyphens or underscores, so
``keep-tmpdir`` and ``keep_tmpdir`` are equivalent. Specifying both forms
of the same option in one section is an error. Values in ``[cram]`` override
``[DEFAULT]`` values, and command-line options override configuration
defaults. Options in ``CRAM`` are appended to the command-line arguments.

Note that the following environment variables are reset before tests
are run:

* ``TMPDIR``, ``TEMP``, and ``TMP`` are set to the test runner's
  ``tmp`` directory.

* ``LANG``, ``LC_ALL``, and ``LANGUAGE`` are set to ``C``.

* ``TZ`` is set to ``GMT``.

* ``COLUMNS`` is set to ``80``. (Note: When using ``--shell=zsh``,
  this cannot be reset. It will reflect the actual terminal's width.)

* ``CDPATH`` and ``GREP_OPTIONS`` are set to an empty string.

Cram also provides the following environment variables to tests:

* ``CRAMTMP``, set to the test runner's temporary directory.

* ``TESTDIR``, set to the directory containing the test file.

* ``TESTFILE``, set to the basename of the current test file.

* ``TESTSHELL``, set to the value specified by ``--shell``.

Also note that care should be taken with commands that close the test
shell's ``stdin``. For example, if you're trying to invoke ``ssh`` in
a test, try adding the ``-n`` option to prevent it from closing
``stdin``. Similarly, if you invoke a daemon process that inherits
``stdout`` and fails to close it, it may cause Cram to hang while
waiting for the test shell's ``stdout`` to be fully closed.

.. _unified context diff: https://en.wikipedia.org/wiki/Diff#Unified_format


Compatibility
-------------

The Rust executable supports the Cram transcript format and command-line
workflows covered by this repository's behavioral tests. Its regular
expression engine differs from Python's: in particular, lookaround and
backreferences are not supported. Literal equality is checked before a
line's ``(re)`` or ``(glob)`` annotation is interpreted.

The configuration parser supports the common ``[cram]`` settings, but does
not reproduce every Python ConfigParser behavior. Malformed files produce
Rust diagnostics instead of Python tracebacks. The previous Python
implementation remains in this checkout as a development oracle; the Rust
rewrite does not provide Python API compatibility.

Development
-----------

Run the Rust test suite and lint checks::

    cargo test --locked
    cargo clippy --locked --all-targets --all-features -- -D warnings
    cargo fmt --check

``make test`` runs the default Cargo tests. They run the top-level ``.t``
fixtures under both ``/bin/sh`` and Bash with only their required Unix
utilities on ``PATH``. The Python doctest and legacy Python lint and
distribution checks skip in that environment.

To run the differential tests against the Python implementation and rerun
the transcripts with Python available::

    cargo test --locked --features python-oracle

``make test-oracle`` runs the same checks. The optional legacy lint and
distribution tests run when their respective Python tools are installed.
The GitHub workflow runs both test modes on Linux and macOS.
