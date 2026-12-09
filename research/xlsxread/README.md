# xlsxread research scripts

The oracle behind `crates/xlsxread` (`make verify-full.xlsxread` runs all of it).

| Script | What it does |
|---|---|
| `gen.py OUT COUNT SEED` | Writes `COUNT` random workbooks with openpyxl 3.1.5: 56 number formats against numbers biased to the hard cases (halves such as 2.675 and 0.125, 10- and 13-digit identifiers, very small and very large magnitudes, date serials from 1900 on), dates, times, durations, text, rich text, `_xHHHH_`, formulas with cached values, merged ranges, hidden and very hidden sheets, the 1904 date system in one workbook out of five. Same `COUNT` and `SEED`, same files. |
| `oracle.py BIN CORPUS WORK [--max-show N] [--record DIR]` | Runs LibreOffice 24.2 headless on the corpus twice (re-save as `.xlsx`; CSV export of every sheet "as shown", filter `44,34,76,1,,0,false,true,true,false,false,-1`), then compares `BIN --json` cell by cell with openpyxl's values, formulas, merged ranges and sheet states, with the CSV text, and with xlsxread's reading of LibreOffice's re-save. Each difference is classified; one that no known kind explains fails the run. `--record` writes the subset the quick gate replays (`tests/data/oracle/`). |
| `handmade.py OUT` | Writes the hand-written fixtures (`tests/data/*.xlsx`) byte for byte: a `x:` prefix on every element, cells and rows without `r`, inline and rich text, phonetic runs, every cell type, shared and array formulas, 1904 dates, Strict OOXML with a UTF-16 part and styles at an unusual path, Korean built-in formats, a package with `%20` and `..` paths, a chart sheet and a missing sheet part. |

LibreOffice runs with its own profile (`-env:UserInstallation=file:///tmp/xlsxread-lo-profile`)
so it never touches or waits on a desktop profile.

The known kinds of difference, with the side xlsxread follows, are listed in
`crates/xlsxread/README.md`.
