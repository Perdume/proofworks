#!/usr/bin/env bash
# What the bytes-to-text step of each JSON reader does: a byte order mark,
# UTF-16 and UTF-32, bytes that are not UTF-8, and what follows the value.
# Writes RESULTS.txt next to this file. Not part of oracle-drift: this is the
# measurement behind GAPS.md G27, kept so that it can be run again.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
tmp="$(mktemp -d)"
python3 -I cases.py > "$tmp/cases.json"
{
  echo "# $(python3 -c 'import platform; print("CPython", platform.python_version())'), $(go version | cut -d' ' -f3), Node $(node --version)"
  echo "# python: json.loads(bytes) | json.loads(bytes.decode()) | json.loads(bytes.decode(errors=replace))"
  python3 -I probe.py "$tmp/cases.json"
  echo "# go: json.Unmarshal | json.NewDecoder(...).Decode"
  go run probe.go "$tmp/cases.json"
  echo "# node: JSON.parse(buffer) | JSON.parse(new TextDecoder(utf-8, fatal, ignoreBOM).decode(buffer)) | await new Response(buffer).json()"
  node probe.js "$tmp/cases.json"
} > RESULTS.txt
echo "wrote RESULTS.txt ($(wc -l < RESULTS.txt) lines)"
