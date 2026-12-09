# textmeasure measurement log

2026-12-09. Branch `claude/textmeasure-core`. Node 22.23.5 (ICU 78.3, Unicode
17.0), Python 3.13.18, `wcwidth` 0.8.3, glibc 2.39, Chromium 158 (Playwright),
rustc 1.97, 4 vCPU container.

## Version choice

Unicode 18.0.0 is out (September 2026), but the oracles a length tool must
agree with are on 17.0: Node 22's ICU 78 (`Intl.Segmenter`, and the browsers
built on ICU 78) and the last `wcwidth` release on 17.0, 0.8.3 (0.8.4 moved to
18.0.0). The tables are therefore Unicode 17.0.0. Moving to 18.0 is a change of
the URLs in `SOURCES.sha256`, `make tables`, and new oracle pins (an ICU on
Unicode 18, `wcwidth` >= 0.8.4).

## Files

| File | Role |
|---|---|
| `SOURCES.sha256`, `fetch.sh` | the 11 pinned Unicode 17.0.0 files and their hashes |
| `ucd.py` | readers for those files (standard library only) |
| `width_rules.py` | wcwidth's per-code-point rules (its `docs/specs.rst`, tag 0.8.3) derived from the UCD |
| `gen_tables.py` | writes `crates/textmeasure/src/tables.rs`: one 24-bit property word per code point in a two-stage table (58 distinct words, 271 blocks of 128, 52 KB) and the names `scan` prints |
| `oracle/corpus.py` | deterministic test strings (15,000 with seed 17 are committed) |
| `oracle/segment.js` | `Intl.Segmenter` grapheme lengths; refuses to run unless ICU is on Unicode 17.0 |
| `oracle/wcwidth_strings.py` | `wcswidth` (narrow, wide, controls removed) of each corpus string |
| `oracle/wcwidth_codepoints.py` | wcwidth of every scalar value alone and in 9 contexts, run-length encoded (1,800 runs) |
| `oracle/live.sh` | `make verify-full`: fresh corpora through both oracles and `textmeasure selftest` |
| `oracle/glibc_wcwidth.c`, `oracle/compare_glibc.py` | `make survey`: FINDINGS.md finding 1 |
| `probes/form_crlf.js` | FINDINGS.md finding 2 (Chromium textarea `maxlength` and CRLF) |

## Results

- `width_rules.py` against `wcwidth.wcwidth` on all 1,114,112 code points with
  `ambiguous_width` 1 and 2: 0 differences on the first run.
- GraphemeBreakTest-17.0.0: 766/766.
- Recorded corpus (15,000 strings): `Intl.Segmenter` 0 differences;
  `wcswidth` narrow/wide/controls-removed 0 differences.
- Fresh corpora, seeds 101, 202, 303, 200,000 strings each: 0 and 0.
- `width` differs from `wcswidth` on 1,627 of the 15,000 recorded strings,
  every one involving a ZWJ or a VS15 (the two places the models differ).
- `make oracle-drift.textmeasure`: VERIFIED, 5 files identical.
- Speed (`textmeasure bench`, one core): graphemes ~400 MB/s, width ~400 MB/s,
  `measure` (all units) ~120 MB/s, `scan` ~200 MB/s.
- Clean `make verify.textmeasure`: 15 s.
