# copycheck research

- `make_fixtures.py`: writes the test class (`crates/copycheck/tests/data/class/`) in every
  format from its UTF-8 texts: CP949 text, LibreOffice's .docx, .odt, PDF and .html, python-hwpx's
  .hwpx, and a scanned PDF with no text; and one essay as a PDF in two columns (`columns.pdf`,
  one folder up). The .hwp files come from hwp5read's writer
  (`COPYCHECK_WRITE_HWP=1 cargo test -p copycheck --release --test fixtures`).
- `oracle.py`: the text copycheck reads against LibreOffice, python-hwpx and the source texts;
  random classes made by LibreOffice and python-hwpx give the same pairs in every format
  (`make verify-full.copycheck`).
- `requirements.txt`: python-hwpx, pinned; installed into `target/copycheck-venv` by the
  crate's Makefile.

The class: eight essays on 「기후 위기와 우리의 실천」 that all repeat the prompt of the
assignment sheet (`handout.txt`), with six planted copies (`expected.tsv`): two sentences as
written (s01 → s03), a sentence with its spaces removed and its punctuation changed
(s02 → s05), a paragraph (s04 → s07), and two overlapping pieces of one essay in two others
(s04 → s06, s04 → s08), so s06 and s08 share a passage only through s04. Without the sheet
15 pairs appear; with it, the 6.

The method and its numbers (P25: 40 essays of about 2,200 characters, 23 of 23 planted copies
of 19 characters or more found, 75 ms) are simdoc's: `research/simdoc/`.
