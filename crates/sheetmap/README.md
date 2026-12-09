# sheetmap

Recipes that turn one table into another form: an order sheet into a courier's
upload form, a market's export into the next market's import, an order list into a
ledger. `#![no_std]` (needs only `alloc`), `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`, **zero external dependencies**. It is the engine of the
양식 변환기 app (sheetform, brief R2-06) of the Anollim office tools.

```rust
use sheetmap::{run, Recipe, Table};
let recipe = Recipe::from_json(r#"{"version":1,
  "columns":[{"name":"받는분","steps":[{"op":"col","col":"수령인"}]},
             {"name":"전화","steps":[{"op":"col","col":"휴대폰"},{"op":"phone","style":"hyphen"}]},
             {"name":"우편번호","steps":[{"op":"col","col":"우편번호"},{"op":"zip5"}]},
             {"name":"품목","steps":[{"op":"col","col":"상품명"}]}],
  "rows":[{"op":"filter","col":"상태","test":"ne","value":"취소"},
          {"op":"explode","col":"상품명","sep":"/"}]}"#).unwrap();
let table = Table::new(
    &["수령인", "휴대폰", "우편번호", "상품명", "상태"],
    &[&["홍길동", "1012345678", "6236", "사과 / 배", "결제완료"],
      &["김철수", "010.9876.5432", "48058", "귤", "취소"]],
);
let (out, warnings) = run(&recipe, &table).unwrap();
assert_eq!(out.rows, [["홍길동", "010-1234-5678", "06236", "사과"],
                      ["홍길동", "010-1234-5678", "06236", "배"]]);
assert!(warnings.is_empty());
```

## Why a recipe, and why its own engine

Every market and courier has its own upload form, and they change them. Tools that
ship a table of forms go stale; spreadsheet formulas break when a column moves.
A recipe is data the user owns: the app suggests one from the headers, the user fixes
it once, saves it, and from then on drops only the new order sheet. When a form
changes the user edits a step; nobody has to ship anything.

What makes the conversion hard is not moving columns but the values in them. Order
sheets come out of shop software, Excel and phones with phone numbers in a dozen
spellings (`010-1234-5678`, `01012345678`, `+82 10-1234-5678`, `１０１２３４５６７８`,
`010.1234.5678`, and `1012345678` because a number cell dropped the zero), postal
codes that lost their leading zero (`6236` for `06236`), dates as `2026.12.9 오후 2:05`,
`20261209140500` or the Excel serial `46365.586805`, and three products in one cell.
`sheetmap` normalizes those, and when it cannot (a digit missing, an old six-digit
postal code, 30 February) it keeps the value and says so with a `Warning { row, col,
why }`. It never guesses silently.

## Recipe format (version 1)

```json
{"version":1,
 "columns":[{"name":"받는분","steps":[{"op":"col","col":"수령인"},{"op":"trim"}]}, ...],
 "rows":[{"op":"filter","col":"주문상태","test":"ne","value":"취소"}, ...]}
```

Row steps run first, in order, on the source table; then every output column runs its
steps left to right on one value, which starts empty. A column is a header name (the
first exact match, then ignoring spaces around, runs of spaces and macOS-decomposed
Hangul) or a 0-based number.

| step | JSON | what it does |
|---|---|---|
| col | `{"op":"col","col":"수령인"}` | the source cell |
| const | `{"op":"const","value":"CJ"}` | a fixed value |
| join | `{"op":"join","cols":["주소","상세주소"],"sep":" "}` | non-empty trimmed cells joined |
| split | `{"op":"split","sep":"/","n":0}` | the n-th piece (negative: from the end), trimmed; empty if none |
| substr | `{"op":"substr","start":0,"len":4}` | characters `start..start+len` (`len` optional) |
| replace | `{"op":"replace","find":"개","with":""}` | plain text, not a pattern |
| trim / upper / lower | `{"op":"trim"}` | |
| phone | `{"op":"phone","style":"hyphen"}` | Korean phone number, `hyphen` or `digits` |
| zip5 | `{"op":"zip5"}` | five-digit postal code, lost leading zero restored |
| date | `{"op":"date","from":["MM/DD/YYYY"],"to":"YYYY-MM-DD"}` | `from` tried in order; empty `from`: common forms and Excel serials |
| number | `{"op":"number"}` | `1,200원` → `1200` |
| if_empty | `{"op":"if_empty","value":"-"}` | when the value so far is blank |
| lookup | `{"op":"lookup","map":{"CJ대한통운":"04"},"default":"99"}` | small table on the trimmed value; without `default` other values stay |

