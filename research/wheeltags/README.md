# research/wheeltags

Oracle and corpora for `crates/wheeltags` (SELECTION-2.md §4, brief P2).

| file | what |
|---|---|
| `requirements.txt` | the oracle: `packaging==26.3`, `pip==26.3` (installed into a venv by `scripts/oracle-drift.sh`) |
| `gen.py` | runs the oracle and writes `crates/wheeltags/tests/data/*.tsv` and `crates/wheeltags/src/unicode.rs` |
| `pypi_wheels.txt` | 2,935 real wheel file names from 79 PyPI projects: the first file for each distinct tag string (2,336) plus every odd-looking name |
| `fetch_filenames.py` | one-off script that built `pypi_wheels.txt` from the PyPI JSON API (not re-run by the drift check, so the corpus stays fixed) |

Labels come only from `packaging` and pip. The Rust crate never labels anything.

| output | oracle call |
|---|---|
| `versions.tsv` | `packaging.version.Version` (normalized form, validity, sort order) |
| `filenames.tsv` | `packaging.utils.parse_wheel_filename` over the PyPI names plus mutations |
| `platforms.tsv` | `packaging.tags` platform lists: `_linux_platforms` with glibc/musl patched, `mac_platforms`, `ios_platforms`, `android_platforms` |
| `tags.tsv` | `cpython_tags` / `generic_tags` + `compatible_tags` for 525 machines, and pip's `get_supported()` for 322 `--platform`/`--python-version`/`--implementation`/`--abi` sets |
| `check.tsv` | every PyPI tag string against 34 environments (installable, best tag, rank) |
| `pip.tsv`, `pip_e2e.tsv` | `pip install --dry-run --no-index --find-links --only-binary=:all: --report` on tiny built wheels: which file pip really picks |
| `src/unicode.rs` | CPython 3.13 `str.isalnum`/`isidentifier`/`isdecimal`/`isspace`/`lower` tables (Unicode 15.1), needed for byte-exact name and version parsing |

## Reproduce

```sh
python3 -m venv /tmp/wtv && /tmp/wtv/bin/pip install -r research/wheeltags/requirements.txt
cd research/wheeltags && /tmp/wtv/bin/python -I gen.py      # CPython 3.13, about 15 s
```

`make oracle-drift.wheeltags` does the same in a cached venv and requires every
output to equal the committed file byte for byte.
