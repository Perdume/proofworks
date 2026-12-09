# research/mdparse

Pinned sources and oracles behind `crates/mdparse` (see its README for what they check).

| File | What it is |
|---|---|
| `SOURCES.sha256` | Every upstream file with its SHA-256 and URL: CommonMark 0.31.2 `spec.json`; cmark-gfm `spec.txt`, `extensions.txt`, `regression.txt` at commit 7fe8904; Unicode 17.0 `UnicodeData.txt` and `CaseFolding.txt`; WHATWG `entities.json`; the CJK-friendly amendment's `ranges.md` and `specification.md` at commit e934489 |
| `fetch.sh [DIR]` | Downloads them (default `/tmp/mdparse-data`) and fails on any hash mismatch |
| `gen_tables.py DATA OUT` | Writes `src/tables/{punct,casefold,entities,cjk}.rs`; deterministic |
| `oracle/` | `package.json` + `package-lock.json` (exact versions for `npm ci`): markdown-it 15.0.3, markdown-it-cjk-friendly 3.0.0, commonmark 0.31.2. `cjk_oracle.mjs` and `commonmark_oracle.mjs` print the corpora in `crates/mdparse/tests/data` (fixed seeds) |

From `crates/mdparse`: `make verify-full` re-runs all of it and compares byte for byte;
`make tables` and `make oracles` regenerate.

The specification files copied into `crates/mdparse/tests/data` are licensed by their
authors under CC BY-SA 4.0 (CommonMark spec, John MacFarlane; GFM spec, GitHub); they are
kept unmodified as test data.
