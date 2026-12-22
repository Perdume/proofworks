#!/usr/bin/env bash
# Start the databases the corpus is checked against (images.txt pins them by
# digest) and create the database `sqltwin` with collation C in PostgreSQL.
#
#   research/sqltwin/tools/up.sh          start (Oracle takes about a minute)
#   research/sqltwin/tools/up.sh down     remove the containers
#
# Needs a Docker daemon and about 3 GB of images.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
image() { awk -v e="$1" '!/^#/ && $1 == e { print $2 }' "$here/images.txt"; }
if [ "${1:-}" = down ]; then
  docker rm -f st-ora st-pg > /dev/null 2>&1 || true
  exit 0
fi
docker start st-ora > /dev/null 2>&1 ||
  docker run -d --name st-ora -p 127.0.0.1:1521:1521 -e ORACLE_PASSWORD=pw "$(image oracle)" > /dev/null
docker start st-pg > /dev/null 2>&1 ||
  docker run -d --name st-pg -p 127.0.0.1:5432:5432 -e POSTGRES_PASSWORD=pw "$(image postgres)" > /dev/null
ready() {
  local name=$1; shift
  for _ in $(seq 1 120); do
    if "$@" > /dev/null 2>&1 && sleep 1 && "$@" > /dev/null 2>&1; then return 0; fi
    sleep 2
  done
  echo "up.sh: $name did not start" >&2
  exit 1
}
ready postgres docker exec st-pg psql -U postgres -c 'SELECT 1'
docker exec st-pg psql -U postgres -tAc "SELECT 1 FROM pg_database WHERE datname = 'sqltwin'" | grep -q 1 ||
  docker exec st-pg psql -U postgres -qc \
    "CREATE DATABASE sqltwin TEMPLATE template0 ENCODING 'UTF8' LC_COLLATE 'C' LC_CTYPE 'en_US.utf8'"
ready oracle sh -c "echo 'SELECT 1 FROM dual;' | docker exec -i st-ora sqlplus -s -l system/pw@localhost/FREEPDB1 | grep -qE '^[[:space:]]*1\$'"
echo "up.sh: ready"
