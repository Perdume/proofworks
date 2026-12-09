# Test data provenance

| file | derived from | license |
|---|---|---|
| `wpt-urltestdata.tsv` | WPT `url/resources/urltestdata.json` (sha256 `b0e70aba…13f`) and `urltestdata-javascript-only.json` (`a8190440…fdb2`) | web-platform-tests, 3-Clause BSD |
| `wpt-idna.tsv` | WPT `url/resources/IdnaTestV2.json` (`84de621e…8b76`) and `toascii.json` (`644eba9d…470f`) | web-platform-tests, 3-Clause BSD |
| `uts46-conformance.tsv` | Unicode 18.0.0 `idna/IdnaTestV2.txt` (`0236b75c…1fde`) | Unicode License v3 |
| `oracle-record.tsv` | inputs from `research/urlguard/gen_inputs.py` (WPT inputs, `payloads.txt`, seeded random), readings of node v22.23.5, go1.24.7 `net/url`, CPython 3.13.18 `urllib.parse` | this repository |

`src/tables.rs` is generated from the Unicode 18.0.0 Character Database and
UTS #46 data files (Unicode License v3, © Unicode, Inc.). Full pins are in
`research/urlguard/gen_tables.py` and `gen_corpus.py`.
