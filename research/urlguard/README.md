# urlguard research scripts

Generators and oracle runners behind `crates/urlguard`. The crate's
`make verify-full` runs all of them; nothing here is needed for `make verify`.

| file | what |
|---|---|
| `fetch.sh` | download the pinned upstream inputs (Unicode 18.0.0 UCD + UTS #46 data, WPT `url/resources`) |
| `gen_tables.py` | Unicode tables → `src/tables.rs`; CPython 3.13 case-mapping / NFKC tables → `src/models/py_tables.rs` (sha256-pinned inputs) |
| `gen_corpus.py` | WPT and Unicode suites → `tests/data/wpt-urltestdata.tsv`, `wpt-idna.tsv`, `uts46-conformance.tsv` |
| `gen_inputs.py` | differential inputs: every absolute WPT input, `payloads.txt`, random authority mutations, canonical URLs and one-edit near misses (seeded) |
| `payloads.txt` | 156 classic SSRF / URL-confusion payloads (escaped like the TSVs) |
| `record.py` | run the real parsers over inputs and write `tests/data/oracle-record.tsv` |
| `oracles/` | the runners: `node_oracle.js` (node 22 `URL`), `go/main.go` (go1.24.7 `net/url`), `py_oracle.py` (CPython 3.13.18 `urllib.parse`), shared escaping in `esc.py` |
| `check_generated.sh` | regenerate everything above and require byte-identical files |

Reproduce the record from scratch:

```sh
research/urlguard/fetch.sh /tmp/urlguard-dl
python3 research/urlguard/gen_inputs.py /tmp/urlguard-dl/urltestdata.json \
  /tmp/urlguard-dl/urltestdata-javascript-only.json /tmp/inputs.tsv 20000 1
python3 research/urlguard/record.py /tmp/inputs.tsv crates/urlguard/tests/data/oracle-record.tsv
```

Why Unicode 18.0.0 and not node's 17.0: the WPT IDNA tests are generated
from Unicode 18 (they use the Small Seal block, new in 18.0), and the URL
Standard follows the latest UTS #46.
