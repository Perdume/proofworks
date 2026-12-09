#!/usr/bin/env bash
# Write the Python fixture lockfiles of old/ and new/ into OUT_DIR:
#   uv-{old,new}.lock      uv lock
#   poetry-{old,new}.lock  poetry lock
#   pdm-{old,new}.lock     pdm lock -G :all (the default group, dev and the fast extra)
#   pip-{old,new}.txt      uv pip compile --generate-hashes --universal (pip-compile's format)
# with the uv, poetry and pdm pinned in requirements.txt on PATH. The files are
# test inputs (the index moves), committed under crates/lockdiff/tests/data/python.
set -euo pipefail
OUT="$(mkdir -p "${1:?usage: generate.sh OUT_DIR}" && cd "$1" && pwd)"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CUTOFF=2026-12-01T00:00:00Z
for v in old new; do
  w="$(mktemp -d)"
  cp "$HERE/$v/pyproject.toml" "$HERE/$v/requirements.in" "$w/"
  (cd "$w" && uv lock -q --exclude-newer "$CUTOFF" && cp uv.lock "$OUT/uv-$v.lock")
  (cd "$w" && poetry lock -q && cp poetry.lock "$OUT/poetry-$v.lock")
  (cd "$w" && pdm lock -q -G :all && cp pdm.lock "$OUT/pdm-$v.lock")
  (cd "$w" && uv pip compile -q --generate-hashes --universal --exclude-newer "$CUTOFF" \
      --python-version 3.9 requirements.in -o requirements.txt \
    && cp requirements.txt "$OUT/pip-$v.txt")
  rm -rf "$w"
done
