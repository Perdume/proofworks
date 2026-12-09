# ooxml

A zero-dependency, `no_std`, `unsafe`-free SpreadsheetML (`.xlsx`) writer that keeps every
cell exactly as given, and a reader for checking what it wrote. Builds for wasm32.

Open a CSV in Excel and it rewrites the data: `010-1234-5678` stays, but `01012345678` loses
its leading zero, `00123` becomes `123`, `1-2` becomes a date, `1E5` becomes `100000`, a
12-digit number shows as `1.23457E+11`, and a 16-digit card or order number is stored as
`4123456789012340` (Excel keeps 15 significant digits). An `.xlsx` decides each cell's type
up front, so none of that happens:

- `Value::Text` is a shared string. Excel never reinterprets it.
- `Value::Number` must be a canonical decimal of at most 15 digits (`number_shape`), the
  numbers Excel stores and shows exactly. It gets a number format with exactly its decimals
  (`0`, `0.00`, ...), so `123456789012` shows as `123456789012` and `3.10`-style values are
  not produced. Anything else is written as text and reported.
- Text is escaped with the `ST_Xstring` rules: control characters as `_xHHHH_`, a literal
  `_x000D_` as `_x005F_x000D_`, carriage returns as `&#13;`, leading and trailing spaces
  kept with `xml:space="preserve"`.
- Excel's limits are enforced and reported in `Report`, never silently: cells over 32,767
  UTF-16 units are cut, cells beyond column 16,384 dropped, sheets over 1,048,576 rows split
  into `Name (2)`, ... with the header rows repeated, sheet names Excel refuses renamed.
- Header rows bold and frozen, optional filter buttons, column widths estimated (Hangul and
  other wide characters count double), and `text_columns` formatted as Text (`@`) so values
  typed into them later stay text.

The output is a list of parts (name and bytes). Zip them (the workspace's `zipkit`, or any
ZIP writer, `[Content_Types].xml` first) to get the file.

```rust
use ooxml::{SheetOptions, Value, WorkbookWriter};

let mut wb = WorkbookWriter::new();
wb.start_sheet("주문", SheetOptions { header_rows: 1, text_columns: vec![0, 2], autofilter: true });
wb.push_row(&[Value::Text("주문번호"), Value::Text("받는분"), Value::Text("휴대폰"), Value::Text("금액")]);
wb.push_row(&[Value::Text("20261209000000000123"), Value::Text("김민준"), Value::Text("01012345678"), Value::Number("12000")]);
let pkg = wb.finish();
assert!(pkg.report.is_clean());
for part in &pkg.parts { /* zip part.name -> part.data */ }
```

Cells can also carry a look, for reports that mark cells (a comparison, a validation):
`push_row_styled(&[(Value, Look)])` with `Look { fill, bold, text }`, where `fill` is
`Fill::Added` (light green), `Fill::Removed` (light red), `Fill::Changed` (light yellow) or
`Fill::None`, and `text` gives a text cell the `@` format. Number cells keep the format that
shows their digits; a row of default looks is written byte for byte as `push_row` writes it.

## How it is checked

`make verify` (no LibreOffice, about 20 s):

- 10,000 workbooks (19,968 tables, 506,449 cells) of adversarial cells (control characters,
  literal `_x000D_`, CR/LF/tab, leading and trailing spaces, emoji and ZWJ sequences, NFD
  Hangul, U+FFFE, formula-like and date-like text, numbers of up to 15 digits) written and read
  back with the crate's reader: 0 mismatches; every part well-formed.
- `ST_Xstring` escaping of 100,000 adversarial strings decodes back exactly; 100,000 canonical
  numbers survive the trip through an IEEE double with their digits; output is deterministic.
- Limits: the 32,767-unit cell, column 16,384, a sheet of 1,048,581 data rows split with the
  header repeated, sheet name rules, styles. 100,000 rows x 5 cells in about 0.2 s.

`make verify-full` (Python + openpyxl 3.1.5, LibreOffice 24.2): 10,000 tables (230,899 cells)
zipped with Python's `zipfile`, then read by openpyxl, exported by LibreOffice as CSV "as
shown", and re-saved by LibreOffice as `.xlsx` to check that numbers stay numbers and text
stays text. 0 unexplained mismatches; the two reader gaps below are predicted exactly by a
model of each reader (`research/ooxml/oracle.py`).

## Reader gaps found

See [FINDINGS.md](FINDINGS.md): openpyxl 3.1.5 does not decode `ST_Xstring` escapes (a cell
holding a control character or the text `_x000D_` comes back escaped), and LibreOffice folds a
CR next to an LF inside a cell into one line break. Excel decodes and keeps both; the writer
follows ECMA-376 and Excel.

## Command line

```console
$ ooxml write --header-rows 1 --text-cols 0,2 --autofilter orders.tsv out/
$ (cd out && zip -X -r ../orders.xlsx '[Content_Types].xml' _rels docProps xl)
$ ooxml dump out/
```
