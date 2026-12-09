# fname research scripts

- `SOURCES.sha256`, `fetch.sh`: the pinned Unicode 17.0.0 files (UnicodeData.txt,
  DerivedNormalizationProps.txt, NormalizationTest.txt). `bash fetch.sh /tmp/fname-data`
  downloads them and checks the hashes.
- `gen_tables.py DATA OUT`: writes `crates/fname/src/tables.rs` (canonical combining
  classes, NFC quick check, canonical decompositions, primary composites). Only the
  canonical forms; the compatibility data is left out to keep the WASM small. Cross-checks
  its derivation against the published NFD_QC property. `make tables-check` diffs a fresh run.
- `oracle_win.py DUMP`: compares fname's Windows verdict with Python 3.13's
  `ntpath._isreservedname` (the check behind `os.path.isreserved`). Run with `python3 -I`.
- `oracle_norm.mjs OUT [COUNT] [SEED]`: NFC and NFD from Node's ICU for every scalar value and
  random strings, for the gate's `node_norm` test.
