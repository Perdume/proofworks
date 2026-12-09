#!/bin/sh
# Re-record recorded.tsv: every case of cases.tsv rendered at every instant of
# instants.txt, in UTC and Asia/Seoul, by moment, dayjs and Luxon (npm ci from
# package-lock.json), Go time.Format, PHP DateTimeImmutable::format and
# PostgreSQL to_char; and weekrules.txt, java.time's week rules per locale
# (WeekRules.java). Needs node, go, php, java and the PostgreSQL server
# binaries (initdb, pg_ctl; run as root it uses the postgres account).
#
#   research/date-format-strings/record.sh            # rewrite recorded.tsv
#   research/date-format-strings/record.sh --check    # compare, exit 1 on a difference
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
pgbin=$(ls -d /usr/lib/postgresql/*/bin 2>/dev/null | sort -V | tail -n 1)
cleanup() {
    [ -f "$work/pg/postmaster.pid" ] && as_pg "$pgbin/pg_ctl" -D "$work/pg" -m immediate stop >/dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT
as_pg() { if [ "$(id -u)" = 0 ]; then runuser -u postgres -- "$@"; else "$@"; fi; }

cp "$here/package.json" "$here/package-lock.json" "$work/"
(cd "$work" && npm ci --ignore-scripts --no-audit --no-fund >/dev/null)

out="$work/recorded.tsv"
{
    printf '# dialect\tzone\tinstant\tpattern\toutput\n'
    printf '# node %s, moment %s, dayjs %s, luxon %s, %s, PHP %s, %s\n' \
        "$(node --version)" \
        "$(node -p "require('$work/node_modules/moment/package.json').version")" \
        "$(node -p "require('$work/node_modules/dayjs/package.json').version")" \
        "$(node -p "require('$work/node_modules/luxon/package.json').version")" \
        "$(GOTOOLCHAIN=local go env GOVERSION)" \
        "$(php -r 'echo PHP_VERSION;')" \
        "$("$pgbin/postgres" --version)"
    for tz in UTC Asia/Seoul; do
        TZ=$tz NODE_PATH="$work/node_modules" node "$here/probe.js" "$here"
        (cd "$here" && TZ=$tz GOTOOLCHAIN=local go run probe.go "$here")
        TZ=$tz php "$here/probe.php" "$here"
    done
} >"$out"

mkdir "$work/pg"
[ "$(id -u)" = 0 ] && chown -R postgres "$work" && chmod 755 "$work"
as_pg "$pgbin/initdb" -D "$work/pg" -A trust -U postgres --no-locale -E UTF8 >/dev/null
as_pg "$pgbin/pg_ctl" -D "$work/pg" -o "-k $work/pg -c listen_addresses=''" -w start >/dev/null
python3 "$here/probe_pg.py" "$here" >"$work/probe.sql"
psql -h "$work/pg" -U postgres -X -q -At -F "$(printf '\t')" -f "$work/probe.sql" >>"$out"

java "$here/WeekRules.java" 2>/dev/null >"$work/weekrules.txt"

if [ "${1:-}" = --check ]; then
    diff -u "$here/recorded.tsv" "$out" && diff -u "$here/weekrules.txt" "$work/weekrules.txt" && echo VERIFIED
else
    cp "$out" "$here/recorded.tsv"
    cp "$work/weekrules.txt" "$here/weekrules.txt"
    echo "recorded.tsv: $(grep -vc '^#' "$here/recorded.tsv") outputs; weekrules.txt: $(grep -vc '^#' "$here/weekrules.txt") locales"
fi
