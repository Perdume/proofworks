# tomlguard research: parser oracles, survey, findings, scale-up

Everything here runs only in `make -C crates/tomlguard verify-full` (or by
hand); the quick gate reads the checked-in results.

| path | what |
|---|---|
| `oracles/install.sh` | installs the 13 pinned parsers below (network on first run) |
| `oracles/{py,node,go,rust}/` | one driver per language: `driver PARSER DOCS.json` |
| `oracles/run.py` | runs drivers and tomlguard, canonicalises values; `run.py FILE...` compares one file across all parsers |
| `oracles/record.py` | writes / `--check`s `crates/tomlguard/tests/data/oracle_record.tsv` (the lint corpus through every parser) |
| `survey/survey.py` | all of toml-test through every parser: `survey/results/summary.txt`, `cases.tsv` |
| `findings/findings.py` | reproduces every case in `crates/tomlguard/FINDINGS.md` |
| `scale/gen.py`, `scale/scale.py` | 15 MB generated documents: same value as 5 reference parsers; throughput |
| `toml-test.sh` | the official toml-test runner at the vendored commit, against the tomlguard binary |

## Parsers (default options)

| id | parser | pinned by | implements |
|---|---|---|---|
| tomllib | Python 3.13 stdlib `tomllib` | the interpreter | TOML 1.0.0 |
| tomli | `tomli==2.5.0` | `install.sh` | 1.1.0 |
| tomlkit | `tomlkit==0.15.3` (`parse(...).unwrap()`) | `install.sh` | 1.1.0 |
| pytoml | `toml==0.10.2` (uiri/toml) | `install.sh` | 0.5.0 |
| burntsushi | `github.com/BurntSushi/toml v1.6.0` (`Decode` into `map[string]any`) | `go/go.sum` | 1.1.0 |
| gotoml | `github.com/pelletier/go-toml/v2 v2.4.3` (`Unmarshal`) | `go/go.sum` | 1.1.0 |
| toml08 | Rust `toml =0.8.23` (`str::parse::<Table>`) | `rust/Cargo.lock` | 1.0.0 |
| toml12 | Rust `toml =1.2.3+spec-1.1.0` | `rust/Cargo.lock` | 1.1.0 |
| iarna | `@iarna/toml 2.2.5` | `node/package-lock.json` | 0.5.0 |
| smol | `smol-toml 1.9.1` | same | 1.1.0 |
| jstoml | `js-toml 2.0.2` (`load`) | same | 1.1.0 |
| jtoml | `@ltd/j-toml 1.38.0` (`parse(s, {joiner: "\n"})`) | same | 1.0.0 |
| npmtoml | `toml 5.0.1` | same | 1.1.0 |

The Go module declares `go 1.24` so `time.Parse` uses its current offset
range check.

## Value form

Drivers print, per document, `{"ok": true, "v": V}` or `{"ok": false, "e":
message}`, where `V` is a tagged value: `["t", {key: V}]`, `["a", [V]]`,
`["s", str]`, `["i", decimal]`, `["f", IEEE bits as 16 hex digits | "nan"]`,
`["b", bool]`, `["dt", text]` (the parser's own date/time text) and
`["n", bits]` for a JavaScript number (JavaScript has one number type).

`run.py` canonicalises `dt` text: offset date-times become the UTC instant,
local types keep their fields, fractions are written with 9 digits (cut, not
rounded). A JavaScript number equals an integer only if the integer is
exactly that double; a string equals a date/time if its text canonicalises
to it (toml (npm) returns local date/times as strings). Anything else must
match exactly.
