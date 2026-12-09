# sheetmerge

Merge many Excel and CSV files into one table. Branch, class and monthly files that should be
one list arrive as dozens of `.xlsx` and `.csv` files whose columns are in a different order,
with a title row above the header in some, `연락처` in one and `전화번호` in another, total
rows at the bottom, CP949 next to UTF-8. sheetmerge reads them all, finds each header row,
lines the columns up by name, stacks the rows and writes an `.xlsx` that keeps every value as
it was.

## 쓰는 법 (개발자가 아니어도)

1. [sheetmerge.html](https://github.com/Perdume/proofworks/raw/main/apps/sheetmerge/dist/sheetmerge.html)을 받아요
   (링크를 열고 Ctrl+S, 또는 마우스 오른쪽 단추 → "다른 이름으로 링크 저장").
2. 받은 파일을 더블클릭하면 브라우저에서 열려요. 인터넷이 없어도 되고, 파일은 이 컴퓨터 밖으로 나가지 않아요.
3. 합칠 파일을 한꺼번에 끌어다 놓으면 표마다 찾은 머리글 줄과 열 맞춤이 보여요. 같은 뜻인 열은 끌어서 겹치고,
   필요 없는 열은 빼고, **합쳐서 받기**를 누르면 합친 엑셀 파일이 저장돼요. 뺀 줄(빈 줄, 합계 줄, 중복)은 둘째 시트에 남아요.

## What it does

| step | how |
|---|---|
| read | `.xlsx`/`.xlsm` (sheets, hidden state, cached formula values, dates through the cell format; [`xlsxread`](#engines)), CSV/TSV/TXT in UTF-8, UTF-8 with BOM, CP949 or UTF-16 ([`hanenc`](../hanenc)) with `,` tab `;` `|`, ZIP archives of those ([`zipkit`](../zipkit); CP949 names without the UTF-8 flag and macOS decomposed names read correctly; `__MACOSX`, `.DS_Store`, `~$` lock files skipped). Old `.xls`, password-protected workbooks and nested ZIPs are reported, not guessed at. |
| sheets | the first visible sheet of each workbook, every visible sheet, or the sheets with one name (by default the name most workbooks have); hidden sheets on request; empty sheets skipped |
| header row | the first of the top 30 rows that fills at least 60% of the table's usual width with distinct words (no numbers, amounts or dates): title rows (`부산 지점 3월 주문 내역`), notes and blank rows above the table are passed over. Wrapped header cells (`주문\n번호`) are joined. Can be set per table. |
| columns | [`tablediff::align_headers`](../tablediff): exact name, then the same name up to spacing, case, width, punctuation and a bracketed unit (`금액(원)` = `금액`, `주문 번호` = `주문번호`). Columns that probably mean the same and never meet in one table (`연락처`/`전화번호`, `이름`/`성명`, …) are offered as suggestions, never joined silently. Columns blank from top to bottom are left out. The person can join, drop and rename columns. |
| rows | [`tablediff::merge`](../tablediff): rows in file and sheet order under the merged header; a source column (`출처`: file name, and the sheet when a file gives several); blank rows and total rows (`합계`, `소계`, `총계`, `Total`, … as the first filled cell) left out; rows equal to an earlier row in every column left out on request. Output rows = input rows − duplicates − rows left out, every input row accounted for once. |
| values | Excel cells are taken as Excel shows them, except numbers shown only with thousands separators or a currency sign (`1,000`, `₩12,500`): those become the number (`1000`), so they stay numbers. |
| write | **xlsx** (recommended, [`ooxml`](../ooxml)): a column is text when its header names an identifier (전화, 연락처, 우편, 계좌, 사번, 주문번호, 송장, code, phone, …) or any value is a digit code with a leading zero or more than 15 digits; elsewhere canonical decimals of at most 15 digits are numbers, everything else text. Header bold, frozen, with filter buttons. A second sheet `빠진 줄` lists every row left out with its source, row number and reason. **excel-csv**: UTF-8 with BOM, CRLF. **legacy-csv**: CP949, CRLF; characters CP949 cannot hold become a look-alike (or `?`) and are listed. |

## Command line

```
sheetmerge plan [--sheets first|all|same] [--sheet-name NAME] [--hidden] [--header N:S:ROW] FILE...
sheetmerge merge [plan options] [--join A=B] [--join-suggested] [--drop NAME] [--rename OLD=NEW]
                 [--to xlsx|excel-csv|legacy-csv] [--source-col NAME | --no-source] [--dedupe]
                 [--keep-blank] [--keep-totals] [--tsv] [--json] [-o OUT] FILE...
sheetmerge merge --opts JSON FILE...     # the options the web page sends
```

```
$ sheetmerge plan 1-서울.xlsx 2-부산.xlsx 3-대구.csv 4-광주.csv
...
합칠 표 4개:
  1-서울.xlsx — 머리글 1행, 3행 × 7열
  2-부산.xlsx — 머리글 3행, 5행 × 7열
  3-대구.csv — 머리글 1행, 2행 × 7열
  4-광주.csv — 머리글 1행, 2행 × 8열

같은 열일 수 있어요 (--join A=B 또는 --join-suggested):
  연락처 = 전화번호
$ sheetmerge merge --join 연락처=전화번호 *.xlsx *.csv
sheetmerge: 표 4개, 12행 → 9행 (중복 0, 빈 줄·합계 줄 3)
sheetmerge: 합친 표 (4개 파일).xlsx
```

Exit status: 0 merged, 1 merged but some files could not be read (each reported), 2 usage or I/O error.

## WebAssembly

`src/wasm.rs` exports `mem_alloc`, `mem_free`, `op_load` (read packed files and keep them;
JSON books and plan), `op_plan` (JSON plan for sheet and header-row options) and `op_merge`
(JSON summary and preview, then the output file; `dry` for the preview only), with the
workspace convention `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` and results
`[u32 LE JSON length][JSON][binary]`. The page is [`apps/sheetmerge`](../../apps/sheetmerge).

## Engines

`tablediff` (R2-02), `hanenc`, `ooxml`, `zipkit` from this workspace, nothing from outside
(`make hygiene.sheetmerge`). The workbook reader is `src/standin/xlsxread.rs`, a stand-in with
the API of the `xlsxread` engine (R2-01) agreed with its thread; it reads shared and inline
strings, numbers, booleans, errors, dates through the cell style's number format, cached
formula values, merged ranges and hidden sheets. When `xlsxread` merges, the stand-in is
replaced by the dependency and only `use` paths change.

## Gates

`make verify.sheetmerge` (no network, ~35 s cold on 4 vCPU) and `make verify-full.sheetmerge`
(openpyxl, LibreOffice, Playwright): see the comment at the top of the [Makefile](Makefile).
The fixture bundle (`tests/data`, written by [`research/sheetmerge/make_fixtures.py`](../../research/sheetmerge/make_fixtures.py))
carries its expected tables: the generator derives them from the records it writes, not by
running sheetmerge.
