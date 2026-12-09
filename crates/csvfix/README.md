# csvfix

Open CSV files in Excel without breaking them. csvfix reads a CSV (any of UTF-8, UTF-8 with
BOM, CP949, UTF-16; comma, tab, semicolon or pipe), says in plain Korean what Excel would do
to it when opened by double-click, cell by cell, and writes a version that survives:

| Excel on double-click | example | csvfix |
|---|---|---|
| Korean garbled (UTF-8 without BOM) | `이름` → `�대쫫` | detected, every output re-encoded |
| leading zeros dropped | `01012345678` → `1012345678` | `.xlsx` keeps the column as text |
| digits past 15 become 0 | `1234567812345678` → `1234567812345670` | same |
| 12+ digits in scientific notation | `202412090001` → `2.02412E+11` | same |
| dates and times | `1-2`, `SEP1`, `2026-12`, `1:2` | kept as written |
| formulas run | `=…`, `+82 10…`, `@SUM(…)` | text in `.xlsx`; `'` guard for CSV |
| other number shapes | `(123)`, `123-`, `1.50`, `.5`, `1E5`, `true` | kept as written |
| one column | `;` or `|` separated | split correctly |

## 쓰는 법 (개발자가 아니어도)

1. [csvfix.html](https://github.com/Perdume/proofworks/raw/main/apps/csvfix/dist/csvfix.html)을 받아요
   (링크를 열고 Ctrl+S, 또는 마우스 오른쪽 단추 → "다른 이름으로 링크 저장").
2. 받은 파일을 더블클릭하면 브라우저에서 열려요. 인터넷이 없어도 되고, 파일은 이 컴퓨터 밖으로 나가지 않아요.
3. CSV 파일을 화면에 끌어다 놓으면, 엑셀에서 바로 열었을 때 바뀌는 칸이 빨갛게 보여요.
   **바꿔서 받기**를 누르면 값이 그대로 남는 엑셀 파일(.xlsx)이 저장돼요.
   옛 프로그램(관공서·은행 업로드)에 낼 CSV, 웹에 올릴 CSV로도 받을 수 있고, 여러 파일을 한 엑셀 파일로 모을 수도 있어요.

## Outputs

- **xlsx** (recommended): every value exactly as written. A column becomes text (`@`) when its
  header names an identifier (전화, 우편, 계좌, 카드, 코드, phone, zip, …) or any of its values
  would lose a leading zero, digits or its shape; other columns keep canonical decimals with at
  most 15 significant digits as numbers (with a number format that shows every digit) and
  everything else as text. Header row bold, frozen, with filter buttons. Several files become
  one workbook, a sheet each; more than 1,048,576 rows are split into sheets with the header
  repeated. Built with [`ooxml`](../ooxml) and zipped with [`zipkit`](../zipkit).
- **excel-csv**: UTF-8 with BOM, CRLF. Korean shows correctly; Excel still converts values.
- **legacy-csv**: CP949, CRLF, for programs that only read the old Windows encoding. Characters
  CP949 cannot hold are replaced (look-alike, `?`, dropped, or `&#N;`) and listed with their
  row and column.
- **web-csv**: UTF-8 without BOM, LF.

Options: Mac (decomposed) Hangul composed to NFC (on by default), spaces around values
trimmed, and for CSV outputs a formula guard that puts `'` before values Excel would run.

## CLI

```
csvfix check [--to TARGET] [--json] FILE...       what Excel does to each file (exit 1 if values change)
csvfix convert [--to xlsx|excel-csv|legacy-csv|web-csv] [-o OUT] FILE...
    reading:  --encoding NAME  --delimiter ,|tab|;|pipe  --header yes|no  --text-cols A,C
    writing:  --formula-guard  --trim  --no-nfc  --fallback similar|question|drop|ncr
```

## Library and WebAssembly

`csvfix::load` → `csvfix::analyze` → `csvfix::convert`; `csvfix::excel::reading(value)` is the
per-value Excel model, `csvfix::csv` the reader (equal to `csvguard::reader` for commas) and
writer. `src/wasm.rs` exports `mem_alloc`, `mem_free`, `op_analyze` (one file → JSON report)
and `op_convert` (packed files → JSON summary + output bytes) in the convention of the
Anollim apps; `apps/csvfix` is the offline page built on it.

## How it is checked

`make verify` (quick) and `make verify-full` (LibreOffice, openpyxl, Chromium); see the
[Makefile](Makefile). In short: the reader equals csvguard's on all 488,280 short documents;
18 fixed files have reviewed diagnoses; every output reads back to the exact values; the
page's WASM gives the CLI's bytes; in Chromium the page makes no network request and its
downloads equal the CLI's; LibreOffice shows every `.xlsx` cell as written and agrees with
every prediction except documented Excel-only rules (research/csvfix/lo_compare.py).

The Excel model (src/excel.rs) follows Microsoft's documentation (15 significant digits,
General format's scientific display from 12 digits, date recognition, formulas) and is
compared with LibreOffice; it describes Excel under Korean or US settings. Where Excel itself
varies (newer Microsoft 365 builds can turn some conversions off under Data > Data options)
csvfix reports the default behaviour.

Zero external dependencies; `#![deny(unsafe_code)]` with unsafe only in the WASM exports.
