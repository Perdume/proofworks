# xlsxread

Reads the cells of an Excel workbook (`.xlsx`, `.xlsm`) and the text Excel shows for each.
No dependencies, `no_std`, no `unsafe`, builds for wasm32.

A tool that compares, merges or checks spreadsheets needs two things from every cell: the
value (`45306`, a number) and what the person sees in Excel (`2024-01-15`, `₩45,306`,
`00123`, `1,234.50원`, `오후 3:42`). Most readers give only the first, so a date shows up as
`45306`, a zip code `00123` as `123`, and an amount loses its `원`. xlsxread gives both, from
the cell's number format, and keeps the formula text next to the cached result.

It is the shared engine of the 안올림 office tools that read Excel files: 엑셀 비교 (compare
two workbooks), 엑셀 합치기 (merge many into one), 양식 변환기 (map a form onto a template) and
생기부 일괄 점검 (check school records in bulk).

The input is the package's parts by name; unzipping is the caller's job (the workspace's
`zipkit` in the browser bundles, any ZIP reader elsewhere). That keeps the engine free of
I/O and dependencies.

```rust
use xlsxread::{Workbook, SheetState, Value};

// parts: "xl/workbook.xml" -> bytes, ... (from any unzip)
let wb = Workbook::open(&|name| parts.get(name).map(|v| v.as_slice()))?;
for s in wb.sheets() {
    println!("{} {}", s.name, if s.state == SheetState::Visible { "" } else { "(hidden)" });
}
let t = wb.read(0)?;                         // a Table: rows of cells, merged ranges, width
for row in &t.rows {
    for cell in row {
        // cell.value:   Empty | Str | Num(f64, raw) | Bool | Err("#N/A") | Date { serial, iso }
        // cell.display: the text Excel shows, e.g. "2024-01-15", "₩1,235", "00123"
        // cell.formula: Some("SUM(A1:A3)") for a formula cell (its cached value is in value)
    }
}
```

## What it reads

| Part | What comes out |
|---|---|
| package | `_rels/.rels` to the workbook, the workbook's relationships to sheets, shared strings and styles, by type (Transitional and Strict OOXML), wherever the parts are (`../`, `%20`, absolute targets) |
| workbook | every sheet's name, position and state (`Visible`, `Hidden`, `VeryHidden`), `date1904`; a chart sheet reads as an empty table, a sheet whose part is missing as `Error::Missing` |
| shared strings | plain and rich text (runs joined), phonetic guides (`rPh`) left out, `_xHHHH_` escapes decoded (control characters, surrogate pairs, `_x005F_`) |
| styles | each cell style's number format: custom codes and the built-in ids, the locale-dependent ones (5-8, 14, 22, 27-36, 41-44, 50-58) as Korean Excel shows them |
| sheets | cells with or without `r`, rows with or without `r`, types `s`, `inlineStr`, `str`, `n`, `b`, `e` and `d` (ISO dates); formulas, with shared formulas moved to each cell (`A1` becomes `A2` one row down; out of the grid becomes `#REF!`) and array formulas; merged ranges (0-based, inclusive) |
| XML | namespace prefixes (`<x:c>`), entities and character references, CDATA, UTF-8 and UTF-16 parts, a DOCTYPE skipped and never expanded |

Formulas are not calculated: the value is the result Excel stored with the file.

## What `display` shows

The text the cell shows in Excel, from its number format:

- **General**: up to 15 significant digits, then `1.23457E+15`-style exponents, as
  LibreOffice shows it in a wide column. Excel narrows General to the column width (11
  characters by default), so it shows `123456789012` as `1.23457E+11`; a table has no
  column widths to go by.
- **Numbers**: `0`, `0.00`, `#,##0`, `00000` (leading zeros), `?` alignment, `%`, scaling
  commas (`#,##0,"천"`), literal text and `\` escapes, `_x` spaces, `*` fills (dropped),
  scientific and engineering notation (`##0.0E+0`), fractions (`# ?/?`, `# ??/16`), up to
  four sections with conditions (`[>=1000]#,##0;0`), colors ignored. Rounding is half up on
  the number's 15-digit decimal, as Excel does (`0.125` and `1.005` with `0.00` are `0.13` and `1.01`).
- **Dates and times**: `yyyy-mm-dd`, `m/d/yy`, `h:mm AM/PM`, `[h]:mm:ss`, `ss.000`, day and
  month names, `aaa`/`aaaa` (요일), `[$-412]` (오전/오후), the 1900 system with Excel's
  1900-02-29 and the 1904 system. Seconds round to the nearest, as in Excel.
- **Text** (`@` and the fourth section): the text with the section's literals.

The cell's value says what it is: a number under a date format is `Value::Date` with its ISO
text (`2024-01-15`, `2024-01-15T15:42:00`); a date outside 1900..9999 or a negative one
stays `Value::Num` and shows as a General number (Excel shows `####`).

## How it is checked

`make verify` (no network, no LibreOffice, about 30 s cold on 4 vCPU):

