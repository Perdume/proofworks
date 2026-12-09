# yamlguard research: suite vendoring, parser oracles, differential record, reader models

Everything here runs only in `make -C crates/yamlguard verify-full`,
`make oracle-drift.yamlguard` or by hand; the quick gate reads the checked-in
results (`crates/yamlguard/suite`, `crates/yamlguard/tests/data`).

| path | what |
|---|---|
| `vendor.py` | copies the test files of a yaml-test-suite checkout into `crates/yamlguard/suite/yaml-test-suite` and writes `suite/MANIFEST` (sha256 per file) |
| `oracles/install.sh` | builds / installs the three pinned parsers below (git, cmake, a C compiler, node + npm; network on the first run) |
| `oracles/pins.env` | libfyaml and reference parser commits |
| `oracles/node/` | `package.json` + `package-lock.json`: eemeli/yaml 2.9.1, ingy-prelude 0.0.4 (the reference parser's one dependency) |
| `oracles/ref_batch.js`, `oracles/js_batch.js` | batch drivers: paths on stdin, yaml-test-suite events (or `ERROR` / `CRASH`) per path |
| `diff/mutate.py` | deterministic mutants of the suite inputs (seeded `random.Random`) |
| `diff/run.py` | runs yamlguard and the three parsers over texts; verdict `err`, `crash`, `timeout` or `ok:<FNV-1a 64 of the events>` |
| `diff/record.py` | writes / `--check`s `crates/yamlguard/tests/data/differential.tsv` (seed 1, 3,000 mutants) |
| `diff/classify.py` | shows every oracle's events for the rows where yamlguard and the reference parser differ, to review `divergences.tsv` |
| `diff/survey.py` | fresh mutants (default 20,000, seed 2): agreement with each parser, and the mutants that match none written to `target/yamlguard-survey/` |
| `readers/` | the 13 pinned YAML readers behind `yamlguard readers` and the record `crates/yamlguard/tests/data/readers.tsv` ([readers/README.md](readers/README.md)) |

## Pins

| what | pinned at | where |
|---|---|---|
| yaml-test-suite data-2022-01-17 | `yaml/yaml-test-suite@6e6c296a` (data branch), License from `@45db50ae` | `scripts/oracle-pins.env` `SUITE_YAML`, `SUITE_YAML_LICENSE` |
| libfyaml 0.9.6 (`fy-tool --testsuite`) | `pantoniou/libfyaml@1ed9bae3` | `oracles/pins.env` |
| YAML reference parser (`parser-1.2/javascript`, generated from the spec grammar) | `yaml/yaml-reference-parser@d58347b9` | `oracles/pins.env` |
| eemeli/yaml 2.9.1 (`dist/test-events.js`) | npm | `oracles/node/package-lock.json` |

All three parsers pass every case of the vendored suite, so they make a fair
panel for inputs outside it. The reference parser is the gate oracle; where
it and yamlguard differ, `crates/yamlguard/tests/data/divergences.tsv`
records the reviewed reason, and the Rust test requires libfyaml or
eemeli/yaml to agree with yamlguard on each such row.

## Results (2026-12-09)

- record (seed 1, 3,000 mutants): yamlguard has the reference parser's
  verdict on 2,979, libfyaml's on 2,937, eemeli/yaml's on 2,872; the 21
  others are reviewed (7 malformed directives, 4 duplicate `%TAG`, 3 empty
  lines in block scalars, 2 auto-indentation, 2 alias-only documents, 2
  reference parser crashes, 1 escaped line break).
- survey (seed 2, 20,000 mutants): 99.31% / 97.06% / 95.98% agreement; 4
  mutants agree with none of the three (keep-chomped block scalars ending
  in spaces without a line break, and one top-level `|1+`; see the crate
  README).

```sh
research/yamlguard/oracles/install.sh
cargo build --release -p yamlguard
python3 research/yamlguard/diff/record.py --check
python3 research/yamlguard/diff/survey.py --count 20000 --seed 2
python3 research/yamlguard/diff/classify.py 604     # one recorded row, every parser's events
```
