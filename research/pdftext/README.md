# pdftext research scripts

Oracle side of `crates/pdftext`: they use only what this environment already
has (Python 3.13 + pypdf, reportlab, openpyxl; LibreOffice; poppler's
`pdftotext`; Node 22). Run them with `python3 -I`, scripts and output in
separate folders.

| script | what |
|---|---|
| `dump.py` | PDF → page dump (`%pdftext-dump 1`, crates/pdftext/README.md). pypdf does the object plumbing only: cross-references, filters, inherited resources; fonts are flattened, forms nested at most 8 deep. `--dir src dst` dumps every PDF of a folder and records what `pdftotext -q` reads next to it (`<name>.pt.txt`). |
| `mk_fixtures.py` | builds `crates/pdftext/tests/data`: the P26 set (`research/nondev/probes9/mk9.py`), this crate's own PDFs (overprint and dot leaders, merged headers and two tables from Calc, a bank statement, CMaps and fonts, a rotated page, scans) and the P33 paint fixtures (`research/maskcheck/mk_paintlogs.py`), then dumps them, writes `truth.tsv` and the reference paint logs. `--check` rebuilds in a temporary folder and compares byte for byte. |
| `gen_tables.py` | writes `src/tables.rs`: built-in encodings and standard 14 widths (reportlab's AFM data), glyph names (Adobe Glyph List, fetched and pinned by SHA-256), the CP949 table (checked exhaustively against Python's codec). `--check` compares. |
| `compare.py` | pdftext against pdftotext (characters and words in common, P26's measures) and the truth sentences, through the CLI; `--min-chars`, `--min-words` set limits. |
| `tables_check.py` | table cells against the tables the fixtures were made from, merged cells with their spans. |
| `wasmbench/` | pdftext built for wasm32 behind four exports; `bench.mjs` times it in Node and checks its text against the native CLI. Not a workspace member. |

```sh
python3 -I research/pdftext/mk_fixtures.py crates/pdftext/tests/data --check
sh research/nondev/probes9/fetch_fx.sh /tmp/pub/dl            # public Hancom PDFs, not kept
python3 -I research/pdftext/dump.py --dir /tmp/pub/dl /tmp/pub/dumps
cargo build --release -p pdftext
python3 -I research/pdftext/compare.py target/release/pdftext /tmp/pub/dumps --min-chars 99.9 --min-words 97
```

On the three public Hancom PDFs (234 pages): characters in common with
pdftotext 100.00 / 99.99 / 100.00 %, words 99.64 / 97.72 / 99.39 %; 1,320
overprinted copies removed in `infoprotect_2_01` (as P26); 151,152 paint ops,
and the same text with the paint log on. Most of the word gap in
`infoprotect_3_01` is table-of-contents dot leaders: pdftotext writes each of
569 dots as a word of its own, pdftext keeps a leader as one run (its dots are
closer than 0.2 × size).
