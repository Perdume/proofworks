# xlslegacy

Reads the old `.xls` files that banks, schools and government systems still hand out, into
the same tables as the workspace's `.xlsx` reader ([`xlsxread`](../xlsxread)): every cell's
value and the text Excel shows for it. No dependencies, `no_std`, no `unsafe`, builds for
wasm32.

"Excel download" on a Korean bank or 나이스-style site gives a file named `.xls` that is one
of three different things:

| Kind | What it is | `detect` |
|---|---|---|
| **Excel 97-2003** | a compound file whose `Workbook` stream holds BIFF8 records (also Excel 5.0/95, BIFF5, in a `Book` stream) | `Kind::Cfb` (`Kind::Biff` for a bare record stream) |
| **HTML** | a web page with one or more `<table>`s, often in `euc-kr`, sometimes written by Excel itself ("Web page") | `Kind::Html` |
| **Excel 2003 XML** | SpreadsheetML 2003, one XML document with every sheet | `Kind::Xml2003` |

xlslegacy reads all three. It is the engine behind the office tools that take bank
statements and school exports: 급여명세서 (payslips), 송장 양식 (shipping forms), 입금 대조
(deposit matching), and next to `xlsxread` in 엑셀 비교, 엑셀 합치기 and 양식 변환기.

```rust
let bytes = std::fs::read("거래내역.xls")?;
match xlslegacy::detect(&bytes) {
    xlslegacy::Kind::Zip => { /* really an .xlsx: hand it to xlsxread */ }
    _ => {}
}
let wb = xlslegacy::open(&bytes)?;            // any of the three kinds
for s in wb.sheets() {
    println!("{} {:?}", s.name, s.state);     // Visible, Hidden, VeryHidden
}
let t = wb.read(0)?;                          // a Table: rows of cells, merged ranges, width
for row in &t.rows {
    for cell in row {
        // cell.value:   Empty | Str | Num(f64, raw) | Bool | Err("#N/A") | Date { serial, iso }
        // cell.display: the text Excel shows, e.g. "2024-01-15", "1,234,567원", "00123"
        // cell.formula: Some("SUM(D4:D2603)") when the file keeps the formula
    }
}
```