- **Hand-written workbooks**: a namespace prefix on every element, cells and rows without
  `r`, inline and rich text, phonetic runs, `_xHHHH_`, every cell type, shared and array
  formulas, 1904 dates, Strict OOXML with a UTF-16 part, Korean built-in formats, odd
  package paths, and the merged order sheet the 양식 변환기 reads. Their output is reviewed
  JSON (`tests/data/*.json`).
- **Recorded oracle**: 30 random openpyxl workbooks and their LibreOffice re-saves. 5,915
  cells show exactly what LibreOffice shows; the other 325 are the known differences below,
  with the text xlsxread is expected to show.
- **The workspace's `ooxml` writer**: 400 workbooks of adversarial text (control characters,
  literal `_x000D_`, CR/LF, emoji, NFD Hangul, U+FFFE) and 15-digit numbers in text columns,
  header rows and colored cells read back exactly (about 36,000 texts and 28,000 numbers).
- **Damaged and hostile input**: 30,000 mutated workbooks (truncation, flipped bytes,
  inserted fragments) without a panic; 260,000 random format codes against random values;
  50,000 random formula moves; the size limits; 4x the input takes about 4x the time, also
  for pathological text (escapes, references, entity look-alikes, long attribute lists).

`make verify-full` (Python 3 with openpyxl 3.1.5, LibreOffice 24.2) adds:

- **2,000 random workbooks** (`research/xlsxread/gen.py`: 56 number formats, the standard
  ones stored as built-in ids, dates in both systems, rich text, formulas, merges, hidden
  sheets) compared cell by cell with openpyxl's values, formulas, merged ranges and sheet
  states, with LibreOffice's CSV export "as shown", and with LibreOffice's own re-save of
  each workbook read back. Every difference has to be one of the known kinds
  (`research/xlsxread/oracle.py`), or the gate fails. Last run: 682,437 comparisons
  (348,976 values, 333,461 shown texts), 23,511 known differences, 0 unexplained, in
  4.5 minutes. Most known differences are out-of-range dates: the generator puts date
  formats on any number on purpose.
- **Drift**: the recorded subset and the hand-written fixtures regenerate byte for byte.

### Known differences

| Where | Difference | xlsxread follows |
|---|---|---|
| LibreOffice | counts 1900 dates without the fictitious 1900-02-29, so dates before March 1900 are one day off | Excel |
| LibreOffice | truncates times to the second | Excel (rounds) |
| LibreOffice | shows digits past the 15th, writes 3-digit exponents | Excel |
| LibreOffice | rounds the binary value; at an exact half of the 15-digit decimal the last digit can differ | Excel (decimal, half up) |
| LibreOffice | fractions at a half round to even | Excel |
| LibreOffice | ignores a text format on text with line breaks; shows a number in an `@` cell in full | Excel |
| LibreOffice | shows -0 | Excel (0) |
| LibreOffice | writes small numbers in General without an exponent when the format adds literal text (`General"개"`) | Excel |
| LibreOffice | re-saves a few numbers rounded to 15 significant digits, which can move the last shown digit | the stored number |
| LibreOffice | formats a `DATE()` result as a date though the file says General | the file |
| openpyxl | keeps `_xHHHH_` escapes, reads 1900 dates before March one day off, gives `#VALUE!` for dates it cannot represent | Excel |
| Excel | shows `####` for a date out of range or negative | the number in General |
| Excel | narrows General to the column width | a wide column |
| Excel | locale-dependent built-in formats follow the system locale | Korean (ko-KR) |

## Limits

- A sheet: at most 10,000,000 cells, counting the empty cells that fill gaps
  (`Limits::max_cells`); filling gaps may use at most 64 cells per byte of sheet XML plus
  2,000,000, so a small file cannot claim the whole grid. Shown text and formulas together
  at most 64 bytes per input byte plus 16 MiB (a shared formula copied to a million cells).
- A string at most 1 MiB (`Limits::max_text`); nesting at most 256; rows and columns within
  Excel's grid (1,048,576 x XFD). A number format over 1,024 characters counts as General.
- Past a limit, `read` returns `Error::Limit` with the limit's name. Damaged XML gives
  `Error::Xml`, a missing part `Error::Missing`.

One million cells (a 7.7 MB file, 39.5 MB of sheet XML) take about 1.3 s with the command
line tool, unzip and output included, and about 290 MB of memory at the peak.

## Command line

```console
$ xlsxread 주문.xlsx --sheets
1	주문내역	visible
2	코드표	hidden
$ xlsxread 주문.xlsx --sheet 주문내역      # tab-separated, each cell as Excel shows it
$ xlsxread 주문.xlsx --json                # every sheet: type, value, shown text, formula
```

A directory of unzipped parts works in place of the file, and `-` (or no file) reads the
workbook from standard input. The tool has its own unzip (stored and deflate, CRC-checked;
encrypted entries refused). Exit status: 0 read, 1 not a workbook xlsxread can read (not a
ZIP, damaged XML, a missing part, a size limit), 2 a usage or I/O error. `--help`,
`--version` and the rest follow the workspace's [command-line rules](../../CLI.md); `--json`
is the workbook's content rather than a report, so it is one object for the workbook, not
the rules' JSON Lines report.

## License

MIT or Apache-2.0, at your option.
