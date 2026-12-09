# research/drawproof

Scripts behind `crates/drawproof`'s gates. All need only Python 3 (3.13 here, `unicodedata`
15.1.0) and run with `python3 -I`.

- `drawproof_ref.py`: the reference implementation of SPEC.md in plain Python (`hashlib`
  for SHA-256, `unicodedata` for NFC), written from the spec, not from the Rust code.
  `python3 drawproof_ref.py verify RECORD` re-runs a record.
- `oracle.py`: random inputs from a SplitMix64 stream that `tests/common/mod.rs` repeats step
  for step, and their outputs from `hashlib`, `unicodedata` and `drawproof_ref.py`.
  `sha256 --cases 100000 --seed 1`, `nfc --cases 100000 --seed 1` and
  `draws --cases 10000 --seed 1` wrote `crates/drawproof/tests/data/*.txt` (SHA-256 per block
  of cases); `check tests/data` re-derives them byte for byte (`make verify-full`), and
  `--per-case` with seed 2 gives the fresh case-by-case corpora of `make verify-full`.
- `gen_tables.py`: writes `crates/drawproof/src/nfc_tables.rs` (combining classes, canonical
  decompositions, primary composites) from `unicodedata`; `--check` re-derives it.
- `vectors.py`: SPEC.md's example records and stream trace, made by `drawproof_ref.py`;
  `--write SPEC.md` fills them in, `--check SPEC.md` re-derives them.

The bias the engine avoids is measured in `research/nondev/probes3/p12_draw.py` (first byte
of SHA-256 modulo 100 over 256,000 draws: 0-55 drawn about 2,993 times each, 56-99 about
2,008).
