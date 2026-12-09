# kanon

"Can someone be picked out of this table?" k-anonymity and l-diversity of a
table of people (rows = people; columns = age, sex, address, a date, a
diagnosis), and every least generalization that fixes it: which columns to
coarsen, how far, and how many rows that costs. Zero dependencies, `no_std` +
`alloc`, `#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`.
Korean data first: ages written `만 34세`, dates written `2025. 3. 5.` or as
Excel serial numbers, addresses written `서울 종로구`, `종로구(서울)` or as a
법정동 code, read against the official 법정동코드 list (SPEC.md).

It does three things:

1. **Risk now**: the classes (people who share every quasi-identifier), the
   people alone in theirs, the people in classes smaller than k, the classes
   with fewer than l distinct sensitive values.
2. **Every minimal passing combination**: each quasi-identifier has levels
   (age: as is → 5 years → 10 → 20 → `*`); a combination passes when the rows
   of classes below k (or l) fit the suppression limit. kanon returns all the
   combinations that pass while no less generalized one does, each with its
   suppressed rows, classes left, average class and information loss.
3. **Apply one**: the generalized table, identifier columns left out, rows of
   small classes deleted or starred.

```console
$ kanon 진료.csv --qi 나이:age,성별:keep,주소:region,진료일:date --sensitive 진단 --id 번호 --k 5 --l 2 --max 나이=2
자료: 10,000명, 준식별자 4개 (나이, 성별, 주소, 진료일)
민감 정보: 진단

현재 위험 (원자료 그대로)
  무리 9,990개, 평균 1.0명
  혼자인 사람 9,980명 (99.8%)
  5명 미만 무리에 든 사람 10,000명 (100.0%)
  5명 이상이지만 민감 정보 종류가 2개 미만인 무리 0개
  '주소' 열에서 읽지 못한 값 42개 (예: 미상, 중구, 부산, 전남광주, 충남): 그대로 둠

최소 통과 조합 (k=5, l=2, 지움 1% 이하 = 100행): 7개, 조합 120개 중 60개만 셈
  번호  나이 · 성별 · 주소 · 진료일  | 지운 행 | 남은 무리 | 평균 무리 | 손실
     1  5세 · 그대로 · * · 분기  |       0 |       160 |      62.5 | 0.438
     2  10세 · 그대로 · * · 월  |      19 |       234 |      42.7 | 0.438
     3  그대로 · 그대로 · * · 연  |      23 |       192 |      52.0 | 0.438
     4  10세 · 그대로 · 권역 · 연  |      46 |       110 |      90.5 | 0.479
  ...

$ kanon 진료.csv ... --apply 2 -o 결과.csv
```

(The table is `research/kanon/gen.py`'s 10,000 synthetic patients, shaped like
the P34 probe. In P34, even the common "10-year ages, 시도, month" left 9.5 %
of the people alone.)

## What kanon does not do

- **It does not say a table is "adequate" (적정).** The 2026 guideline of the
  Personal Information Protection Commission is risk-based and leaves the
  judgment to the institution's own procedure. kanon gives the figures that
  procedure needs and nothing more; no output says pass or fail beyond "is
  anyone in a class below k (or l)".
- **It does not measure linkage risk.** k-anonymity is about the columns you
  name as quasi-identifiers in this one table. Someone who holds another table
  with other columns (a pharmacy record with the same visit date, a news story
  about a rare diagnosis in a small town) can still single people out; no
  figure here covers that. Nor does l-diversity cover skewed sensitive values
  (a class where 9 of 10 share one diagnosis passes l = 2).
- It does not read Excel files or guess encodings: the CLI takes UTF-8 CSV
  (Excel: "CSV UTF-8") and refuses anything else with exit 1.

## Library

