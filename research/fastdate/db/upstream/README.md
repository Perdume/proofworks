# Upstream excerpts

Cut by `../extract.py` from the pinned releases; each piece is headed by the file and
line range it came from and is otherwise unchanged. They keep their projects' licenses,
not this repository's:

| folder | release | license |
|---|---|---|
| `postgres/` | PostgreSQL 19.0 | PostgreSQL License (`postgres/COPYRIGHT`) |
| `sqlite/` | SQLite 3.55.0 | public domain (<https://sqlite.org/copyright.html>) |
| `duckdb/` | DuckDB 2.0.1 | MIT (`duckdb/LICENSE`) |
| `mariadb/` | MariaDB 13.1.2 | GPL-2.0 (`mariadb/COPYING`) |

They are research inputs for the harness in `../harness`, compiled only there. No crate
in this repository includes or links them. `SHA256SUMS` covers the excerpts and the
shims; `make -C crates/fastdate db` checks it.
