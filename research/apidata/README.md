# apidata research

- [`make_fixtures.py`](make_fixtures.py) writes the fixture bundle in
  `crates/apidata/tests/data`: eight scenarios shaped like real public data answers, each with
  its input files (`in/`), the options the page would send (`opts.json`), the expected table
  (`expect.tsv`, cells escaped `\\ \t \r \n`) and the expected counts, column kinds and
  findings (`expect.json`). The generator flattens its own records with its own rules (dotted
  names, arrays joined or by index, decimals made canonical with Python's `Decimal`), so the
  expectations do not come from running apidata. `make -C crates/apidata fixtures` checks that
  it reproduces the bundle byte for byte.

  | scenario | what it holds |
  |---|---|
  | apt-pages | three XML pages of one request (8 records), codes with leading zeros, lot numbers |
  | weather | a JSON forecast that holds 6 of 12 records (`partial-page`) |
  | odcloud | odcloud-style JSON with Korean keys; quotes, commas and line breaks in values |
  | euc-kr | an XML answer in EUC-KR with a CP949-only syllable (`decoded-cp949`) |
  | festivals | nested objects, arrays of strings and of objects, joined with ` \| `; `1500.50`, `1e3` |
  | one-item | one record given as an object instead of a list |
  | page-error | a good page next to a gateway error, code 23 (exit 1, the good page converts) |
  | utf16 | a UTF-16 LE answer with a BOM (Windows Notepad's "Unicode"), written as CSV |

- [`open_outputs.py`](open_outputs.py) is the verify-full oracle: the CLI writes every
  scenario as `.xlsx` and CSV, then openpyxl, LibreOffice (headless, the sheet as shown) and
  Python's `csv` module open them and must show `expect.tsv`, numbers as number cells and codes
  as text cells.
