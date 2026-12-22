# Database date conversions, checked on every input (OP-18)

The functions PostgreSQL, SQLite, DuckDB and MariaDB use to turn a day count into
(year, month, day) and back, compiled from their release sources and run on every
input of their ranges against fastdate's proved kernel. Results: [`RESULTS.md`](RESULTS.md).

| file | what it is |
|---|---|
| `extract.py` | downloads the pinned releases (SHA-256 checked), cuts the named functions, macros and tables out of the original files, byte for byte, into `upstream/<db>/excerpt.*`. `--check` re-cuts them and compares with the committed files |
| `upstream/` | the excerpts, each piece headed by its file and line range, with the project's license file (PostgreSQL License, DuckDB MIT, MariaDB GPL-2.0; SQLite is public domain) |
| `shim/` | the few types and helpers each excerpt refers to (written from the projects' headers), plus C entry points for the harness. Nothing in them computes a date |
| `harness/` | the Rust harness (`main.rs`, `build.rs`, `Cargo.toml.txt`). It builds outside the workspace, with fastdate as its only dependency and no crates.io access |
| `build.sh` | builds the harness in `/tmp/fastdate-db` (`--ubsan`: also `/tmp/fastdate-db-ubsan`; `--gxx`: DuckDB built with g++ in `/tmp/fastdate-db-gxx`) |
| `product_check.py` | asks the real databases the same questions in SQL (needs a PostgreSQL server, the `sqlite3` CLI and the `duckdb` Python module) |
| `results/` | `full.txt` (every input), `quick.txt` (boundary windows + stride sample, what `make verify` reruns), `product.txt` (the SQL comparison) |

Compiler flags follow each project's release build: PostgreSQL `-O2 -fwrapv
-fexcess-precision=standard -fno-strict-aliasing`, SQLite and MariaDB `-O2`, DuckDB
`-O3 -DNDEBUG` (assertions off, as in release). The C files are compiled as
`-std=gnu17` and DuckDB as `-std=c++17`, so a compiler with a newer default (gcc 15
reads C as C23, where the MariaDB shim's `typedef char bool` is an error) builds the
same code. DuckDB is compiled with clang++ by
default because clang turns `Date::ExtractYearOffset`'s 400-year loops into a
closed form; with g++ the same code runs the loops and the full run takes much
longer. `build.sh --gxx` builds that variant; its full output is identical.

## Reproduce

```sh
research/fastdate/db/build.sh
/tmp/fastdate-db/target/release/fastdate-db quick | diff - research/fastdate/db/results/quick.txt
/tmp/fastdate-db/target/release/fastdate-db full  | diff - research/fastdate/db/results/full.txt   # minutes
make -C crates/fastdate verify        # includes the quick rerun and the hash of results/full.txt
make -C crates/fastdate verify-full   # includes the full rerun
python3 research/fastdate/db/extract.py --check   # needs network: excerpts == the releases
/tmp/fastdate-db/target/release/fastdate-db sample 3000 > /tmp/sample.tsv
python3 research/fastdate/db/product_check.py /tmp/sample.tsv --sqlite /path/to/sqlite3-3.55.0
# undefined behaviour: every file with -fsanitize=undefined, PostgreSQL without -fwrapv,
# DuckDB with clang++ (g++ under UBSan runs the 400-year loops, hours per pass)
FASTDATE_DB_CXX=clang++ research/fastdate/db/build.sh --ubsan
/tmp/fastdate-db-ubsan/target/release/fastdate-db full > /tmp/ubsan.txt 2> /tmp/ubsan.err
diff /tmp/ubsan.txt research/fastdate/db/results/full.txt; grep 'runtime error' /tmp/ubsan.err
```
