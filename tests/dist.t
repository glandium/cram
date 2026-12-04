Skip this test if check-manifest isn't available:

  $ command -v check-manifest > /dev/null || exit 80

Confirm that the legacy Python source distribution includes its files:

  $ check-manifest "$TESTDIR/.."
  lists of files in version control and sdist match
