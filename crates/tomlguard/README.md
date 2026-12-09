# tomlguard

A TOML parser whose accept/reject boundary is the spec's, pinned to the
version you name: TOML 1.0.0 or TOML 1.1.0. It tells you which version a
file needs and where, rewrites 1.1 files as 1.0 with a proof that the meaning
did not change, and lints for valid TOML that popular parsers read
differently. No dependencies.

TOML 1.1.0 was published on 2025-12-18. Python's `tomllib` reads it from 3.15
on and Cargo merged 1.1 parsing in its 1.94 cycle, while Python 3.11 to 3.14,
the `toml` crate up to 0.8 and every tool built on them still reject it. One
trailing comma in an inline table, `\e` in a string or `07:30` without
seconds makes a `pyproject.toml` or `Cargo.toml` unreadable to them. In the
Python packaging discussion (Jan-Feb 2026) a "warn on 1.1" mode was asked for
and no library offered one; rewriting 1.1 files as 1.0 was proposed and not
built.

- **Spec-exact, both versions.** The official toml-test runner (commit
  96fd088) passes in full: TOML 1.0.0 list 208 valid + 509 invalid, TOML
  1.1.0 list 218 valid + 502 invalid, 0 failures. Integers are exactly the
  signed 64-bit range; 6,237 boundary cases (all bases, signs and underscore
  placements around 2^53 and 2^63) match an independent i128 oracle.
  toml-test has no out-of-range integer case at all.
- **Version detection.** `parse_detect` returns the lowest version that
  accepts the document and every 1.1 construct with its byte span.
- **Downgrade.** `downgrade` rewrites 1.1 to 1.0 with minimal edits and
  re-parses the result as 1.0 to check that the table is identical.
- **Portability lint.** 12 rules, each backed by recorded runs of 13 parsers
  (Python, Go, Rust, JavaScript): the lint names exactly the parsers that
  reject the construct or read a different value.
- **Fast.** About 300 MB/s on a 5 MB Cargo.lock-shaped file and 140 MB/s
  on a 10 MB file of every value type: about 4x `toml` 1.2.3 and 25-30x
  Python `tomllib` on the same machine (`research/tomlguard/scale/`).
- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`.

[FINDINGS.md](FINDINGS.md) lists seven defects and documented deviations in
@iarna/toml, tomlkit, BurntSushi/toml, @ltd/j-toml, smol-toml and toml
(npm), with 25 reproducers.

## Use

```rust
use tomlguard::{parse, parse_detect, downgrade, lint, Version, Value};

let doc = "max = 9223372036854775807\nwhen = 07:32\nt = { a = 1, }\n";
assert!(parse(doc, Version::V1_0).is_err());                       // 1.1-only syntax
let t = parse(doc, Version::V1_1)?;
assert_eq!(t.get("max"), Some(&Value::Integer(i64::MAX)));
assert!(parse("x = 9223372036854775808", Version::V1_1).is_err());  // never wraps

let d = parse_detect(doc)?;                     // min_version 1.1.0, two uses
for u in &d.features { println!("{}:{}: {}", u.line, u.column, u.feature.describe()); }

