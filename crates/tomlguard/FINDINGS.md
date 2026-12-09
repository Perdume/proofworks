# TOML parsers that wrap integers, read foreign digits, lose nesting or move dates

These came out of building tomlguard's conformance tests and its lint
record. Thirteen parsers were run over all of toml-test and over the lint
corpus with their default options (`research/tomlguard/oracles/`), and every
disagreement with the spec was reduced by hand to a minimal reproducer.

**Disclosure status: none of these has been reported upstream.** This
repository is private. Whether and how to report them is the repository
owner's decision.

## How to check

```sh
make -C crates/tomlguard verify-full                 # includes the reproducer below
python3 research/tomlguard/findings/findings.py      # 25 cases: parser output and reference output
python3 research/tomlguard/survey/survey.py          # all of toml-test through all 13 parsers
python3 research/tomlguard/oracles/run.py FILE.toml  # one file through all 13 parsers
```

`findings.py` runs each case through the pinned parser and checks the value
recorded here (or that it accepts or rejects), then runs tomlguard and checks
the reference answer.

| parser | ecosystem | version | released | note |
|---|---|---|---|---|
| @iarna/toml | JavaScript | 2.2.5 | 2020-04-22 | npm `latest`; 3.0.0 (tag `toml-1.0.0-rc.1`) behaves the same for F1 |
| tomlkit | Python | 0.15.3 | 2026-11-24 | the style-preserving TOML library written for Poetry |
| BurntSushi/toml | Go | v1.6.0 | 2025-12-18 | F4 also at master d733fc5 (2026-08-18) |
| @ltd/j-toml | JavaScript | 1.38.0 | 2023-01-16 | targets TOML 1.0.0 |
| smol-toml | JavaScript | 1.9.1 | 2026-10-09 | targets TOML 1.1.0 |
| toml (npm) | JavaScript | 5.0.1 | 2026-10-12 | targets TOML 1.1.0 |

No finding in Python tomllib (3.13), tomli 2.5.0, go-toml v2.4.3, js-toml
2.0.2 or the Rust `toml` crate (0.8.23, 1.2.3); their differences from
tomlguard are the platform limits and spec gaps under "Not defects" below.

## Summary

| id | parser | what happens | effect | kind |
|---|---|---|---|---|
| F1 | @iarna/toml 2.2.5 | integers outside 64 bits wrap: `9223372036854775808` reads as `-9223372036854775808`, `18446744073709551617` as `1` | a large ID or limit silently becomes a different number, sign included | defect: the spec says an error must be thrown |
| F2 | tomlkit 0.15.3 | non-ASCII digits inside numbers and Unicode whitespace after them are accepted: `1_0٠` reads as 100, `0x١٢` as 18, `8080` + NBSP as 8080 | a file that tomllib and tomli reject loads, and is edited and saved, through tomlkit; the digits are easy to miss in review | defect: invalid TOML accepted |
| F3 | BurntSushi/toml v1.6.0 | an inline table with an empty key inside a nested array loses one level: `y = [[{"" = 1}], [{"" = 2}]]` reads as `[{"" = 1}, {"" = 2}]` | valid TOML, wrong structure; not in the library's own list of known failures | defect: valid TOML misread |
| F4 | BurntSushi/toml v1.6.0 | invalid redefinitions are accepted, and one drops a value: `a.b.c = 1` then `a.b = 2` gives `a.b = {c = 1}` | a duplicate assignment is silently ignored | known upstream: listed as TODO in its toml-test skip list |
| F5 | @ltd/j-toml 1.38.0 | second 60 becomes 59; `{x = 3 y = 4}` (no comma) and DEL/NUL in comments are accepted | a valid leap second changes value; invalid files load | defect |
| F6 | smol-toml 1.9.1 | impossible dates move to the next month: `2100-02-29` reads as 2100-03-01, `2023-04-31` as 2023-05-01 | a typo in a date becomes a different date | documented deviation (README footnote) |
| F7 | smol-toml 1.9.1, toml (npm) 5.0.1 | valid integers beyond 2^53, up to `9223372036854775807`, are rejected by default | valid TOML (i64 IDs, Cargo/Go configs) fails to load in JavaScript | documented default (BigInt is opt-in); lint `big-integer` |

## Details

### F1: @iarna/toml wraps out-of-range integers

TOML 1.0.0 and 1.1.0: "Arbitrary 64-bit signed integers (from -2^63 to
2^63-1) should be accepted and handled losslessly. If an integer cannot be
represented losslessly, an error must be thrown." @iarna/toml parses
integers as BigInt and narrows them to 64 bits without a range check:

| input | @iarna/toml 2.2.5 | tomlguard |
|---|---|---|
| `x = 9223372036854775808` | `-9223372036854775808` | error: integer does not fit in 64 bits |
| `x = -9223372036854775809` | `9223372036854775807` | error |
| `x = 0x8000000000000000` | `-9223372036854775808` | error |
| `x = 18446744073709551617` | `1` | error |

toml-test has no out-of-range integer case, so the suite does not catch it.
3.0.0, published under the `toml-1.0.0-rc.1` tag, gives the same values.