| row step | JSON | what it does |
|---|---|---|
| filter | `{"op":"filter","col":"상태","test":"ne","value":"취소"}` | `eq` `ne` `contains` `not_contains` `empty` `not_empty`, on the trimmed cell |
| dedupe | `{"op":"dedupe","cols":["주문번호","상품명"]}` | first row of each key kept |
| explode | `{"op":"explode","col":"상품명","sep":"/"}` | one row per non-empty piece, other cells copied |
| sort | `{"op":"sort","col":"주문번호","desc":false}` | stable; by number when every non-empty cell is one, else by text; empty first |

`Recipe::to_json` writes the canonical form (keys in the order above, optional keys
filled in), and `Recipe::from_json(&r.to_json()) == Ok(r)` for every valid recipe. A
version other than 1 is refused as `RecipeError::Version` before anything else is read,
and so is any key the version does not define, with the column, step number and step
name in the Korean message (`1번째 출력 열 '전화'의 2번째 단계(split): 'n'가 빠졌어요`).
`run` refuses a table that lacks any column the recipe reads and lists them all.
`explain` turns a recipe into one Korean line per step, with particles that fit the
word (`'상품명' 칸을 빗금(/)으로 나눠 여러 줄로 펼침`, `'개'를 지움`, `'메모'에 '문 앞'이 들어 있는 줄만 남김`).

## The normalizers

**phone** accepts mobile `010` (11 digits) and `011`, `016`-`019` (10 or 11); Seoul
`02` and area codes `031`-`033`, `041`-`044`, `051`-`055`, `061`-`064`, whose local
number starts with 2-9 (9 to 11 digits); `070` (11); `080` (10 or 11); `050X` safe
numbers `0502`-`0508` (11 or 12); and `15XX`/`16XX`/`18XX` numbers (8). Separators may
be hyphens, spaces, dots, brackets and their full-width or dash look-alikes. `+82`,
`0082` and a bare leading `82` become the national form. A zero lost in a number cell is
put back: for mobile numbers always (`1012345678`, `1012345678.0`), for landlines only
when the value is digits alone (`22285521` → `02-228-5521`, `312345678` →
`031-234-5678`), since a hyphenated short number is more likely a typo.

**zip5** keeps `01000`-`63999`, restores the zero of a four-digit code, drops a `.0`,
and refuses the old six-digit codes, which cannot be converted without the address.

**date** patterns use `YYYY` `YY` (2000-2069, 1970-1999) `MM` `M` `DD` `D` `hh` `mm`
(also `MM` after `hh`) `ss`. Any other text stands for a run of non-digits, so
`YYYY-MM-DD` also reads `2026.12.9`, `2026/12/09` and `2026년 12월 9일`; fields written
together (`YYYYMMDD`) take two digits each. `오전`/`오후` and AM/PM set the hour,
fractions of a second and a time-zone suffix are ignored (the time stays as written).
With no `from`: year-month-day with or without a time, `YYYYMMDDhhmmss`, `YYYYMMDD`,
two-digit years, then Excel serials with five digits before the point (1927-2173;
`2026` alone is a year, not a serial). Dates that do not exist are refused.

**number** removes thousands separators, spaces and `원`/`₩`, a leading `+` and
leading zeros, and trailing zeros after the point.

## Command line

