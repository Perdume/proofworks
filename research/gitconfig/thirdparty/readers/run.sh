#!/usr/bin/env bash
# Five other git-config readers against git, on gitconfig's differential
# corpus and on everyday scenarios (crates/gitconfig/FINDINGS.md §8).
#
#   libgit2 1.9.7 (git2 0.21.0, vendored)   gix-config 0.63.0
#   dulwich 1.2.22   GitPython 3.2.1          go-git v5.19.4
#
# Needs network (crates.io, PyPI, the Go module proxy), cargo, python3, go.
# Everything is built under $W (default /tmp/gitconfig-readers), outside
# the workspace: the zero-dependency rule keeps these sources as .txt here.
#
# Usage: ./run.sh > LOG.txt 2>&1
# Writes REPORT.txt (examples per class) next to this script and checks
# that ../../../../crates/gitconfig/tests/data/readers-divergent.txt is what
# this run measured.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../../.." && pwd)"
W="${W:-/tmp/gitconfig-readers}"
mkdir -p "$W/src" "$W/go/readers" "$W/out" "$W/scen" "$W/port"

sed "s|@REPO@|$repo|g" "$here/Cargo.toml.txt" > "$W/Cargo.toml"
sed "s|@REPO@|$repo|g" "$here/harness.rs.txt" > "$W/src/main.rs"
(cd "$W" && cargo build -q --release 2>&1 | grep -E '^(error|warning)' -A5 || true)
H="$W/target/release/gitconfig-readers"

[ -x "$W/py/bin/python" ] || python3 -m venv "$W/py"
PIP_DISABLE_PIP_VERSION_CHECK=1 "$W/py/bin/pip" install -q dulwich==1.2.22 GitPython==3.2.1
PY="$W/py/bin/python -I $here/pyreaders.py"

cp "$here/gogit-readers.go.txt" "$W/go/readers/main.go"
(cd "$W/go" && { [ -f go.mod ] || go mod init readers >/dev/null 2>&1; } \
  && go get github.com/go-git/go-git/v5@v5.19.4 >/dev/null 2>&1 \
  && go build -o "$W/gogit-readers" ./readers)

run_readers() { # DIR
  $PY dulwich "$1/docs.bin" "$1/dulwich.bin"
  $PY gitpython "$1/docs.bin" "$1/gitpython.bin"
  "$W/gogit-readers" "$1/docs.bin" "$1/gogit.bin"
}
compare() { # report|show DIR
  "$H" "$1" "$2" "dulwich 1.2.22=$2/dulwich.bin:valueless-true" \
    "GitPython 3.2.1=$2/gitpython.bin" "go-git v5.19.4=$2/gogit.bin"
}

echo "# $(date -u +%Y-%m-%dT%H:%M:%SZ) $(git --version), $(go version | cut -d' ' -f3), $(python3 --version)"
echo
echo "## Corpus: every file of gitconfig's differential corpus"
"$H" dump "$W/out"
run_readers "$W/out"
compare report "$W/out" | sed 's/^--- lint-silent/    lint-silent/'
cp "$W/out/REPORT.txt" "$here/REPORT.txt"
if cmp -s "$W/out/readers-divergent.txt" "$repo/crates/gitconfig/tests/data/readers-divergent.txt"; then
  echo "tests/data/readers-divergent.txt: reproduced byte for byte"
else
  echo "tests/data/readers-divergent.txt: DIFFERS from this run ($W/out/readers-divergent.txt)"
fi

echo
echo "## Portable writer: write_portable on every corpus file git reads, then the five libraries"
mkdir -p "$W/port"
"$H" portable-dump "$W/port" "$W/out" | grep -v '^LINT'
run_readers "$W/port"
compare report "$W/port" | grep '^===' | tee "$W/port/agree.txt"
{ cat "$W/port/portable.txt"
  sed -E 's/^=== (.*): agrees with git on ([0-9]+) of ([0-9]+)$/agree \2 \1/' "$W/port/agree.txt"
} > "$W/port/readers-portable.txt"
if cmp -s "$W/port/readers-portable.txt" "$repo/crates/gitconfig/tests/data/readers-portable.txt"; then
  echo "tests/data/readers-portable.txt: reproduced byte for byte"
else
  echo "tests/data/readers-portable.txt: DIFFERS from this run ($W/port/readers-portable.txt)"
fi

echo
echo "## Scenarios (scenarios/): the git 2.43 binary first, then each library against git; \"git:\" is the 2.45+ reading (2.43 turns unquoted tabs into spaces; a library matching either counts as same)"
for f in "$here"/scenarios/*.gitconfig; do
  printf '%s: ' "$(basename "$f")"
  GIT_CONFIG_NOSYSTEM=1 HOME=/nonexistent git config -f "$f" --list -z 2>&1 | tr '\0\n' '|=' || true
  echo
done
echo
"$H" pack "$W/scen" "$here"/scenarios/*.gitconfig
run_readers "$W/scen"
compare show "$W/scen"