```rust
use kanon::{Column, Hierarchy, Role, SearchOptions, Suppress};
let col = |name: &str, role, v: &[&str]| Column { name: name.into(), role, values: v.iter().map(|s| s.to_string()).collect() };
let cols = vec![
    col("나이", Role::Quasi(Hierarchy::Age { top: None }), &["34", "만 36세", "38", "41", "47"]),
    col("주소", Role::Quasi(Hierarchy::Region), &["서울 종로구", "종로구(서울)", "11110", "부산 중구", "부산광역시 중구"]),
    col("진단", Role::Sensitive, &["J45", "E11", "J45", "I10", "E11"]),
];
let now = kanon::risk(&cols, &[0, 0], 2, None);
assert_eq!(now.unique, 5); // five people, five classes
let o = SearchOptions { k: 2, l: Some(2), suppress_limit: 0.0, max_levels: vec![], weights: vec![] };
let (cands, stats) = kanon::try_search(&cols, &o).unwrap();
assert_eq!((stats.nodes, cands.len()), (20, 1));
assert_eq!(cands[0].node, vec![2, 0]); // 10-year bands, 시군구 kept: {30-39 종로구 ×3, 40-49 부산 중구 ×2}
let t = kanon::apply(&cols, &cands[0].node, 2, Some(2), Suppress::Delete);
assert_eq!(t.rows[0], ["30-39", "서울 종로구", "J45"]);
```

- `risk(cols, node, k, l)`, `classes(cols, node)`, `unknown(cols)`,
  `search` / `try_search(cols, &SearchOptions)`, `apply(cols, node, k, l,
  Suppress::Delete | Star)`: one-shot functions.
- `Data::new(cols)` reads the columns once and keeps the class tables between
  calls (`risk`, `search`, `apply` on the same data).
- `kanon::csv::{read, write}`: RFC 4180 records (quotes, CRLF, BOM).
- `parse_age`, `parse_date`, `sigungu()` (the 230 current 시군구 units),
  `REGION_SOURCE`.

## Hierarchies

| `Hierarchy` | levels | reads |
|---|---|---|
| `Age { top }`, `AgeBands { start, top }` | 그대로 → 5세 → 10세 → 20세 → `*` | `34`, `34세`, `만 34세`, `34살`, `34.0`; `top: Some(90)` makes "90세 이상" from level 1; `start: 1` counts bands 1-5, 6-10, ... |
| `Date` | 일 → 월 → 분기 → 연 → `*` | `2025-03-05`, `2025.3.5`, `2025. 3. 5.`, `2025/3/5`, `20250305`, `2025년 3월 5일`, a time after it, Excel serial days (1900 system; 60, the 1900-02-29 that never was, is refused) |
| `Region` | 시군구 → 시도 → 권역 → `*` | official or short 시도 + 시군구 (spaced or glued), `종로구(서울)`, 5- or 10-digit 법정동 codes, a 동 or road address after it, a postcode in front, 시 + 일반구, `장안구(경기)`, `광주시 북구` (광주광역시) vs `광주시 오포읍` (경기), abolished names (강원도, 전라북도, 광주광역시, 전라남도, 인천 남구, ...); SPEC.md |
| `Postcode` | 5자리 → 4자리 → 3자리 → `*` | 5 digits; 4 digits as a postcode whose leading 0 a spreadsheet dropped |
| `Occupation` | 세분류 → 대분류 → `*` | 한국표준직업분류 codes (`2311`, `2311 간호사`, `A01`) |
| `Keep` | 그대로 → `*` | anything (sex, marital status) |
| `Mask(n)` | 그대로 → 뒤 n자 `*` → `*` | anything (student numbers) |
| `Custom(maps)` | 그대로 → 1단계 → ... → `*` | the user's own tables (CLI: `--map 학력=표.csv`, lines `value,level 1,level 2`) |

A value a hierarchy cannot read (`화성 어딘가`, a bare `중구` that is in six
시도, an age of `서른`) is kept as it is, grouped with the same text, and
reported: `unknown()` and the CLI's `kanon/unread-values` finding. At a level
where it can be read (`부산` at 시도) it is generalized as usual. A blank cell
is a value of its own until `*`.

