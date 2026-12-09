# research/pdfpages

Scripts behind the [pdfpages](../../crates/pdfpages) gate.

| file | what |
|---|---|
| `make_fixtures.py` | Builds `crates/pdfpages/tests/data/`: LibreOffice and pypdf/reportlab files, and hand-made ones (cross-reference streams, object streams, a hybrid file, 2- and 3-revision incremental saves with tables and with streams, an Acrobat-style linearized file, every filter, named destinations, wrong offsets, RC4-128, truncated, not a PDF), plus the photos (gray, RGB and Adobe CMYK JPEGs; gray, 16-bit, palette, RGBA, tRNS and a hand-written Adam7 interlaced PNG). Writes `expect.tsv` (what pypdf reads per page) and `revisions.tsv` (what pypdf reads in each `bytes[:end]`). `--check` rebuilds into a temporary folder and only checks that pypdf and poppler still read the new files the way the stored expectations say. |
| `oracle.py` | Runs the `pdfpages` binary and lets pypdf 6.17, Pillow and poppler-utils (pdfinfo, pdftotext, pdfunite, pdfseparate, pdfimages, pdftoppm) judge every result: page info and content streams, font streams, merge = pdfunite, split = pdfseparate, turns, links, photos (JPEG bytes, PNG pixels, CMYK colour), image lists, replaced pictures, revisions. |

Both run from `make verify.pdfpages` (oracle) and `make verify-full.pdfpages`
(fixtures). Notes on choices the fixtures forced:

- **Hybrid file**: poppler lets a free entry in the classic table hide the
  `/XRefStm` entry for the same number, so the hand-made hybrid file leaves
  compressed objects out of the table altogether instead of
  marking them free.
- **Linearized file**: pdfunite reads `/T` (the offset of the main table's
  first entry) and expects one main subsection, so the fixture is laid out
  as Acrobat does: first-page objects first, main table `0 4`, `/T` at the
  newline before its first entry.
- **Interlaced PNG**: Pillow does not write Adam7, so `make_fixtures.py` has
  its own writer.
- **Palette pixels**: pypdf decodes 4-bit indexed images wrongly, so the
  oracle compares PNG pixels through `pdfimages -png` instead.
- **LZW EarlyChange 0**: pypdf ignores it, so that page is checked against
  known bytes rather than against pypdf.
