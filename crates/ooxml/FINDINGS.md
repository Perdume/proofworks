# Findings

What re-reading ooxml's output with real readers turned up (`make verify-full`, 10,000
adversarial tables, 230,899 cells). Machine: Python 3.13, openpyxl 3.1.5, LibreOffice
24.2.7.2. Neither is a bug in the files: Excel reads both kinds of cell as written.

| # | Finding | Where | Kind | Cells affected |
|---|---|---|---|---|
| 1 | openpyxl does not decode `ST_Xstring` escapes | openpyxl 3.1.5 | spec gap | 47,006 of 230,899 (every cell with a control character or a literal `_xHHHH_`) |
| 2 | LibreOffice folds a CR next to an LF inside a cell into the LF | LibreOffice 24.2 | data model | 6,155 of 230,899 (cells with CR and LF) |

## 1. openpyxl does not decode `_xHHHH_`

ECMA-376 Part 1, 22.9.2.19 (`ST_Xstring`): a character XML cannot hold is written `_xHHHH_`,
and an underscore that starts such a pattern is written `_x005F_`. Excel writes and reads
this; LibreOffice reads it. openpyxl 3.1.5 reads inline strings without decoding anything,
and shared strings with only `text.replace('x005F_', '')`:

| Written (shared string) | Excel, LibreOffice | openpyxl 3.1.5 |
|---|---|---|
| `a_x0001_b` | `a` U+0001 `b` | `a_x0001_b` |
| `_x005F_x000D_` (the text `_x000D_`) | `_x000D_` | `_x000D_` (right, by the replace) |
| `x005F_abc` (no escape at all) | `x005F_abc` | `abc` (wrong: the replace hits plain text) |
| `_x00E9_` | `é` | `_x00E9_` |

pandas reads `.xlsx` through openpyxl, so the same applies to `pandas.read_excel`. The gate
checks that openpyxl's reading of every affected cell equals its own rule applied to the
escaped text, so any other difference would still fail.

## 2. LibreOffice and CR inside a cell

LibreOffice keeps multi-line cell text as paragraphs. In a cell that contains an LF, a CR
next to an LF is folded into it and any other CR becomes a line break; a cell without an LF
keeps its CR. This happens however the CR is written (`&#13;` or `_x000D_`) and shows in the
CSV export and in LibreOffice's own re-saved `.xlsx`. Excel keeps `\r\n` inside a cell. A CSV
with Windows line breaks inside quoted fields therefore loses its CRs after a LibreOffice
round trip, which matters only if the CR itself is data.
