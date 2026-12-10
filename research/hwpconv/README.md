# hwpconv research

- `gate.py`: the brief's gate (R7-05). hwp5read's gate documents (`research/hwp5read/corpus.tsv`,
  24 정책브리핑 press releases published as `.hwp` and `.pdf`, SHA-256 pinned and downloaded by
  `research/hwp5read/fetch_corpus.py`, never committed; pyhwp's `sample-5017.hwp` by
  `fetch_sample.sh`) go through the page's engine (`wasm_convert.mjs`: the WASM and glue inside
  `apps/hwpconv/dist/hwpconv.html`, run in Node). The `.docx` files are read by LibreOffice
  (one `soffice --convert-to txt` run with its own profile) and python-docx, the `.hwpx` files by
  doctext; ratios as in `research/hwp5read/compare_pdf.py`. Run by `make verify-full.hwpconv`.
- `wasm_convert.mjs`: the page's outputs for many files, written to a folder.

Last run (2026-12-09): DOCX and HWPX both 1.0000 of the original text on 23 documents and the
sample, 0.9923 of the PDFs (weighted), 257 tables equal in rows and columns, the distribution
document refused as locked, WASM = CLI for 115 files and 5 zips.
