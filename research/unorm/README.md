# research/unorm

Inputs and oracles of [`crates/unorm`](../../crates/unorm).

| File | What it does |
|---|---|
| `SOURCES.sha256`, `fetch.sh` | The UCD 18.0.0 files (and NormalizationTest 17.0.0) with their sha256; `fetch.sh DIR` downloads and checks them |
| `gen_tables.py DIR OUT` | Writes `crates/unorm/src/tables.rs`; stops unless the derived quick checks equal `DerivedNormalizationProps.txt` for every code point and the combining classes equal `DerivedCombiningClass.txt` |
| `make_test_data.py DIR OUT_DIR` | `tests/data/NormalizationTest.txt` (18.0.0 without comments); checks that every 17.0.0 line is in it |
| `oracle/cases.py DIR` | The 24,592 recorded oracle inputs, chosen from the UCD files only |
| `oracle/node_probe.js`, `oracle/py_probe.py` | Record Node (`String.prototype.normalize`, ICU) and CPython (`unicodedata`) answers into `tests/data/oracle-node.txt` / `oracle-python.txt` |
| `oracle/live.py BIN [N]` | Live sweep: every code point and N random strings against Node and CPython |
| `oracle/rust/` | `unicode-normalization` and ICU4X `icu_normalizer` comparison and speed harness (crates.io, exact versions; built in /tmp) |

`make oracle-drift.unorm` (from the repository root) re-runs `fetch.sh`, the
generators and both probes in a scratch tree and requires every committed file
to come out byte for byte. Decisions and numbers are in the crate's
[`README.md`](../../crates/unorm/README.md) and
[`FINDINGS.md`](../../crates/unorm/FINDINGS.md).

Decision recorded here (brief T2): Unicode **18.0.0**, not 17.0.0 as the brief
said. 18.0.0 is the current UCD (unicode.org `latest`), `idnaguard` in this
workspace already uses it, and the 17.0.0 conformance file is a strict subset
of the 18.0.0 one, so passing 18.0.0 passes 17.0.0 (and `make official-17`
runs the original 17.0.0 file as well).