## The search

Passing is monotone: a combination above a passing one passes, one below a
failing one fails, with a suppression limit or not. kanon visits the heights
(sum of levels) from the middle out by halves (P34's `bisect_order`), and each
answer marks everything above it (pass) or below it (fail), so most
combinations are never counted. A combination's class table (classes → people,
distinct sensitive values) is rolled up from the smallest table already made
below it, never regrouped from the rows: one pass over that table's entries.
Lattices over 4,194,304 combinations are refused (limit some columns with
`--max` first).

| | combinations | counted | time (4 vCPU) |
|---|---|---|---|
| 10,000 people, 4 columns, k = 5, 1 % | 200 | 69 | 0.01 s |
| 100,000 people, 8 columns, k = 5, 1 % | 14,400 | 3,212 | 5.3 s native, 7.5 s wasm32 in node 22 (84 MB) |

The candidates come sorted by weighted loss (mean of level / top level over
the columns, `--weight` per column), then suppressed rows.

## CLI

`kanon 자료.csv --qi 열:종류,... [--sensitive 열] [--id 열] [--k 5] [--l 2]
[--suppress 0.01] [--max 열=단계] [--weight 열=무게] [--apply 번호 [-o 결과.csv] [--star]] [--json]`

- Kinds: `age`, `date`, `region`, `postcode`, `occupation`, `keep`, `maskN`,
  `custom` (with `--map 열=표.csv`); `--age-top 90`, `--age-start 1`.
- Exit 0 when no one is in a class below k (or l) (with `--apply`: in the
  written table), 1 when someone is or the file cannot be read (not UTF-8, an
  unclosed quote), 2 for usage and I/O errors (CLI.md).
- `-o 결과.csv` is written with a UTF-8 byte order mark and CRLF so Excel opens
  it right; the table on standard output has no mark.
- `--json`: one line with `input`, `ok`, `findings` (`kanon/unique`,
  `kanon/below-k`, `kanon/below-l`, `kanon/unread-values`,
  `kanon/no-candidate`, `kanon/applied-below-k`), `rows`, `quasi` (columns and
  level names), `risk`, `unknown`, `search` (every candidate) and, with
  `--apply`, `applied`.

## Gate

`make verify.kanon` (about 30 s warm, 47 s cold on 4 vCPU):

- **oracle**: `research/kanon/gen.py` makes P34-shaped people with a fresh
  seed, written the many ways real files spell them, and `oracle.py` computes
  every combination by brute force (numpy) from what each person really is,
  never from the CSV's spellings; the CLI's minimal combinations, their
  suppressed rows and classes, and the risk must be the same. 12 settings on 4
  columns and 2 on 8 columns (5,000 people); `verify-full` runs k = 2, 5, 10 ×
  l none, 2, 3 × suppression 0, 1, 5 % × column limits or none (54) and 4 on 8
  columns with 20,000 people.
- **search**: the minimal combinations and their figures = brute force in Rust
  over 80 settings with two sensitive columns, blanks, unread values and a
  partial custom table.
- **rollup**: 1,000 random combinations of the 8-column lattice, each rolled
  up from a smaller cached table = the rows regrouped from their texts.
- **regions**: 489 spellings (445 read as the 시군구 the official list gives,
  44 that must stay unread), made by `research/kanon/mk_spellings.py` from the
  official list, not from kanon's table.
- **perf**: the table above, as budgets (10 s and 0.5 s).
- **cli**: exit codes, the JSON line, `--apply` with delete and star (the
  written file checked on its own), refused files.

`make verify-full.kanon` adds the full oracle, the wasm timing (100,000 × 8 ≤
30 s in node) and rebuilds the region table and the spellings from the
official file (`KANON_BJD=path`, or downloaded by `research/kanon/fetch_bjd.py`).

## License

MIT or Apache-2.0.
