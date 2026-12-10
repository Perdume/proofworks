# research/simdoc

Scripts behind `crates/simdoc` (its `make verify` and `make verify-full`). None needs anything
outside the Python 3 standard library and node.

- `gen_tables.py`: writes `crates/simdoc/src/tables.rs` from Python's `unicodedata` (NFC
  tables, the letters and digits `str.isalnum` keeps, `str.lower`). `--check FILE` re-derives
  it and fails on any difference (`make verify-full`).
- `p25_corpus.py`: the P25 probe's generator (`research/nondev/probes8/p25_winnow.py`, same
  seed, same calls), written out as `crates/simdoc/tests/data/p25.tsv`: the assignment, 40
  essays, 30 planted copies with their normalized lengths. `--check FILE` re-derives it.
- `oracle.py BIN [N]`: simdoc against an independent Python implementation: normalization of
  N random strings (every assigned code point, jamo, combining marks, full width), the
  fingerprints of the P25 essays with the assignment excluded (FNV-1a 64 + fmix64, winnowing
  from the definition), and the shared-fingerprint count of every P25 pair.
- `wasmbench/`: a cdylib that exposes simdoc to node (not a workspace member, not shipped) and
  `bench.mjs`, which builds 200 essays of 5,000 characters with copied passages and times
  corpus, pairs and JSON in wasm32 (bound 2 s; `make verify`).
