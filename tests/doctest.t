Set up cram alias and example tests:

  $ . "$TESTDIR"/setup.sh

Skip the Python doctests when no Python interpreter is available:

  $ command -v "${PYTHON:-python3}" > /dev/null || exit 80

Run doctests:

  $ doctest "$TESTDIR"/../cram