### F2: tomlkit accepts digits that are not ASCII

TOML digits are `0-9` (ABNF `DIGIT = %x30-39`). tomlkit checks the first
character of a number and then converts the token with Python's `int()` /
`float()`, which accept any Unicode decimal digit and strip Unicode
whitespace. Results:

| input | tomlkit 0.15.3 |
|---|---|
| `x = 1_0٠` (U+0660 ARABIC-INDIC DIGIT ZERO) | `100` |
| `x = 0x١٢` | `18` |
| `x = 1.5e١` | `15.0` |
| `x = 1.٠` | `1.0` |
| `port = 8080` + U+00A0 NO-BREAK SPACE | `8080` |
| `port = 8080` + U+000B LINE TABULATION | `8080` |

tomllib and tomli reject all six, so tools built on tomlkit and tools built
on tomllib or tomli (pip, build) can disagree about whether a
`pyproject.toml` is valid. toml-test's `invalid/float/arabic-zero-*`,
`invalid/integer/arabic-zero-*` and `invalid/control/linetab-number-*` cover
part of this; tomlkit fails 8 of them.

### F3: BurntSushi/toml drops a nesting level with empty keys

`x = [[{"" = 1}]]` is an array holding an array holding one table. BurntSushi
returns `[]map[string]any{{"": 1}}`, an array of tables, one level short.
With two inner arrays, `y = [[{"" = 1}], [{"" = 2}]]`, the two arrays merge
into one. Without the empty key (`x = [[{a = 1}]]`) the result is right.
toml-test's `valid/key/empty-04.toml` has this case; the toml-test copy
embedded in BurntSushi/toml predates it, so the library's own tests never ran
it. Checked at v1.6.0 and at master d733fc5 (2026-08-18).

### F4: BurntSushi/toml accepts redefinitions (known)

`a.b.c = 1` followed by `a.b = 2` is accepted and `a.b = 2` is dropped; the
spec's own example of an invalid file (`[fruit]` / `apple.color = "red"` /
`[fruit.apple]`) is accepted; `a = {}` then `[a.b]` extends an inline table.
All are in the skip list in BurntSushi's `toml_test.go` under "TODO: fix
this; we allow appending to tables, but shouldn't." Listed because the first
one silently loses an assignment.

### F5: @ltd/j-toml changes leap seconds and accepts invalid syntax

`t = 1990-12-31T23:59:60Z` (a real leap second; RFC 3339 allows second 60)
reads as `23:59:59Z`. `t = {x = 3 y = 4}` loads as `{x = 3, y = 4}` (the
comma is required). Comments containing DEL or NUL are accepted (toml-test
`invalid/control/comment-*`, 6 files).

### F6: smol-toml moves impossible dates (documented)

`d = 2100-02-29` (2100 is not a leap year) reads as 2100-03-01,
`2023-02-30T12:00:00Z` as 2023-03-02T12:00:00Z, `2023-04-31` as 2023-05-01.
The README says so ("certain invalid datetimes (e.g. `2020-02-30`) are
gracefully accepted"), so this is a deliberate choice; it is listed because
it turns a typo into a different date with no error. toml-test's
`invalid/*/feb-29` and `feb-30` (6 files) fail.

### F7: JavaScript defaults reject valid 64-bit integers (documented)

smol-toml and toml (npm) refuse integers beyond `Number.MAX_SAFE_INTEGER`
(2^53 - 1) unless BigInt parsing is switched on. The spec says 64-bit
integers "should be accepted", so this is allowed, but it means valid files
with i64 values (`id = 9007199254740993`, `max = 9223372036854775807`) do not
load with default settings. @iarna/toml, @ltd/j-toml and js-toml return
BigInt instead. tomlguard's `big-integer` lint flags these values.

## Not defects

- Integers outside 64 bits (`9223372036854775808`, `0xffffffffffffffffff`)
  load as big integers in all four Python parsers and js-toml, and are
  rejected by the Go, Rust and other JavaScript parsers and by tomlguard.
  The spec only says an error is required when a value cannot be held
  losslessly, which arbitrary-precision integers can; toml-test has no case.
  Only @iarna/toml (F1) changes the value.

- Python parsers (tomllib, tomli, tomlkit) reject year 0000 and second 60:
  `datetime` cannot hold them. They keep microseconds and JavaScript parsers
  milliseconds; all truncate as the spec requires (none rounds; checked with
  `59.9999999`).
- Go and Rust parsers reject float literals beyond the double range
  (`1e400`); Python and JavaScript parsers read `inf`. The spec does not say.
- `[a.b.c]` then `[a]` `b.d = 1`: go-toml, toml 0.8.23, smol-toml and j-toml
  reject; tomli, tomllib, BurntSushi, toml 1.2.3 and others accept. The spec
  text is ambiguous, and the Rust `toml` crate changed its answer between
  0.8.23 and 1.2.3.
- A byte order mark: 7 of 13 parsers reject it; toml-test dropped its BOM
  tests in 2026-09.
- toml (uiri) 0.10.2 implements TOML 0.5 and fails 30 valid and 105 invalid
  toml-test files on the 1.0.0 list; its differences are in the lint record
  but not listed here.
