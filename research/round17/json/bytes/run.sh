#!/usr/bin/env bash
# Record again what each JSON reader makes of the documents in cases.py: a
# byte order mark, UTF-16 and UTF-32, bytes that are not UTF-8, and what
# follows the value (GAPS.md G29). Writes cases.json, b_go.tsv, b_py.tsv and
# b_node.tsv here, and crates/jsonguard/tests/data/bytes-record.tsv.
# `make oracle-drift.jsonguard` runs the same steps in a scratch copy and fails
# when any of those files would change (scripts/oracle-drift.sh; the Go,
# CPython and Node lines are pinned in scripts/oracle-pins.env).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
python3 -I cases.py
python3 -I probe.py
go run probe.go
node probe.js
python3 -I compare.py
