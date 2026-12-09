# tablediff

Table comparison and merging without dependencies, `no_std`, `forbid(unsafe_code)`, builds
for wasm32.

The old and new staff list, last month's and this month's inventory, twenty branch order
sheets that should be one: office work is full of tables to compare and combine. Excel's
Spreadsheet Compare needs Office Professional Plus, VLOOKUP-per-column checks miss deleted
rows and break on duplicate keys, and the web tools want the file (a list of people) uploaded.
tablediff is the engine of the 안올림 (Anollim) Excel compare and Excel merge tools, which run
in the browser with nothing uploaded.

```rust
use tablediff::{diff_keyed, suggest_diff_keys, DiffOptions, KeyOptions, Normalize, Table};

let a = Table::from_grid(old_rows, 0);           // Vec<Vec<String>>, header on row 0
let b = Table::from_grid(new_rows, 0);
let key = &suggest_diff_keys(&a, &b, &KeyOptions::default())[0];   // 사번: unique, overlap 97.9%
let opts = DiffOptions { normalize: Normalize { spaces: true, numbers: true, ..Normalize::EXACT }, ..Default::default() };
let d = diff_keyed(&a, &b, &key.cols, &opts)?;
// d.added_rows, d.removed_rows, d.changed (key, row_a, row_b, col, col_b, old, new), d.moved,
// d.dup_keys_a / _b, d.blank_keys_a / _b, d.columns (added, removed, renamed columns)
```

## What is in it

| Function | What it does |
|---|---|
| `suggest_keys(table, opts)` | Ranks columns (and pairs of columns, such as `반` + `번호`, when no single column will do) as key candidates: unique ratio, blank ratio, whether the column is just `1, 2, 3, …` (a row number renumbers after a deletion, so it ranks last), whether the header looks like an identifier |
| `suggest_diff_keys(a, b, opts)` | The same over both versions, plus the overlap of the values: a real identifier stays, a column unique by chance (amounts, timestamps) does not |
| `diff_keyed(a, b, key_cols, opts)` | Rows paired by key. A key several rows share pairs its rows in order and is reported in `dup_keys_*`; a blank key pairs only with an equal blank-key row (`blank_keys_*`); changed cells over the shared columns; `moved`: the fewest matched rows whose removal leaves the rest in the same order |
| `diff_unkeyed(a, b, opts)` | No key: rows aligned by order (common prefix and suffix, patience anchors on rows unique to both sides, recursion into the gaps, exact LCS for small gaps). A removed row equal to an added row elsewhere is moved; in each run of removed and added rows, rows sharing at least half their cells become changed rows, paired in order for the most equal cells |
| `apply(diff, a)` | Rebuilds `b` from `a` and the diff |
| `align_headers(headers, opts)` | Which columns of many tables are the same column: exact text, then the same normalized name (spacing, case, full-width, punctuation, a bracketed unit: `금액(원)` = `금액 `, `E-mail` = `email`), then optional synonyms (`KOREAN_SYNONYMS`: `연락처` = `전화번호`, `성명` = `이름`, …). Every column of every table lands in exactly one output column. Non-exact matches are listed (with ambiguous alternatives) for the user to check; `join`, `drop_column` and `suggest_joins` support a "drag to merge columns" screen |
| `merge(tables, alignment, opts)` | One table: optional source column, exact or normalized de-duplication, blank and total rows (`합계`, `소계`, `Total`) skipped; every input row is in the output, `duplicates` or `skipped` |
| `json::*` | JSON renderings for the command line tool and WASM callers |

Cell comparison (`Normalize`) is exact by default; each step is opt-in: `spaces` (trim and
collapse white space), `ignore_case`, `numbers` (`1,000` = `1000` = `+1000.00`; leading
zeros stay, `007` is a code), `width` (`ＡＢ１` = `AB1`).

Rows and columns are numbered from 0 and count data rows only: row `r` of
`Table::from_grid(grid, h)` is grid row `h + 1 + r`.

## How it is checked

`make verify` (no network, about 25 s on 4 vCPU from a cold build):

- **Properties over 6,000 random table pairs** with duplicate and blank keys, reordered,
  renamed, added and dropped columns, moved rows, and values that differ only in spacing,
  case, width or thousands separators: `apply(diff(a, b), a) == b` for keyed and unkeyed
  diffs, in order and ignoring order, exactly or up to the normalization used; every row of
  each table is matched, added or removed exactly once; every reported change is a change;
  pairs agree on their key; no removed row could have paired with an added row; moved rows
  are minimal (checked against an O(n²) longest increasing subsequence); duplicate and blank
  key lists are exactly right. 2,000 merges: output rows = input rows − duplicates − skipped,
  every cell lands under its column, no duplicate is left, header alignment is lossless.
