#!/usr/bin/env bash
# The two servers the fuzzers ask, pinned in research/textmeasure/platforms/db/images.txt.
#
#   research/sqltwin/fuzz/servers.sh up      start them and make the scratch database (about a minute)
#   research/sqltwin/fuzz/servers.sh down    remove them
#
# Needs a Docker daemon (`dockerd &` where none runs) and about 4 GB of images. Settings the
# comparison relies on: Oracle AL32UTF8 with NLS_SORT=BINARY (its default); PostgreSQL with
# collation C (order by code point), character classes of en_US.utf8, and time zone UTC.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
image() { awk -v e="$1" '!/^#/ && $1 == e { print $2 }' "$here/../../textmeasure/platforms/db/images.txt"; }
case ${1:-up} in
  down)
    docker rm -f fz-ora fz-pg > /dev/null
    ;;
  up)
    docker run -d --name fz-ora -p 127.0.0.1:1521:1521 -e ORACLE_PASSWORD=pw -e APP_USER=fz -e APP_USER_PASSWORD=pw "$(image oracle)" > /dev/null
    docker run -d --name fz-pg -p 127.0.0.1:5432:5432 -e POSTGRES_PASSWORD=pw "$(image postgres)" \
      -c fsync=off -c synchronous_commit=off -c full_page_writes=off -c timezone=UTC > /dev/null
    ready() {
      for _ in $(seq 1 120); do
        if "$@" > /dev/null 2>&1 && sleep 2 && "$@" > /dev/null 2>&1; then return 0; fi
        sleep 2
      done
      echo "servers.sh: no answer from: $*" >&2
      exit 1
    }
    ready docker exec fz-pg psql -h 127.0.0.1 -U postgres -c 'SELECT 1'
    docker exec fz-pg psql -q -U postgres -c "CREATE DATABASE fz TEMPLATE template0 ENCODING 'UTF8' LC_COLLATE 'C' LC_CTYPE 'en_US.utf8'"
    ready sh -c "echo 'SELECT 1 FROM dual;' | docker exec -i fz-ora sqlplus -s -l fz/pw@localhost/FREEPDB1 | grep -qE '^[[:space:]]*1\$'"
    ;;
  *)
    echo "usage: servers.sh up|down" >&2
    exit 2
    ;;
esac
