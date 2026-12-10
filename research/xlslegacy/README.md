# xlslegacy research scripts

The oracle and fixtures behind `crates/xlslegacy` (`make verify-full.xlslegacy` runs all of
it; LibreOffice 24.2 with its Python-UNO bridge and openpyxl 3.1, both already installed,
no network).

| Script | What it does |
|---|---|
| `oracle.py XLSLEGACY XLSXREAD CORPUS WORK [--record DIR]` | Saves every `.xlsx` of the corpus through LibreOffice as "MS Excel 97" (`.xls`) and as `.xlsx` (`lo_batch.py`), then checks each cell twice: xlslegacy's reading of the `.xls` against openpyxl's reading of the original (values, formula texts, sheet names, states, merged ranges), and against xlsxread's reading of LibreOffice's `.xlsx` (kind, value, shown text, formula). Each difference is classified; one that no known kind explains fails the run. `--record` copies the `.xls` files and writes `expected.tsv`, the subset the quick gate replays (`crates/xlslegacy/tests/data/oracle/`). |
| `lo_batch.py OUT EXT:FILTER[:PASSWORD] ... -- FILE...` | One LibreOffice process (own profile in `/tmp`) that recalculates every formula and saves each file in each format, optionally with a password (how the RC4 fixture was made). |
| `gen_bank.py OUT.xlsx [SEED] [--short]` | The P19 gate workbook: a bank statement of 2,600 transactions in Korean with merged title and total rows, amounts in `#,##0` and `#,##0"원"`, date-times, account numbers with leading zeros, booleans, blanks, long memos that make `CONTINUE` cut shared strings, a hidden sheet and a summary sheet of dates and percentages. `--short` gives shorter memos for the copy kept in the repository. |
| `gen_formulas.py OUT COUNT [SEED]` | Workbooks full of formulas: fixed and variable argument functions, relative and absolute references, areas, whole rows and columns, other-sheet references with and without quotes, a defined name, text with quotes, unary minus, percent, comparisons, nested parentheses, constant arrays, and runs that LibreOffice saves as shared formulas. |
| `handmade.py OUT [--check BIN]` | Writes the hand-made fixtures record by record from MS-XLS and MS-CFB (BIFF8 strings cut by `CONTINUE` in every way, BIFF5 in CP949, a bare BIFF stream, wrong sheet offsets, XOR obfuscation, euc-kr and UTF-16 HTML, Excel's HTML, Excel 2003 XML) and `expect.json`, the cells each must read back, written by hand. `--check` runs `BIN --json` on each and compares. |
| `gen_cp949.py OUT` | Writes the engine's CP949 tables (`src/tables/`) from Python's `cp949` codec; the crate's tests compare them with the workspace's `hanenc` on every byte pair. |

The random workbooks come from xlsxread's own generator (`research/xlsxread/gen.py`), so
both readers are checked on the same shapes.

The known kinds of difference, with the side xlslegacy follows, are listed in
`crates/xlslegacy/README.md`.