- **pandas oracle.** `research/tablediff/oracle.py` generates the same kind of pairs and
  computes the keyed diff with `merge(indicator=True)` on (normalized key, occurrence of
  that key) and a cell comparison of the `both` rows; normalization and header matching are
  re-implemented there from this documentation. The 500 committed cases
  (`tests/data/oracle-500.txt`: 2,170 changed cells, 2,185 duplicate-key groups, 661 blank
  keys) agree.
- **Speed.** The probe that motivated the crate (`research/nondev/probes2/p8`) did a keyed
  diff of two 50,000 × 8 staff lists in Python dicts in 93 ms. The same shape here (1 % rows
  removed, 2,000 cells changed, 600 rows added, rows shuffled) must be faster: it takes
  about 20 ms with duplicate, blank and moved-row detection included, 22 ms with every
  normalization on.
- Hand-written cases for each documented behaviour, the command line tool, unit tests.

`make verify-full` adds a fresh 10,000-case pandas corpus (all agree: 52,106 changed cells,
49,600 duplicate-key groups), re-derives the committed corpus byte for byte (oracle drift),
times 500,000 × 8 against 50,000 × 8, and re-measures the Python baseline:

| 50,000 → 500,000 rows × 8 columns, keyed, shuffled | 50,000 | 500,000 | growth |
|---|---|---|---|
| tablediff (`diff_keyed`, all checks) | 21 ms | 390 ms | 18x |
| Python dicts (`bench_p8.py`: added, removed, changed only) | 60 ms | 1,330 ms | 22x |

Both grow faster than 10x because the larger tables no longer fit in the processor cache;
the algorithms are linear apart from O(n log n) sorts. An unkeyed diff of 500,000 rows
whose order was completely shuffled (the worst case for an order-based comparison) takes
about 0.9 s.

## Command line

```
tablediff keys FILE [NEW]               rank key columns
tablediff diff OLD NEW [--key COL]...   added, removed, changed, moved rows (exit 1 if different)
tablediff align FILE...                 which columns of the files are the same column
tablediff merge FILE... [-o OUT]        one table, columns matched by header
```

Files are UTF-8 CSV (or TSV by extension), BOM allowed; convert CP949 files with
`hanenc convert --to utf-8` first. Options: `--key NAME` or `--key '#N'` (repeat for a
composite key, `--key auto` for the best perfect key), `--header-row N`, `--spaces`,
`--ignore-case`, `--numbers`, `--width`, `--loose` (all four), `--ignore-order`,
`--by-position`, `--synonyms`, `--source-col NAME`, `--dedupe exact|normalized`,
`--skip-blank`, `--skip-total`, `--bom`, `--json`, `--summary`.
`--json` writes one line: `input` (the file, or the list of files the command combines),
`ok`, `findings` (`tablediff/rows-added`, `tablediff/cells-changed`, ... for `diff`,
`tablediff/maybe-same-column` for `align`, rows left out for `merge`) and then the report;
`merge` writes it to standard error unless `-o` is given, since the table goes to standard output.

```
$ tablediff keys 명단_3월.csv 명단_4월.csv | head -2
#1 사번: unique 100.0%, blank 0.0%, perfect, id-like name, overlap 97.9%
#2 이름: unique 100.0%, blank 0.0%, perfect, overlap 96.7%
$ tablediff diff 명단_3월.csv 명단_4월.csv --key 사번 --spaces
columns: "연락처" = "연락처 " (normalized)
key: 사번
rows: 50000 -> 50124 | added 600 | removed 476 | changed 2000 rows (2000 cells) | moved 49090
duplicate keys: 0 in old, 0 in new | blank keys: 0 in old, 0 in new
- old line 45: E000043,이름43,인사,010-2996-8265,50110000,계약,2020-01-12,
...
~ line 12310 -> 75 [E012308] 입사일: "2020-01-17" -> "2020-01-17*"
```

(The `bench_p8.py` staff lists, 3.5 MB each, 0.15 s for the whole command. The April file
was re-sorted, so almost every row moved; `--ignore-order` leaves moves out.)

## Limits

- Cells are strings. Dates and numbers compare as written (with `numbers`, thousands
  separators and trailing fraction zeros aside); read them with the same formatting on both
  sides.
- Hashing is not keyed with a secret: a table crafted to collide can make interning slow
  (never wrong). The tool runs on the user's own files.
- `diff_unkeyed` pairs changed rows only within a run of removed and added rows between rows
  it aligned; a row that was both moved and edited shows as removed and added.
