# research/tplfill

Scripts behind the `tplfill` gates (`crates/tplfill/Makefile`).

- `mkcorpus.py OUTDIR HWPX_BASE [--lo]`: writes the split-placeholder corpus of
  `crates/tplfill/tests/data`: 7 Word templates that store placeholders the way Word really
  does (cut by spell-check marks, bookmarks, formatting changes and tracked changes, inside
  hyperlinks, text boxes, headers, footers, footnotes and nested tables; MERGEFIELD in both
  forms, content controls, pictures, two sections) and 5 Hangul templates built on
  `crates/hwpxwrite/tests/data/demo-basic.hwpx` (runs cut by character shape, click-here and
  mail-merge fields, table cell, text box, header, picture, two sections, preview text and
  picture). Members carry a fixed date, so the output is the same byte for byte on every
  run (`make verify` checks it). `--lo` also saves each Word template again through
  LibreOffice (`lo-*.docx`; those differ from run to run and are not rebuilt by the gate).

  ```
  python3 -I research/tplfill/mkcorpus.py crates/tplfill/tests/data crates/hwpxwrite/tests/data/demo-basic.hwpx --lo
  ```

- `oracle.py TPLFILL_BIN DATA_DIR OUTDIR [PEOPLE]`: the LibreOffice oracle of
  `make verify-full`. It writes a 300-person roster (XML specials, quotes, two-line values,
  tabs, emoji) and a picture per person, combines every Word template with the command line
  tool, prints the result to PDF with `soffice`, and checks the page count (people ×
  template pages) and that every paragraph `tplfill preview` promises for a person is on
  that person's pages (`pdftotext`, spaces ignored; text of tracked deletions, which
  LibreOffice prints struck through, taken out first). Picture templates must give one
  picture per person and key (`pdfimages -list`). Five single files per template are read
  back as text; every XML part of the Hangul files is parsed with expat.

- `wasmbench/`: tplfill and zipkit built for `wasm32-unknown-unknown` (a separate cargo
  workspace, not shipped) with `bench.mjs` to time, in node, what the page does: unzip the
  template, fill 300 people and zip each file (deflate), and build and zip the combined
  file. It fails when 300 .docx files take 1 s or more.

  ```
  cd research/tplfill/wasmbench && CARGO_TARGET_DIR=../../../target/wasmbench cargo build --release --target wasm32-unknown-unknown
  node bench.mjs ../../../target/wasmbench/wasm32-unknown-unknown/release/tplfill_wasmbench.wasm 300 ../../../crates/tplfill/tests/data/*.docx
  ```
