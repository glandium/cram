#!/bin/sh

# Bash doesn't expand aliases by default in non-interactive mode, so
# we enable it manually if the test is run with --shell=/bin/bash.
[ "$TESTSHELL" = "/bin/bash" ] && shopt -s expand_aliases

[ -n "$PYTHONPATH" ] || PYTHONPATH="$TESTDIR/.." && export PYTHONPATH
if [ -n "$CRAM_EXEC" ]; then
  alias cram='"$CRAM_EXEC" --shell="$TESTSHELL"'
  alias doctest='"${PYTHON:-python3}" "$TESTDIR/run-doctests.py"'
elif [ -n "$COVERAGE" ]; then
  [ -n "$PYTHON" ] || PYTHON="`which python3`"
  if [ -z "$COVERAGE_FILE" ]; then
    COVERAGE_FILE="$TESTDIR/../.coverage"
    export COVERAGE_FILE
  fi

  alias cram="`which "$COVERAGE"` run -a --rcfile=$TESTDIR/../.coveragerc \
$TESTDIR/../scripts/cram --shell=$TESTSHELL"
  alias doctest="`which "$COVERAGE"` run -a --rcfile=$TESTDIR/../.coveragerc \
$TESTDIR/run-doctests.py"
else
  [ -n "$PYTHON" ] || PYTHON="`which python3`"
  PYTHON="`command -v "$PYTHON" || echo "$PYTHON"`"
  alias cram="$PYTHON $TESTDIR/../scripts/cram --shell=$TESTSHELL"
  alias doctest="$PYTHON $TESTDIR/run-doctests.py"
fi
command -v md5 > /dev/null || alias md5=md5sum

# Copy in example tests
cp -R "$TESTDIR"/../examples .
find . -name '*.err' -exec rm '{}' \;
