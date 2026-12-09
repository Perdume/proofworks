#!/usr/bin/env bash
# Database column oracle: start the four servers pinned in images.txt, insert
# every case of cases.py into each column type and write db_<engine>.txt.
# Needs a Docker daemon and about 4 GB of images; Oracle takes a few minutes
# to start.
#
#   research/textmeasure/platforms/db/run.sh [OUT_DIR]   (default: crates/textmeasure/tests/data)
#   KEEP=1 ... leaves the containers running.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/../../../../crates/textmeasure/tests/data}
image() { awk -v e="$1" '!/^#/ && $1 == e { print $2 }' "$here/images.txt"; }
names=(tm-mysql tm-pg tm-mssql tm-ora)
cleanup() { [ "${KEEP:-}" = 1 ] || docker rm -f "${names[@]}" > /dev/null 2>&1 || true; }
trap cleanup EXIT
docker rm -f "${names[@]}" > /dev/null 2>&1 || true
docker run -d --name tm-mysql -e MYSQL_ROOT_PASSWORD=pw -e MYSQL_DATABASE=t "$(image mysql)" > /dev/null
docker run -d --name tm-pg -e POSTGRES_PASSWORD=pw "$(image postgres)" > /dev/null
docker run -d --name tm-mssql -e ACCEPT_EULA=Y -e 'MSSQL_SA_PASSWORD=Pw12345!Strong' "$(image sqlserver)" > /dev/null
docker run -d --name tm-ora -e ORACLE_PASSWORD=pw "$(image oracle)" > /dev/null

# Wait until a query answers twice in a row (the MySQL and PostgreSQL images
# restart their server once after initializing).
ready() {
  local name=$1; shift
  for _ in $(seq 1 120); do
    if "$@" > /dev/null 2>&1 && sleep 3 && "$@" > /dev/null 2>&1; then return 0; fi
    sleep 5
  done
  echo "run.sh: $name did not start" >&2
  exit 1
}
ready mysql docker exec tm-mysql mysql -uroot -ppw -e 'SELECT 1' t
ready postgres docker exec tm-pg psql -U postgres -c 'SELECT 1'
ready sqlserver docker exec tm-mssql /opt/mssql-tools18/bin/sqlcmd -C -S localhost -U sa -P 'Pw12345!Strong' -b -Q 'SELECT 1'
ready oracle sh -c "echo 'SELECT 1 FROM dual;' | docker exec -i tm-ora sqlplus -s -l system/pw@localhost/FREEPDB1 | grep -qE '^[[:space:]]*1$'"

cases=$(mktemp)
python3 -I "$here/cases.py" 29 > "$cases"
python3 -I "$here/run.py" mysql tm-mysql < "$cases" > "$out/db_mysql.txt"
python3 -I "$here/run.py" postgres tm-pg < "$cases" > "$out/db_postgres.txt"
python3 -I "$here/run.py" sqlserver tm-mssql < "$cases" > "$out/db_sqlserver.txt"
python3 -I "$here/run.py" oracle tm-ora < "$cases" > "$out/db_oracle.txt"
rm -f "$cases"
wc -l "$out"/db_*.txt