```console
$ sheetmap run examples/recipes/courier.json examples/orders.csv -o 송장.csv
경고: 2번째 줄 '우편번호' 값 '135-080'을(를) 우편번호 5자리로 정리하지 못해 그대로 두었어요
sheetmap: 5줄 → 4줄, 정리 못 한 값 1개
$ sheetmap explain examples/recipes/courier.json
줄 정리: '주문상태' 값이 '취소'인 줄은 뺌
줄 정리: '상품명' 칸을 빗금(/)으로 나눠 여러 줄로 펼침(나머지 칸은 복사)
...
받는분 전화 ← 원본 '수령인 연락처' → 전화번호 정리(010-1234-5678 꼴)
$ sheetmap value phone 1012345678 "+82 2-312-3456"
010-1234-5678
02-312-3456
```

`run` reads UTF-8 CSV or TSV (by extension, or `--sep`), writes CSV (CRLF, RFC 4180
quoting) or TSV, `--bom` for Excel, `--strict` to exit 1 when a value could not be
normalized. `check`, `explain` and `fmt` (canonical JSON) take a recipe; `value` tries
one normalizer. Exit codes: 0 done, 1 warnings under `--strict`, 2 bad input or recipe.

## Gate

`make verify.sheetmap` (about 30 s on 4 vCPU from a cold build, 11 s warm):

- **oracle**: `phone`, `zip5`, `number` and `date` agree with a second implementation
  written with regular expressions (`research/sheetmap/oracle.py`, Python standard
  library) on 35,296 sampled cases (every phone class in 18 spellings and both styles,
  postal codes, numbers, dates in 19 forms with explicit and default patterns, AM/PM,
  ISO with zones) and, through FNV-1a digests, on 3,997,036 enumerated inputs: every
  5-digit prefix x lengths 7-13 in three spellings, every digit string up to six digits
  as a postal code, every string of up to five characters over a number alphabet, every
  year-month-day 1900-2100 (months 0-13, days 0-32) in five spellings, Excel serials
  9990-100009, every clock time with 오전/오후/AM/PM.
- **orders** (the loop of the brief): order sheets generated from true orders, written
  the way shops export them (ten phone spellings including lost zeros and `+82`, four
  postal-code spellings, six date forms including Excel serials and `오후 2:05`,
  products joined in one cell, quantities as `2개` and full-width digits, padded names,
  cancelled and duplicated lines, and 1 in 10 orders with a value broken on purpose),
  through the three recipes in `examples/recipes/` (courier upload, market upload,
  ledger): every output row equals the row computed from the truth, and the warnings
  are exactly the broken values (40 sheets, 6,476 rows; `verify-full` 2,000 sheets,
  308,720 rows, 25,030 warnings).
- **roundtrip**: 20,000 random recipes with every step and odd text (quotes,
  backslashes, control characters, emoji, U+2028) read back equal and write the same
  bytes; the recipe the sheetform app saves is read and written byte for byte.
- **robustness**: 150,000 mutated recipe texts read without a panic (the valid ones
  round-trip); 20,000 random recipes on random tables run without a panic and give the
  same result twice; JSON nesting is capped at 64.
- **throughput**: 100,000 order lines (104,953 with duplicates) through each example
  recipe in 0.35-0.65 s on one core (160,000-300,000 rows/s), twice with equal results.

`make verify-full.sheetmap` re-runs the Python oracle and compares the corpus byte for
byte, and runs the generator and fuzz loops at 50x (1,000,000 recipes round-tripped,
7,500,000 mutated texts).

## What the generator loop found

- A Seoul number in a number cell, `02-228-5521`, comes out as eight digits
  (`22285521`); the first rule only restored nine-digit Seoul numbers. Eight digits
  alone starting with 2 are now read as `02`.
- Dropping one digit from a hyphenated `011-3871-4205` leaves a valid ten-digit `011`
  number, so "one digit short" is not always detectable; the generator breaks numbers
  by two digits, which no class allows.
