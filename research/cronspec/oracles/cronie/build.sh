#!/bin/sh
# Build the cronie oracle: cronie's own entry.c (load_entry and the field
# parser) plus three helpers copied out of misc.c at build time, linked with
# harness.c, which replays crond's minute loop (cron.c main/find_jobs).
# cronie is GPL; its source is fetched here and never committed.
#
#   CRONIE_SRC  checkout to use (default /tmp/r2/cronie, cloned if missing)
#   OUT         output directory (default /tmp/r2/bin)
set -eu
COMMIT=57c29130afadfd43841d06f5fc88ab3b4c091128
HERE=$(cd "$(dirname "$0")" && pwd)
SRC=${CRONIE_SRC:-/tmp/r2/cronie}
OUT=${OUT:-/tmp/r2/bin}
if [ ! -d "$SRC/.git" ]; then
  git clone -q https://github.com/cronie-crond/cronie.git "$SRC"
fi
if ! git -C "$SRC" cat-file -e "$COMMIT^{commit}" 2>/dev/null; then
  git -C "$SRC" fetch -q origin "$COMMIT" || git -C "$SRC" fetch -q --unshallow origin
fi
git -C "$SRC" -c advice.detachedHead=false checkout -q "$COMMIT"
B="$OUT/cronie-build"
mkdir -p "$B"
# Minimal generated headers (normally written by ./configure).
printf '#define _GNU_SOURCE 1\n#define HAVE_STDINT_H 1\n#define DEBUGGING 1\n' > "$B/config.h"
printf '#define CRONDIR "/var/spool/cron"\n#define SYSCRONTAB "/etc/crontab"\n#define SYS_CROND_DIR "/etc/cron.d"\n#define SYSCONFDIR "/etc"\n' > "$B/cron-paths.h"
# get_char, unget_char, get_string, get_gmtoff: verbatim from misc.c.
{
  printf '#include "config.h"\n#include <stdio.h>\n#include <string.h>\n#include <time.h>\n#include "globals.h"\n#include "funcs.h"\n#include "macros.h"\n'
  for f in 'int get_char' 'void unget_char' 'int get_string' 'long get_gmtoff'; do
    awk -v f="$f" 'index($0, f "(") == 1 { p = 1 } p { print } p && /^}/ { exit }' "$SRC/src/misc.c"
  done
} > "$B/misc_part.c"
for f in get_char unget_char get_string get_gmtoff; do
  grep -q "$f(" "$B/misc_part.c" || { echo "build.sh: $f not found in misc.c" >&2; exit 1; }
done
cc -O2 -w -I"$B" -I"$SRC/src" -I"$SRC" -o "$OUT/cronie_oracle" "$HERE/harness.c" "$SRC/src/entry.c" "$B/misc_part.c"
echo "built $OUT/cronie_oracle from cronie $COMMIT"
