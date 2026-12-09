# PEP 440 specifiers: oracle runs and findings

Oracle: Python **packaging 26.3** (`requirements.txt`), which **pip 26.3**
vendors (`pip/_vendor/vendor.txt` in the pip 26.3 wheel says
`packaging==26.3`). `gen.py` writes the corpus under
`crates/verdiff/tests/data/`; `crates/verdiff/tests/specifiers.rs` checks
`verdiff::pep440` against it; `make oracle-drift.verdiff` re-derives it in a
clean venv and requires identical bytes.

## Runs (2026-12-09, CPython 3.13.18)

| corpus | sets (invalid) | contains() pairs x 3 policies | filter() lists x 3 | order pairs | mismatches |
|---|---|---|---|---|---|
| committed (`gen.py`) | 4,326 (713) | 68,343 (11,931 also `Specifier.contains`) | 3,609 | 13,600 | 0 |
| `gen.py --fuzz 60000 7 DIR` (not committed) | 58,370 (9,580) | 925,172 (137,930) | 48,790 | 13,600 | 0 |

Each set is also checked for `str(SpecifierSet)`, the `prereleases`
property, `is_unsatisfiable()` under `prereleases=None/True/False`, and the
intersected ranges in packaging's own notation (`_format_intervals`). To
rerun the fuzz corpus:

```
python3 -I research/verdiff/specifiers/gen.py --fuzz 60000 7 /tmp/specfuzz
VERDIFF_SPEC_FUZZ=/tmp/specfuzz cargo test --release -p verdiff --test specifiers -- --ignored
```

About a third of the generated sets are built from one version's family
(`V`, `V+l`, `V.post0`, `V.post1.dev0`, `V.dev0`, `Va1`, `Va2.dev0`, the next
release's `.dev0`, ...) so that `AFTER_LOCALS`/`AFTER_POSTS` boundaries and
`.dev0` edges meet in one intersection.

`tests/specifiers.rs::intersection_equals_every_specifier` also checks every
pair of 220 specifiers over a 34-version family (1.6M checks): membership in
the intersected ranges always equals "every specifier admits it", and no set
called unsatisfiable has a matching family member. No inconsistency in
packaging's range engine was found.

## F1. packaging 26.1–26.3 accepts `~=` specifiers it then crashes on

`Specifier`'s regex is compiled with `re.IGNORECASE` and, in the `~=` branch
only, the pre- and post-release labels are not wrapped in `(?a:...)`. Under
Unicode case-insensitive matching Python's `re` matches `ı` (U+0131) and `İ`
(U+0130) to `i`, and `ſ` (U+017F) to `s`, so `preview` and `post` can be
spelled `prevıew`, `PREVİEW`, `poſt`. Since 26.1 `Version`'s regex is
ASCII-only, so the version text no longer parses and
`_require_spec_version` hits `assert spec_version is not None`:

| packaging | `Specifier("~=1.0.poſt1")` | `.contains("1.0.1")` | `Version("1.0.poſt1")` |
|---|---|---|---|
| 21.3 (pip 24.0), 25.0, 26.0 | accepted | `True` | `1.0.post1` |
| 26.1, 26.2, 26.3 | accepted | `AssertionError` | `InvalidVersion` |

`Requirement("foo~=1.0.poſt1")` parses too, and pip 26.3 ends with a
traceback (`AssertionError` in `_require_spec_version`) on
`pip download --no-index --find-links DIR 'pip~=26.3.poſt0'`. Other
operators are not affected (their labels are inside `(?a:...)`), and
`hash()` / `str()` of a multi-specifier set raise the same way.

`verdiff` rejects these strings with `SpecifierError::NonAsciiLabel`; the
corpus records packaging's outcome as `crash:AssertionError` and the test
requires that error for exactly those rows (4 in the committed corpus).

This is a crash on malformed input, not a security issue: no check is
bypassed and nothing runs. Not reported upstream from here.

## F2. verdiff's PEP 440 parser trimmed only ASCII whitespace (fixed)

packaging's `Version` regex is `\s*...\s*` on a `str`, so it strips
Python's whitespace set (`str.isspace()`): ASCII whitespace including
U+000B, plus U+001C..U+001F, U+0085, U+00A0, U+1680, U+2000..U+200A,
U+2028, U+2029, U+202F, U+205F, U+3000. `verdiff::pep440::{accepts, parse}`
used Rust's `is_ascii_whitespace` (no U+000B), so `"\u{a0}1.0"` or
`"\u{b}1.0"` was "not PEP 440" where packaging reads `1.0`. Both now use the
same set; the specifier parser strips it around operators, versions and
commas the way `str.strip()` does.

## Behaviour that changed between packaging versions

Answers about "does pip accept this" depend on the packaging version the
installer vendors:

- `SpecifierSet(">=1.0").contains("1.1a1")`: `False` in 21.3 (pip 24.0) and
  25.0, `True` from 26.0 (a lone pre-release matches; `filter()` still
  prefers final releases).
- `contains("not a version")`: raised `InvalidVersion` in 25.0, `False` from
  26.0.
- `===` and unparsable strings: kept by `filter()` of an empty set or a set
  with `===`, dropped otherwise (26.3).

`verdiff` follows 26.3.