let down = downgrade(doc)?;                     // "when = 07:32:00", "{ a = 1 }"
for f in lint(doc)? { println!("{}:{} {}", f.line, f.column, f.rule.code()); }  // big-integer
```

`parse_bytes` takes raw bytes and rejects invalid UTF-8. Values are
`Value::{String, Integer(i64), Float(f64), Boolean, Datetime, Array, Table}`;
tables keep definition order. `json::tagged` writes toml-test's JSON.

## Command line

```
tomlguard check [--toml 1.0|1.1] FILE...    validate (default 1.1); exit 1 if invalid
tomlguard version FILE...                   lowest TOML version per file, and why
tomlguard lint [--allow RULE]... FILE...    portability findings
tomlguard downgrade FILE                    the file as TOML 1.0, same meaning
tomlguard json [--toml V] [--tagged] FILE   the document as JSON
tomlguard decode [--toml V]                 toml-test decoder (stdin -> tagged JSON)
```

```
$ tomlguard version pyproject.toml
pyproject.toml: TOML 1.1.0
pyproject.toml:9:45: a trailing comma in an inline table (inline-table-trailing-comma, TOML 1.1.0)
$ tomlguard check --toml 1.0 pyproject.toml
pyproject.toml:9:45: a trailing comma in an inline table requires TOML 1.1.0
```

## How version pinning is exact

The parser follows the 1.1.0 grammar, and each construct 1.1.0 added
(`\e`, `\xHH`, times without seconds, newlines, comments and a trailing comma
inside inline tables) passes through one gate. Pinned to 1.0.0 the gate is an
error; otherwise it records the use. So by construction a document parses as
1.0.0 exactly when it parses as 1.1.0 without passing a gate, and then both
build the same table. The tests check this, the detector and the downgrader
on every corpus document and on mutants (500,000 in `make verify`, 5,000,000
in `verify-full`, 0 violations):

- P1: `parse(d, 1.0)` succeeds iff `parse(d, 1.1)` succeeds with no 1.1
  construct; then the tables are identical.
- P2: if `parse(d, 1.1)` succeeds, `downgrade(d)` parses as 1.0 to an
  identical table and uses no 1.1 construct; a 1.0 input comes back
  byte for byte.
- P3: `lint(d)` succeeds iff `parse(d, 1.1)` does. P4: no panics; error
  offsets lie inside the input.

The 1.0.0 text contradicts its own ABNF in two places (a bare carriage
return in multi-line strings, DEL in comments); tomlguard follows the ABNF,
which is what 1.1.0 and toml-test settled on.

## What toml-test does not decide

On toml-test itself five parsers now agree on every file: tomlguard, Python
tomli 2.5.0, go-toml v2.4.3, Rust `toml` 1.2.3 and js-toml 2.0.2 (0
accept/reject disagreements over 776 files;
`research/tomlguard/survey/results/summary.txt`). The disagreements are in
what toml-test leaves out, and that is what the lint reports. "Read
differently by" is the recorded set (`tests/data/oracle_record.tsv`), checked
by `tests/lint.rs`:

| rule | example | read differently by |
|---|---|---|
| `requires-1.1` | `t = { a = 1, }` | tomllib 3.13, toml 0.8.23, @iarna/toml, @ltd/j-toml, toml (uiri) |
| `big-integer` | `id = 9007199254740993` | smol-toml, toml (npm): rejected by default |
| `float-overflow` | `x = 1e400` | BurntSushi, go-toml, toml 0.8.23, toml 1.2.3 reject; the rest read `inf` |
| `sub-millisecond` | `t = 07:32:00.1234567` | 4 JS parsers keep ms, 4 Python parsers keep us |
| `leap-second` | `t = 1990-12-31T23:59:60Z` | 11 of 13: rejected, or changed to :59 (j-toml) |
| `lowercase-datetime` | `t = 1979-05-27t07:32:00z` | @iarna/toml rejects; toml (uiri) drops the offset |
| `mixed-array` | `a = [1, "x"]` | @iarna/toml, toml (uiri) reject |
| `empty-key` | `x = [[{"" = 1}]]` | BurntSushi drops a nesting level; toml (uiri) |
| `dotted-into-implicit-table` | `[a.b.c]` then `[a]` `b.d = 1` | go-toml, toml 0.8.23, smol-toml, j-toml reject; toml 1.2.3 accepts |
| `byte-order-mark` | BOM at the start | 7 of 13 reject; toml (uiri) makes it part of the first key |
| `year-zero` | `d = 0000-01-01` | the 4 Python parsers reject; @iarna/toml prints `0-01-01` |
| `negative-zero-float` | `n = -0.0` | toml (uiri) drops the sign, rejects `-0e0` |

Candidate hazards where all 13 parsers agreed (space instead of `T`, `-00:00`
offsets, `inf`/`nan`, float underflow, a header into a dotted table, U+0000
and C1 controls in strings) were dropped; they stay in the corpus as
`agree-*.toml` so a change in any parser shows up in `verify-full`.

## Choices where the spec is silent

- A UTF-8 byte order mark at the start is skipped (toml-test removed its BOM
  tests in 2026-09 and leaves it to implementations); lint `byte-order-mark`.
- A float literal beyond the double range reads as `inf` / `-inf`, the IEEE
  754 rounding of the literal; lint `float-overflow`.
- Second 60 is accepted on any date (RFC 3339 allows it; leap-second tables
  are not consulted); lint `leap-second`.
- A dotted key may add to a table that a header created implicitly
  (`[a.b.c]` then `[a]` `b.d = 1`), as tomli, tomllib, BurntSushi and toml
  1.2.3 do; it then counts as defined by that dotted key. Lint
  `dotted-into-implicit-table`.
- Fractional seconds are kept to the nanosecond and truncated beyond.
- Nesting is capped at 256 levels (`MAX_NESTING`), counting header parts,
  dotted-key parts, arrays and inline tables together; deeper input is a
  `TooDeep` error, not a stack overflow. Documents at the limit parse, lint and
  print on a 1 MiB stack (Windows, WebAssembly).

## Verification

`make verify.tomlguard` from the repository root (about 15 s warm):

```
tomlguard: no_std, forbid(unsafe_code), no unsafe blocks
tomlguard: wasm32-unknown-unknown no_std build ok
integers: 6237 cases, 0 mismatches
lint: 47 corpus files, each with exactly its rule's findings
lint: 12 rules, claims match 611 recorded parser runs
properties: corpus 832 docs (297 TOML 1.0, 25 1.1-only, 25 downgraded), 0 violations
properties: 500000 mutants (473627 UTF-8, 48375 valid TOML 1.0, 3992 valid only as 1.1, 3992 downgraded), 0 violations
suite: toml-test 1.0.0: 717 files (208 valid, 509 invalid), 0 mismatches
suite: toml-test 1.1.0: 720 files (218 valid, 502 invalid), 0 mismatches
```

`make -C crates/tomlguard verify-full` adds the official toml-test runner,
re-runs the 13 parsers over the lint corpus (record unchanged) and over
toml-test (survey unchanged), reproduces FINDINGS.md, compares 15 MB of
generated documents with tomllib, tomli, BurntSushi, go-toml and toml 1.2.3,
and runs 5,000,000 mutants. `research/tomlguard/README.md` describes the
oracles.
