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
| `gen_idna2008.py` | idna 3.20 PVALID/CONTEXTJ/CONTEXTO, joining types and scripts + CPython 3.13 bidi class, category M and virama → `src/models/idna2008_tables.rs` |
| `gen_idna_inputs.py` | IDNA inputs for urllib3/requests: every WPT and Unicode IDNA test string as a host, plus random hosts aimed at each IDNA 2008 rule (seeded) |
| `record.py` | run the real parsers over inputs and write `tests/data/oracle-record.tsv` |
| `record_idna.py` | run real urllib3/requests over the IDNA inputs and write `tests/data/pyclients-idna-record.tsv` |
| `oracles/` | the runners: `node_oracle.js` (node 22 `URL`), `go/main.go` (go1.24.7 `net/url`), `py_oracle.py` (CPython 3.13.18 `urllib.parse`), `pyclients_oracle.py` (urllib3 2.8.0 `parse_url`, and requests 2.34.2 with `socket.getaddrinfo` replaced by a recording stub that raises, so nothing is sent), shared escaping in `esc.py` |
| `check_generated.sh` | regenerate everything above and require byte-identical files |

`py_oracle.py` runs isolated (`python3 -I`); the urllib3/requests scripts
need the user site where those packages live (`python3 -E -P`).

Reproduce the record from scratch:

```sh
research/urlguard/fetch.sh /tmp/urlguard-dl
python3 research/urlguard/gen_inputs.py /tmp/urlguard-dl/urltestdata.json \
  /tmp/urlguard-dl/urltestdata-javascript-only.json /tmp/inputs.tsv 20000 1
python3 research/urlguard/record.py /tmp/inputs.tsv crates/urlguard/tests/data/oracle-record.tsv
python3 -E -P research/urlguard/gen_idna_inputs.py crates/urlguard /tmp/idna-inputs.tsv 12000 1
python3 research/urlguard/record_idna.py /tmp/idna-inputs.tsv crates/urlguard/tests/data/pyclients-idna-record.tsv
```

Why Unicode 18.0.0 and not node's 17.0: the WPT IDNA tests are generated
from Unicode 18 (they use the Small Seal block, new in 18.0), and the URL
Standard follows the latest UTS #46.
