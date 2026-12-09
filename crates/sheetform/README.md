# sheetform

Turn one table into another system's upload form with a saved recipe: a shopping-mall order
sheet into a courier's invoice upload form, a staff list into another system's form. A CLI
and an offline single-file web app (안올림 · 양식 변환기) built from the same Rust code. No
dependency outside this workspace: [`zipkit`](../zipkit) (ZIP), [`hanenc`](../hanenc) (CP949
and encoding detection), [`csvguard`](../csvguard) (CSV), and for now stand-ins for three
engines that have not merged yet (see [Stand-ins](#stand-ins)).

## 사용법

**처음 한 번.** 쇼핑몰에서 받은 주문서(엑셀이나 CSV)를 1번 칸에, 택배사·마켓의 빈 업로드
양식을 2번 칸에 놓으세요(양식 파일이 없으면 머리글만 적어도 돼요). 목표 양식의 열마다 원본의
어느 열을 넣을지 이름으로 짝을 지어 줍니다. `받는분 ↔ 수령인`, `받는분전화번호 ↔ 수령인연락처1`,
`우편번호 ↔ 우편`처럼 이름이 달라도 같은 뜻이면 고르고, 전화번호는 `010-1234-5678` 꼴로,
우편번호는 5자리로(엑셀이 지운 앞자리 0을 되살림), 주소는 상세주소와 이어 붙이는 단계까지
더해 둡니다. 맞지 않는 칸만 고르고, 필요하면 단계(날짜 모양, 숫자만, 고정값 `선불`, 글자
바꾸기, 대응표)를 더하세요. 취소된 주문 빼기, 한 칸에 여러 상품을 여러 줄로 펼치기, 같은 줄
하나만 남기기도 "줄 다루기"에서 합니다. 미리보기 10줄이 바로 바뀌고, 비어 있는 필수 칸이나
알아볼 수 없는 전화번호는 노랗게 표시됩니다.

**다음부터는 원본만.** 레시피를 이 브라우저에 저장하거나 파일로 내보내 두면, 다음에는 레시피를
고르고 새 주문서만 놓으면 바로 변환됩니다. 엑셀(.xlsx)로 받으면 `010…`, `06236` 같은 번호가
숫자로 바뀌지 않고 그대로 남고, 업로드 화면이 CSV를 원하면 요즘 화면용(UTF-8)이나 옛 화면용
(CP949) CSV로 받습니다. 특정 쇼핑몰·택배사 양식은 넣어 두지 않았어요(양식이 바뀌면 낡으니까요).
대신 일반 열 이름으로 된 예시 레시피 하나가 있습니다. 파일은 인터넷으로 나가지 않습니다.

## What it does

- **Reading** (`open`): `.xlsx` (ZIP, workbook, shared and inline strings, styles, merged
  cells, hidden sheets; the first visible sheet unless the recipe names one) and text tables
  (UTF-8, CP949, UTF-16; comma or tab). Cells are read as Excel shows them (`00000` keeps
  `06236`, dates through their format). The header row is found (title lines above it are
  skipped), blank headers are named by column letter, repeated ones numbered, merged cells below
  the header are filled with their top-left value (recipient cells merged down an order's lines).
  An old `.xls` is refused with a sentence on how to save it as `.xlsx`.
- **The form** (`template`): a blank form file gives the column order and the sheet name the
  output keeps; or headers typed in.
- **Suggestions** (`suggest`): each target column gets the source column with the same name,
  else the same normalized name (spaces, brackets, case), else one of the same kind from a table
  of generic synonyms (recipient, orderer, phone, second phone, postal code, address, detail
  address, product, option, quantity, memo, order number, amount, date, e-mail, invoice), and the
  steps that kind needs: `phone` for phone numbers, `zip5` for postal codes, `number` for
  quantities, and an address joined with its detail column when the form has no detail column.
- **Running** (`convert`): the recipe ([`sheetmap`](#stand-ins)) runs row steps (filter, explode,
  dedupe, sort) and then each output column's steps. Findings: required output columns left empty;
  values `phone`, `zip5`, `date` or `number` could not normalize (kept as they were); characters
  CP949 lacks when writing CP949.
- **Writing** (`write`): `.xlsx` with every cell's type decided up front (text cells stay text;
  only columns whose recipe ends in `number` are numbers), the header bold and frozen, the form's
  sheet name; or RFC 4180 CSV, UTF-8 with a BOM or CP949 (unmappable characters replaced by a
  look-alike or `?` and listed). Output is deterministic.

The recipe file (`.레시피.json`) is the column recipe plus the form's settings:

```json
{"sheetform":1,"title":"쇼핑몰 주문서 → 택배 송장",
 "source":{"sheet":null,"header_row":null},
 "target":{"sheet":"송장업로드","format":"xlsx","csv":"utf-8-bom","required":["받는분성명"]},
 "map":{"version":1,
   "columns":[{"name":"받는분성명","steps":[{"op":"col","col":"수령인"},{"op":"trim"}]},
              {"name":"받는분전화번호","steps":[{"op":"col","col":"수령인연락처1"},{"op":"phone","style":"hyphen"}]},
              {"name":"받는분주소(전체)","steps":[{"op":"join","cols":["배송지","상세주소"],"sep":" "}]},
              {"name":"운임구분","steps":[{"op":"const","value":"선불"}]}],
   "rows":[{"op":"filter","col":"주문상태","test":"ne","value":"취소"}]}}
```

Unknown versions are refused; reading and writing a recipe file gives the same text.

## CLI

```
sheetform inspect <file> [--sheet <name>] [--header-row <n>]   sheets, header row, columns, first rows
sheetform form <form file>                                   the form's sheet name and columns
sheetform suggest <source> (<form file> | --headers <a,b,c>) [-o <recipe.json>]
sheetform explain <recipe.json>                              the recipe in plain Korean
sheetform convert <source> <recipe.json> [-o <out>] [--json] convert; .xlsx or .csv as the recipe says

exit status: 0 done (convert: findings are listed on stderr), 1 the file or recipe was rejected,
2 usage or I/O error
```

```console
$ sheetform convert c-merged.xlsx c-invoice.json -o out.xlsx
7번째 줄 받는분전화번호: '010-123-456' 전화번호로 알아볼 수 없어 그대로 둠
8번째 줄 받는분전화번호: 꼭 채워야 하는 칸이 비어 있음
out.xlsx: 10 rows, 9 columns, 2 findings
$ sheetform explain a-invoice.json
'주문상태' 값이 '취소'인 줄은 뺌
받는분성명 ← 원본 '수령인' → 앞뒤 빈칸 지움
받는분전화번호 ← 원본 '수령인연락처1' → 전화번호 정리(010-1234-5678 꼴)
받는분주소(전체) ← '배송지', '상세주소'를 ' '로 이어 붙임
운임구분 ← 항상 '선불'
...
```

## Library and WASM

```rust
let plan = sheetform::Plan::from_json(&std::fs::read_to_string("송장.레시피.json")?)?;
let (_source, converted, written) = sheetform::run_file(&std::fs::read("주문서.xlsx")?, &plan)?;
for w in converted.warnings.iter().chain(&written.warnings) {
    eprintln!("{}", w.message(&converted.table.header));
}
std::fs::write(format!("송장.{}", written.ext), written.bytes)?;
```

The `wasm32` build exports `mem_alloc`, `mem_free` and `op_open`, `op_form`, `op_suggest`,
`op_check`, `op_example`, `op_convert` with the workspace convention
(`[u32 LE JSON length][JSON][bytes]`, options one JSON object); the reports are the same JSON
as `--json`. Only `src/wasm.rs` has `unsafe`.

## Stand-ins

Three engines this product bundles have not merged yet. `src/standin/` holds stand-ins with the
API of each one's contract, so the product, its gate and the app work now; when an engine
merges, its module goes away and `lib.rs` imports the crate.

| Module | Engine | Contract |
|---|---|---|
| `standin::xlsxread` | `xlsxread` (brief R2-01) | `Workbook::open(parts)`, `sheets()`, `read(i) -> Table { rows: Vec<Vec<Cell>>, merged, max_col }`, `Cell { value, display, formula }` |
| `standin::sheetmap` | `sheetmap` (brief R2-05) | recipe JSON with a version, `run(recipe, table) -> (Table, Vec<Warning { row, col, why }>)`, `validate`, `explain` |
| `standin::ooxml` | `ooxml` writer (PR #146) | `WorkbookWriter::new/start_sheet/push_row/finish -> Package { parts, report }`, `Value::{Empty, Text, Number}` |

The stand-ins read and do what this product needs and are tested only through it; the engines'
own gates (thousands of generated workbooks against openpyxl and LibreOffice, exhaustive phone and
postal-code generators) are theirs.

## How it is checked

`make verify.sheetform` (no network, no LibreOffice):

```
fixtures: 6 pairs (3 order-sheet shapes x 2 forms), 561 cells and 14 findings as expected; recipes round-trip; outputs read back; deterministic
forms and suggestions: 2 forms read; 15 suggested columns as a person would pick them, 운임구분 (no source column) left empty
sheetform robustness: 14000 mutated sources, forms and recipes, no panic
sheetform 100,000 rows: CSV 13.0 MB -> .xlsx 4.7 MB in 1666 ms (read, recipe, write, zip), read back equal
sheetform readers: 1,122 cells read back as expected by openpyxl, pandas, python csv
sheetform app: dist is fresh: sheetform.html 885,269 B, sheetform.artifact.html 885,083 B (WASM 623,992 B, budget 1,500,000 B)
app engine (dist/sheetform.html WASM + glue in Node): 6 files byte-identical to the CLI with identical reports; open, form, suggest, recipe round trip identical; garbage refused
```

The fixtures (`research/sheetform/make_fixtures.py`) render one list of true orders three
messy ways and compute the expected outputs from the true orders, never from the files:

- `a-mall.xlsx` (openpyxl): one row per product line, a status column with a cancelled order,
  postal codes as numbers formatted `00000`, order times as datetime cells;
- `b-legacy.csv` (CP949): a title line above the header, phone numbers as `01012345678`,
  `+82 10-…`, `031.123.4567`, `010 5555 0001`, postal codes that lost their leading zero,
  `1개` quantities, single-quantity lines of one order in one cell (`땅콩 500g / 호두 500g`), an
  emoji the encoding could not hold;
- `c-merged.xlsx` (hand-written SpreadsheetML): a hidden first sheet, a merged title row,
  recipient cells merged down an order's lines, rich text with phonetic runs, inline strings,
  `x:`-prefixed elements, 010 numbers stored as numbers (`1012345678`), the 1904 date system,
  rows and cells without `r`, an export glitch that repeats a line;

against a courier invoice form (`.xlsx`, sheet `송장업로드`) and a market upload form (CSV,
written as CP949). One order has an unusable phone number and one has none, so the findings are
part of the expectation.

`make verify-full.sheetform` adds LibreOffice (each `.xlsx` exported "as shown" must show every
cell, zeros included), rebuilds the WASM and the pages, and runs `apps/sheetform/tests/e2e.mjs` in
Chromium from `file://`, both editions: drop the order sheet and the blank form, check the
suggestions, finish the matching by hand, and the download equals the CLI's output for the fixture
recipe byte for byte; save and export the recipe, reload, pick it, drop only the next day's order
sheet, download = CLI; import a recipe file, CP949 CSV = CLI; 0 network requests, 0 console errors.

## License

MIT OR Apache-2.0.
