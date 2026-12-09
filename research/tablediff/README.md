# research/tablediff

Scripts behind `crates/tablediff`'s gates.

- `oracle.py`: random old/new table pairs and their keyed diff by pandas
  (`merge(indicator=True)` on normalized key + occurrence, cell comparison of `both` rows).
  `gen --cases 500 --seed 1` wrote `crates/tablediff/tests/data/oracle-500.txt`;
  `check` re-derives it byte for byte (`make verify-full`, oracle drift); `make verify-full`
  also checks a fresh 10,000-case corpus (seed 2). Needs pandas (3.0.5 here).
- `bench_p8.py`: the Python baseline from `research/nondev/probes2/p8_tablediff.py` with a
  row count (`50000 500000`), best of 3.
