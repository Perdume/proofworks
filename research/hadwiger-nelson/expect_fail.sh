#!/bin/sh
# Run a command that must fail (exit non-zero). Used by negative gate checks.
if "$@" > /dev/null 2>&1; then
  echo "expected failure, but this succeeded: $*" >&2
  exit 1
fi
echo "ok (rejected as expected): $*"