`biff8::open(stream)`, `html::open(bytes)` and `xml2003::open(bytes)` open one kind
directly; a product that already unpacks compound files (the workspace's `cfbkit`) hands
`biff8::open` the `Workbook` stream. `Workbook::kind`, `Workbook::charset` and
`Workbook::date1904` say what was read.

### Same shape as xlsxread

`Workbook`, `SheetInfo`, `SheetState`, `Table`, `Cell`, `Value` and `Range` have
`xlsxread`'s field names and meanings, and the number formats, dates and shown text come
from the same code (`numfmt.rs`, `date.rs`, `dec.rs` and `xml.rs` are byte-for-byte copies,
checked by `make verify-full`). Engines in this workspace do not depend on each other, so a
product that reads both converts with one `match`:

```rust
fn cell(c: xlslegacy::Cell) -> xlsxread::Cell {
    use xlslegacy::Value as L;
    use xlsxread::Value as X;
    let value = match c.value {
        L::Empty => X::Empty,
        L::Str(s) => X::Str(s),
        L::Num(n, raw) => X::Num(n, raw),
        L::Bool(b) => X::Bool(b),
        L::Err(e) => X::Err(e),
        L::Date { serial, iso } => X::Date { serial, iso },
    };
    xlsxread::Cell { value, display: c.display, formula: c.formula }
}
```

## What it reads

### Excel 97-2003 and 5.0/95 (BIFF8, BIFF5)

| Records | What comes out |
|---|---|
| compound file | version 3 and 4, FAT, DIFAT and mini FAT chains with loop guards; the `Workbook` or `Book` stream; an encrypted `.xlsx` (`EncryptionInfo`) is named as one |
| `BOF`, `BOUNDSHEET` | sheets in tab order with their state (a chart sheet reads as an empty table); wrong sheet offsets fall back to the sheets in stream order |
| `SST` + `CONTINUE` | shared strings cut anywhere: inside one-byte or two-byte characters (each continuation starts with a new flags byte, so a string can change width at the cut), right after a string's header, inside rich text runs and phonetic data |
| `LABELSST`, `LABEL`, `RSTRING`, `NUMBER`, `RK`, `MULRK`, `BOOLERR` | text, numbers (RK integers, x100 and 30-bit floats), booleans, errors |
| `FORMULA` (+ `STRING`) | the cached result (number, text, boolean, error, empty text) and the formula's text: every operator, the built-in functions of MS-XLS's function table, add-in functions (`_xlfn.` removed), names, 3-D references, external sheets, shared formulas (`SHRFMLA`, moved to each cell), array formulas (`ARRAY`, on their top-left cell, as in `.xlsx`), constant arrays |
| `FORMAT`, `XF`, `DATEMODE` | each cell's number format, so dates are `Value::Date` and every cell shows what Excel shows; the 1904 date system |
| `MERGEDCELLS` | merged ranges, 0-based and inclusive |
| `CODEPAGE` | BIFF5 byte strings: 949 as CP949, 1252 and the rest as windows-1252; a file without one is read as CP949 |
| `FILEPASS` | `Error::Encrypted` with the method: RC4, RC4 CryptoAPI or XOR obfuscation |

Embedded charts (a nested `BOF`..`EOF`) are skipped, so their records do not become cells.

### HTML

The page becomes **one sheet**, laid out as Excel lays out an HTML file it opens: every
top-level `<table>` in document order, one row per `<tr>`, and each run of text outside the
tables (a title, an account line, a footnote) as its own row in column A. Blank lines are
left out. `rowspan` and `colspan` place the cells after them as a browser does, and each
spanned cell is a merged range. A table inside a cell becomes that cell's text.

- **Text stays text.** `0012345`, `010-1234-5678` and `10,000` are strings as written,
  unless the page says otherwise in Excel's terms: `mso-number-format` in the cell's
  `style`, or in a `<style>` rule for its class or for `td` (`\@` is text; any other format
  reads the text as a number, with thousands commas, a currency sign, `%` or parentheses,
  or for a date format as a date, and shows it through the format; Excel's named formats
  such as `Percent` and `Short Date` included), and Excel's own attributes `x:num`,
  `x:str`, `x:bool`, `x:fmla`.
- `<br>` and block elements are line breaks inside the cell; white space collapses as in a
  browser; character references and the usual named entities are decoded; `&nbsp;` at the
  ends of a cell is dropped like a space.
- The sheet is named by Excel's `<x:Name>`, else `<title>`, else `Sheet1`. `<script>`,
  `<style>`, `<head>` and comments are not shown.

### Excel 2003 XML

`Worksheet` (name, `SheetHidden`, `SheetVeryHidden`), `Table`, `Column`, `Row` and `Cell`
with `ss:Index` gaps and `ss:Span`, `ss:MergeAcross` and `ss:MergeDown`, `Data` of every
`ss:Type` (rich text joined), `ss:Formula` turned from `R1C1` into `A1`, styles through
`ss:Parent` and `Default` with custom and named number formats, `Date1904`. Comments and
phonetic text are not part of a cell's value.

## Character sets

HTML and XML files say `euc-kr`, `ks_c_5601-1987`, `utf-8` or nothing. xlslegacy decodes
them itself, so a product needs nothing else:

1. a byte order mark (UTF-8, UTF-16 LE or BE), or UTF-16 without one (every other byte
   zero);
2. the page's `<meta charset>` / `http-equiv` or the XML declaration's `encoding`;
3. otherwise UTF-8 if the bytes are valid UTF-8, else CP949.

`euc-kr` and `ks_c_5601-1987` are read as **CP949** (Unified Hangul Code), as browsers and
Windows read them: bank exports labelled `euc-kr` hold syllables like `똠` and `햏` that
only CP949 has. The table is inside the engine (19 KB: the KS X 1001 grid and a bitmap of
which syllables are KS X 1001's; the UHC extension follows from it in code point order)
rather than taken from the workspace's `hanenc`, so the engine stays usable alone. The
tests compare it with `hanenc` on all 65,536 byte pairs (17,048 characters) and on random
byte strings, errors included (WHATWG `euc-kr` decoder behaviour, U+FFFD for each).
`Workbook::charset` says which character set was used.

## How it is checked

`make verify` (no network, no LibreOffice, about 30 s cold on 4 vCPU):

- **The gate, recorded**: 37 openpyxl workbooks saved by LibreOffice as "MS Excel 97" (24
  random workbooks from xlsxread's generator, 12 formula workbooks and the bank statement:
  2,600 transactions in Korean, amounts in `#,##0` and `#,##0"원"`, date-times, account
  numbers with leading zeros, blanks, merged title and total rows, a hidden sheet, memos
  long enough that the shared strings are cut by `CONTINUE`). All 19,453 cells, the sheet
  names and states and the merged ranges equal the recorded reading, numbers to the bit.
- **Hand-made files** (`research/xlslegacy/handmade.py`, written record by record from
  MS-XLS and MS-CFB): strings cut by `CONTINUE` in every way, every cell record, shared
  formulas, a chart inside a sheet, 1904 dates, BIFF5 in CP949, a bare record stream,
  wrong sheet offsets, XOR obfuscation; LibreOffice's RC4-encrypted `.xls` and encrypted
  `.xlsx`; a bank's euc-kr HTML (title lines, `rowspan`, `colspan`, `&nbsp;`, `<br>`,
  leading zeros, a total row, a nested table), Excel's own HTML, UTF-16 HTML; Excel 2003
  XML in UTF-8 and in euc-kr. Their output is reviewed JSON.
- **Damaged and hostile input**: 32,000 mutated files (flipped bytes, cuts, records with
  wrong lengths and types, records dropped and repeated, inserted tags and spans) without
  a panic; the size limits; 4x the input takes about 4x the time, also for 13,000-operator
  formula chains, 60,000 nested parentheses, 64 KiB shared formulas used by every cell,
  rowspans over every column, and compound files of many streams.

`make verify-full` (Python 3 with openpyxl 3.1, LibreOffice 24.2) adds:

- **The oracle** (`research/xlslegacy/oracle.py`): 801 workbooks (400 random workbooks
  from xlsxread's generator, 400 formula workbooks, the full-size bank statement) saved
  by LibreOffice as Excel 97-2003 and as `.xlsx`. Every value openpyxl reads from the
  original equals xlslegacy's from the `.xls` (text exactly, numbers exactly, dates as
  serials, sheet names, states and merged ranges), every formula equals the text typed
  into the original, and every cell equals what xlsxread reads from LibreOffice's `.xlsx`
  (kind, value, shown text, formula). Each difference has to be a known kind below, or
  the gate fails. Last run: 111,516 original values (formula texts included) and
  111,516 cells against xlsxread, 27,151 known differences, 0 unexplained, in about
  1.5 minutes.
- **The hand-made files against values written by hand** (`handmade.py --check`).
- **Drift**: the recorded subset, the hand-made files and the CP949 tables regenerate
  byte for byte; `numfmt.rs`, `date.rs`, `dec.rs` and `xml.rs` equal xlsxread's.
- **100 MB**: 25 MB and 100 MB of BIFF8, HTML and Excel 2003 XML; the time grows 3.3 to
  4.3 times for 4 times the input (about 2 s for 100 MB).

### Known differences

| Kind | Difference | xlslegacy follows |
|---|---|---|
| `lo-15-digits` | LibreOffice's `.xlsx` keeps 15 significant digits (`0.333333333333333`), its `.xls` all 17 | the `.xls` (equal to the original) |
| `lo-15-digits-shown` | the shown text of such a number | the `.xls` |
| `lo-bool-function` | LibreOffice writes the constants `TRUE`/`FALSE` in a formula as `TRUE()`/`FALSE()` in `.xlsx`, as constants in `.xls` | the `.xls` |
| `lo-formatted-text-formula` | LibreOffice's `.xls` stores 0 as the result of a text formula in a cell with a number format (its `.xlsx` keeps the text) | the `.xls` as written |
| `lo-error-formula` | LibreOffice saves an error value as a formula; in `.xls` always the token `#N/A` (the cached error is right) | the `.xls` as written |
| `lo-veryhidden` | LibreOffice has no "very hidden" sheets; it saves them as hidden | the `.xls` |
| `openpyxl-xhhhh` | openpyxl leaves `_xHHHH_` escapes as written | Excel (decoded) |
| `openpyxl-date-limit` | openpyxl gives `#VALUE!` for a date it cannot represent | the number |

## Limits and gaps

- A sheet: at most 10,000,000 cells, counting the empty cells that fill gaps and the cells
  a rowspan or colspan covers (`Limits::max_cells`), and at most 64 such cells per input
  byte plus 2,000,000; shown text and formulas at most 64 bytes per input byte plus
  16 MiB; formula tokens decompiled at most 64 per stream byte plus 16 MiB (a shared
  formula used by every cell). A string at most 1 MiB (`Limits::max_text`). Past a limit,
  `read` returns `Error::Limit` with its name.
- **Encrypted files are not opened.** A `FILEPASS` record gives `Error::Encrypted` naming
  the method; RC4 decryption (Excel's default "password to open") is later work.
- Excel 2.x-4.0 files (BIFF2-4) are `Error::Unsupported`.
- Formula text drops `tAttrSpace` spacing (`=A1 + B1` reads as `A1+B1`).
- LibreOffice's HTML export puts numbers in `sdval` attributes; those are not read, so
  such cells are text unless `mso-number-format` says otherwise.
- Formulas are not calculated: the value is the result stored with the file (HTML has
  none; its `x:fmla` formula is kept with the shown text as the value).

The 2,600-row bank statement (1.8 MB) reads in about 0.05 s with the command line tool,
JSON output included.

## Command line

```console
$ xlslegacy 거래내역.xls                    # first sheet, tab-separated, as Excel shows it
거래내역 조회 결과
계좌번호 : 012-34-567890   예금주 : 홍길동
번호	거래일	적요	입금액	출금액	잔액	메모
1	2026-03-02	타행이체	1,000,000		1,500,000	00123
2	2026-03-05	자동이체\n보험료		35,000	1,465,000	0012
$ xlslegacy 통합.xls --sheets
1	시트1	visible
2	Hidden	hidden
$ xlslegacy 거래내역.xls --kind             # cfb, biff, html, xml2003, zip, text, unknown
html
$ xlslegacy 거래내역.xls --json             # every sheet: type, value, shown text, formula
{"kind":"html","charset":"cp949","date1904":false,"sheets":[ ...
```

`-` (or no file) reads standard input. Exit status: 0 read, 1 not a workbook xlslegacy can
read (another kind of file, damaged, password-protected, a size limit), 2 a usage or I/O
error. `--help`, `--version` and the rest follow the workspace's
[command-line rules](../../CLI.md); `--json` has xlsxread's shape plus `kind` and
`charset`, one object for the workbook.

## License

MIT or Apache-2.0, at your option.
