# research/pdfmerge

Oracles for [`crates/pdfmerge`](../../crates/pdfmerge).

- `make_fixtures.py <dir>` writes the nine fixtures in `crates/pdfmerge/tests/data` (LibreOffice
  headless, pypdf 6.17, and hand-made files: cross-reference stream with object streams and a
  two-level page tree, an incremental update, wrong xref offsets) and records in `expect.tsv`
  what pypdf and poppler read in each: page count, `/Rotate`, media box, crop box, `pdftotext`
  per page, or why they refuse the file. `--check` rebuilds them in a temporary folder and
  checks the readings still match (part of `make verify-full.pdfmerge`; LibreOffice stamps a
  time, so bytes are not compared).
- `check_readers.py <dump> <fixtures>` opens every PDF the tests wrote (`PDFMERGE_DUMP`) with
  pypdf (strict) and poppler and compares each page with the source page it came from, then
  compares the whole-file merge with `pdfunite` and the single-page splits with `pdfseparate`
  (part of `make verify.pdfmerge`).
