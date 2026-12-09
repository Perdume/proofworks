#!/bin/sh
# Download the pinned SQLite amalgamation into $1 (default: a temp dir) and check
# the SHA3-256 published on sqlite.org/download.html and the SHA-256 of the
# unpacked sqlite3.c. Prints the path of sqlite3.c. Exit 2 when offline.
set -eu
VER=3550000
ZIP_SHA3=d1ae05ff834bde94ce8d795034d3727ea12fae09711b96703539ba580b824214
C_SHA256=d16663a4682aed21b2e595c68d94758b94c1efba655636093cf18f12b4c1df5a
DIR=${1:-${TMPDIR:-/tmp}/floatproof-sqlite}
mkdir -p "$DIR"
if [ ! -f "$DIR/sqlite-amalgamation-$VER/sqlite3.c" ]; then
  if ! curl -sSf -m 120 -o "$DIR/a.zip" "https://sqlite.org/2026/sqlite-amalgamation-$VER.zip"; then
    echo "fetch.sh: cannot download sqlite-amalgamation-$VER.zip" >&2; exit 2
  fi
  got=$(python3 -I -c 'import hashlib,sys;print(hashlib.sha3_256(open(sys.argv[1],"rb").read()).hexdigest())' "$DIR/a.zip")
  [ "$got" = "$ZIP_SHA3" ] || { echo "fetch.sh: zip SHA3 $got != $ZIP_SHA3" >&2; exit 1; }
  (cd "$DIR" && python3 -I -c 'import zipfile,sys;zipfile.ZipFile(sys.argv[1]).extractall(".")' a.zip)
fi
echo "$C_SHA256  $DIR/sqlite-amalgamation-$VER/sqlite3.c" | sha256sum -c --quiet
echo "$DIR/sqlite-amalgamation-$VER/sqlite3.c"
