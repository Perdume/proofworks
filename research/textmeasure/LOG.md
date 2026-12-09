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

## Platform units (T3)

2026-12-09. Branch `claude/textmeasure-platforms`. Same machine; npm packages
pinned in `platforms/package-lock.json` (twitter-text 3.1.0, twemoji-parser
11.0.2, sms-segments-calculator 1.3.1, split-sms 0.1.7), PyYAML 6.0.3 for the
conformance file, Docker 4 images pinned by digest (`platforms/db/images.txt`).

| File | Role |
|---|---|
| `platforms/gen_x_tables.js` | writes `src/x_tables.rs`: the expressions twitter-text builds at run time (URL extraction, ASCII domain, t.co, preceding characters, invalid characters) and twemoji-parser's emoji expression, plus `configs.version2`/`version3` |
| `platforms/x_conformance.py` | the 44 weighted-length cases of `conformance/validate.yml` at the v3.1.0 tag |
| `platforms/corpus.py` | 8,000 strings (seed 23) as JSON lines: URLs with and without protocol, IDN and punycode, t.co, emoji old and new, NFD Hangul, GSM basic/extension/look-alikes around 160/153/70/67, KS X 1001 and CP949-only Hangul |
| `platforms/x_oracle.js`, `sms_oracle.js`, `legacy_python.py` | the oracles on the corpus |
| `platforms/live.sh` | `make platforms-live`: fresh corpora through the same oracles |
| `platforms/db/cases.py`, `run.py`, `run.sh`, `images.txt` | `make db-oracle`: 824 cases into 8 column types of 4 servers |
| `probes/form_euckr.js` | FINDINGS.md finding 7 (Chromium, textarea on an EUC-KR page) |

Results:

- twitter-text conformance: 44/44 (also the npm package itself on the same
  cases). Corpus: 0 of 8,000 differ; fresh seeds 131 and 232: 0 of 40,000.
- SMS: encoding and units equal to both calculators on 48,000 strings; parts
  equal to Twilio's on all, to split-sms except 47 + 102 + 113 (finding 5).
- CP949 bytes equal to CPython `cp949` on 48,000 strings; EUC-KR equal to
  CPython `euc_kr` once its 8-byte sequences are taken as "missing" (finding 6).
- Chromium form bytes: 418 of 418 equal to `legacy::form_bytes`.
- Databases: MySQL 8.4.13, PostgreSQL 17.12, SQL Server 2022 CU28, Oracle 26ai
  Free 23.26.4. The first model differed on two rules, both fixed from the
  data: MySQL utf8mb3 checks for 4-byte characters only within the first `n`
  characters (past that the error is 1406, not 1366), and Oracle `CHAR`
  semantics stop at 4,000 bytes. Then 0 of 6,592 differ; `run.sh` on fresh
  containers (37 s) reproduces the four files byte for byte.
- Harness notes: `mysql --force` stops at the first error inside `-e`, so the
  inserts run in a procedure with a CONTINUE handler; `sqlplus` silently drops
  input lines over 4,999 characters, so literals are split; Oracle's SQL
  readback stops at 4,000 bytes, so values come back through PL/SQL.
- Speed. The first X implementation took 0.5 to 12 us per character per parse
  (the URL expression's TLD alternation of ~1,800 branches tried at every
  position, case-insensitively). globdiff's engine now dispatches a
  forward alternation of 4 or more branches on the next unit (branches whose
  first unit is known are skipped when it cannot match; order and captures
  unchanged), keeps literals canonicalized and classes' ASCII membership as a
  bitmap, and skips case mapping for scripts without case: 15 to 25 times
  faster (Hangul text 1 us per character, ASCII 0.03 to 0.15). globdiff's own
  tests and oracle corpora pass unchanged.
- `fit` for X: the first version (binary search, then every boundary over the
  next 4,104 UTF-16 units) did not finish the test corpus in 200 s. The
  search now splits at ASCII spaces (weights there only grow, and the weight
  of a prefix is the weight up to the last space plus the rest weighed on its
  own), then searches inside one word; it agrees with weighing every
  boundary (600 strings x 11 limits) and runs the platform tests in 4 s.
- `make oracle-drift.textmeasure`: VERIFIED, 11 files identical (5 + 6).
