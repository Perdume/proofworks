#!/usr/bin/env bash
# The cut functions of reference/languages.md (research/text-length-limits/cut/) against
# `textmeasure fit`: every text of samples.txt plus longer mixed texts, units utf8, utf16,
# code_points and graphemes, every limit from 0 to 40.
# Usage, from the repository root after `cargo build --release -p textmeasure`:
#   PATH=$PWD/target/release:$PATH bash research/text-length-limits/cut.sh
# Needs node 22, python3 (+ pip regex), java 21, go, php-intl; network for PyPI and the Go proxy.
set -u
ROOT=$PWD; HERE=$ROOT/research/text-length-limits; CUT=$HERE/cut
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
python3 -m venv "$W/venv" && "$W/venv/bin/pip" -q install 'regex==2026.12.8' >/dev/null 2>&1
( mkdir "$W/gomod" && cp "$CUT/cut.go" "$W/gomod/main.go" && cd "$W/gomod" && go mod init probe >/dev/null 2>&1 \
  && go get github.com/rivo/uniseg@v0.4.7 >/dev/null 2>&1 && go build -o "$W/cut-go" . )
python3 -I "$HERE/cut_cases.py" "$HERE/samples.txt" > "$W/cases"
echo "$(wc -l < "$W/cases") cases"
python3 -I "$HERE/cut_cases.py" --reference < "$W/cases" > "$W/ref"
run() {
  local name=$1; shift
  "$@" < "$W/cases" > "$W/$name" 2>"$W/$name.err" || { echo "$name: failed: $(head -c 300 "$W/$name.err")"; return; }
  python3 -I - "$W/cases" "$W/ref" "$W/$name" "$name" <<'PY'
import sys
cases, ref, got = (open(p).read().split("\n") for p in sys.argv[1:4])
diff = [(c, r, g) for c, r, g in zip(cases, ref, got) if r.strip() != g.strip()]
print(f"{sys.argv[4]}: {len(diff)} of {len([c for c in cases if c])} cuts differ from textmeasure fit")
texts = sorted({" ".join(c.split()[2:]) for c, r, g in diff})
if diff:
    print(f"  all in {len(texts)} text(s): " + "; ".join(t[:60] for t in texts))
for c, r, g in diff[:1]:
    print(f"  {c}\n    fit {r}\n    got {g}")
PY
}
run js node "$CUT/cut.js"
run python "$W/venv/bin/python3" -I "$CUT/cut.py"
cp "$CUT/Cut.java" "$W/" && run java env -u JAVA_TOOL_OPTIONS -u _JAVA_OPTIONS java "$W/Cut.java"
run go "$W/cut-go"
run php php "$CUT/cut.php"
