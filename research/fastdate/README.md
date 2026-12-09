# fastdate research files

Scripts behind `crates/fastdate`. None of them is part of the build; the crate
stays dependency-free.

| file | what it is |
|---|---|
| `probe_joffe_vs_hinnant.cpp`, `LOG_round2.txt` | the round-2 discovery probe (moved here from `research/round2/fastdate/`): every `int32` day count through Joffe's algorithm against Hinnant's, and their speed |
| `check_cert.py` | independent certificate checker in Python big integers. It shares no code with the Rust prover or checker: it walks the calendar for one era, enumerates the pieces with its own gallop and binary search, and recomputes the digest. `python3 check_cert.py ../../crates/fastdate/proofs/joffe64.cert` prints `PROVED` in about 7.5 s |
| `make_corpus.py` | the RFC 3339 and HTTP-date conformance corpora (`crates/fastdate/tests/data/*_corpus.tsv`). The labels come from validators written here from the RFC grammars, not from fastdate; the generator is seeded (20261209), so the files are reproducible |
| `joffe-series/` | OP-09, the rest of Joffe's date and time series: pinned sources and licences (`SOURCES.md`), the day-of-week table generator (`gen_dow.py`, `dow_functions.tsv`), the independent Python checker of `crates/fastdate/proofs/series64.cert` (`check_series64.py`, `PROVED` in about 1.2 s), and the C++ cross-check (`fetch.sh`, `xcheck_gen.py`, `leap_article.hpp`) |
| `oracle/` | the comparison harness: pinned chrono 0.4.45, jiff 0.2.46, time 0.3.55, humantime 2.4.0, httpdate 1.0.3, fasttime 0.3.0 (`Cargo.toml.txt`), and a Go program for `time.Parse`, `Time.UnmarshalText` and `net/http.ParseTime` (`conformance.go.txt`) |

## Reproduce

```sh
python3 research/fastdate/make_corpus.py crates/fastdate/tests/data   # rewrites the corpora (byte-identical)
research/fastdate/oracle/build.sh                 # needs crates.io and Go; builds in /tmp
make -C crates/fastdate oracle                    # digests unchanged + conformance tables
python3 research/fastdate/joffe-series/check_series64.py crates/fastdate/proofs/series64.cert
research/fastdate/joffe-series/fetch.sh           # needs GitHub and g++; C++ originals vs Rust
```

`fastdate-oracle digests` prints the SHA-256 of seven 1,000,000-value streams
(`crates/fastdate/tests/common/streams.rs`) formatted by chrono, jiff and
httpdate; `crates/fastdate/tests/data/oracle_digests.txt` is that output, and
`cargo test -p fastdate` checks fastdate against it offline.
`fastdate-oracle bench` gives the speed table in `crates/fastdate/FINDINGS.md`.
