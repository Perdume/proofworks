# pdftext

Text out of PDF pages: every glyph with its Unicode, position, size and
direction, the ruling lines, lines and words, and tables rebuilt as cells,
with merged cells as spans. It reads content streams; it never draws. Zero
dependencies, `no_std` + `alloc`, `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`. It is the PDF engine behind the Anollim PDF table →
Excel page, the personal-data file finder, copycheck and doccompare, and,
with its paint log, maskcheck's redaction check.

It is the Rust form of the P26 (text) and P27 (tables) probes in
`research/nondev/probes9/`, with their traps made into gates:

| | P26 / P27 (CPython) | pdftext |
|---|---|---|
| truth sentences and cells, P26 set | 1,441 / 1,441 | 1,441 / 1,441 (1,691 / 1,691 with this crate's own fixtures) |
| table cells (bordered, plain, bank statement, CID, TTF) | 100 % | 1,686 / 1,686, merged headers as spans |
| public Hancom PDFs (3 files, 234 pages): characters in common with pdftotext | | 100.00 / 99.99 / 100.00 % |
| same, words in common | | 99.64 / 97.72 / 99.39 % |
| speed | about 30 k glyphs/s | 5.5 M glyphs/s native, 5.2 M glyphs/s wasm32 in Node |

```rust
use pdftext::{page, plain, FontInput, FontKind, Encoding, Options, PageInput, Resources};
let mut res = Resources::default();
res.fonts.push((b"F1".to_vec(), FontInput {
    subtype: FontKind::Type1, base_font: b"Helvetica".to_vec(),
    encoding: Encoding::Named(b"WinAnsiEncoding".to_vec()), ..FontInput::default() }));
let p = PageInput { media_box: [0.0, 0.0, 595.0, 842.0], rotate: 0,
    content: b"BT /F1 12 Tf 72 700 Td (Hello) Tj ET".to_vec(), resources: res };
let t = page(&p, &Options::default());
assert_eq!(plain(&[t]), "Hello\n\x0c");
```

## Input: a page as plain data

PDF object plumbing (cross-reference tables, object streams, filters,
encryption) is not here. Engines in this workspace do not depend on each
other, so a bundle reads the file with `pdfpages` and hands each page over as
a `PageInput`:

```text
PageInput { media_box: [f64; 4], rotate: i32,
            content: Vec<u8>,                    // decoded, several streams joined
            resources: Resources }               // inherited value filled in
Resources { fonts:   Vec<(name, FontInput)>,
            forms:   Vec<(name, FormInput { matrix, bbox, content, resources: Option<Resources> })>,
            images:  Vec<(name, ImageInput { width, height })>,
            gstates: Vec<(name, GState { ca, blend, smask })> }
FontInput { subtype, base_font,
            encoding: None | Named(..) | Differences { base, diffs: Vec<(code, glyph name)> }
                      | CMapName(..) | EmbeddedCMap(bytes),
            to_unicode: Option<bytes>, first_char, widths, missing_width,
            cid_widths: Vec<WItem> /* /W as it is */, dw, font_matrix /* Type3 */,
            cid_system_info: Option<(registry, ordering, supplement)>, symbolic }
```

A form whose `resources` is `None` uses those of whoever draws it (PDF 1.1
style). Images only need their size; ExtGStates only matter for the paint log.
Compared with the brief's sketch, fonts and forms sit in `Resources` next to
images and ExtGStates, and a font carries `/MissingWidth` and the symbolic flag.

### Dump format

For the CLI, the tests and debugging, `dump::read` and `dump::write` keep
pages in a text file in PDF object syntax:

```text
%pdftext-dump 1
<< /MediaBox [0 0 595 842] /Rotate 0 /Contents (BT /F1 12 Tf 72 700 Td \(Hello\) Tj ET)
   /Resources << /Font << /F1 << /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >>
                 /XObject << /X1 << /Subtype /Form /Matrix [1 0 0 1 0 0] /BBox [0 0 100 100]
                                    /Contents (...) /Resources << ... >> >>
                             /Im1 << /Subtype /Image /Width 856 /Height 540 >> >>
                 /ExtGState << /G1 << /ca 0.6 /BM /Multiply /SMask true >> >> >> >>
```

One dictionary per page, after the header line. A font is flattened (a Type0
font's descendant entries sit in it): `/Subtype /BaseFont /Encoding` (a name,
a `<< /BaseEncoding /Differences >>` dictionary, or a string holding an
embedded CMap), `/ToUnicode` (a string), `/FirstChar /Widths /MissingWidth
/Symbolic /FontMatrix` (simple fonts), `/W /DW /CIDSystemInfo << /Registry ()
/Ordering () /Supplement n >>` (Type0). Streams are literal strings: only `\`,
`(`, `)` and CR are escaped. A form without `/Resources` inherits. Forms nest
at most 16 deep in a dump.

`research/pdftext/dump.py` writes dumps from real PDFs with pypdf doing the
object plumbing only (`dump.py in.pdf out.dump`, or `--dir` for a folder,
which also records what `pdftotext` reads).

## What it reads

- **Lexer**: literal strings (octal and line-continuation escapes, CR/CRLF →
  LF), hex strings, names with `#xx`, numbers as readers take them (`--5` is
  −5, `1.2.3` is 1.2), arrays, dictionaries (BDC operands), comments, inline
  images skipped (by computed length when unfiltered, else up to `EI`).
- **State**: `q Q cm`, `BT ET`, `Tf Tc Tw Tz TL Ts Tr`, `Td TD Tm T*`, `Tj TJ
  ' "`, form XObjects (`Do`: matrix, `/BBox` clip, own or inherited
  resources, at most 8 deep, a form that draws itself stops there), paths
  `m l c v y re h` and every painting operator (`n` drops the path).
- **Fonts**: ToUnicode CMaps (code lengths from `codespacerange`, `bfchar`,
  `bfrange` incrementing and with arrays, UTF-16 surrogates, ligatures),
  Identity-H/V, predefined CMaps (UniKS/UniJIS/UniGB/UniCNS UCS2, UTF16,
  UTF8, UTF32; KSCms-UHC-H and KSC-EUC-H as CP949 with the UHC extension;
  Shift-JIS, EUC, GBK and Big5 by code length, their text through ToUnicode), embedded CMaps with `usecmap`, simple fonts with
  Standard, WinAnsi, MacRoman, MacExpert, PDFDoc, Symbol and ZapfDingbats
  encodings and `/Differences` (glyph names through `uniXXXX`, `uXXXX[XX]`,
  the common Adobe Glyph List names, `.suffix` and `_` ligatures), the
  standard 14 fonts' AFM widths, `/Widths`, `/W`, `/DW`, Type3 `/FontMatrix`,
  vertical writing (`-V` CMaps).
- **Trap 1 (P27), widths under a Uni\* CMap**: the code is Unicode, not a
  CID, so looking `/W` up by code gives wrong widths and glues table cells
  together. pdftext reads ASCII 0x20–0x7E as CIDs 1–95 (the proportional
  Latin of Adobe-Korea1, Japan1, GB1 and CNS1, which `/W` does cover), and
  takes 500 below U+2E80 and 1000 from there on. No code → CID table is
  shipped; the only big table is CP949's (1,400 B hangul bitset + 12.6 kB for
  symbols and hanja).
- **Trap 2 (P26), overprinting**: Hancom prints the same glyph several times
  for bold and shadow. A glyph equal to one of the last 24 on its row within
  0.1 × size across and 0.2 × size up or down is dropped and counted
  (`removed_duplicates`). 0.3 × would delete table-of-contents dot leaders
  (11.5 pt glyphs 2.88 pt apart); the gate keeps all 333 of them.
- **Unmapped**: a code with no Unicode (Identity-H without ToUnicode) is never
  made up: it is left out and counted in `unmapped`. A page with images and
  no glyphs is `scanned`. A scan that also carries a stamped line (a scanner
  app's mark, a fax header, a typed name) is not: `image_cover`, the share of
  the page its images cover, lets a caller tell it (a cover near 1 and few
  glyphs).

Lines: glyphs grouped by direction (0, 90, 180, 270°; others snap to the
nearest) and baseline (within 0.4 × size), a space where the gap is over
0.2 × size, read in the order the page is shown (`/Rotate` applied). They run
across the whole page.

## Columns

`columns` puts the lines of a page set in columns in the order they are read:
what is above, each column to its end, what is below. It takes the lines
(all, or those left when running headers are out) and the ruled tables, and
gives parts; a page without columns is one part with the lines unchanged.

A table without rulings looks like columns and has to stay in rows. The order
the page was painted in tells them apart: word processors, TeX and browsers
paint a column to its end before the next one, a table row by row. A gutter is
a strip at least 0.8 × size wide that rows keep free of ink. The rows between
two that run across it (a title, a caption) are cut wherever everything above
was painted before everything below, which takes a table to single rows. What
stays together is set in columns when it has four lines of text over both
sides, those of a side beginning at one edge (list numbers and the labels of a
drawing do not), and one side was painted before the other; in longer columns a
line in eight may be out of order. Each side is looked through again, so three
columns, a heading over two of them and a cell of several lines come out right.

## API

```text
page(&PageInput, &Options) -> PageText {
    glyphs: Vec<Glyph { ch, x, y, size, dir, adv }>,   // paint order, duplicates removed
    segments: Vec<Seg { x0, y0, x1, y1, stroke }>,      // ruling candidates
    removed_duplicates, unmapped, scanned, images, image_cover,
    paint: Vec<PaintOp>,                                // empty unless Options::paint_log
    rotate, media_box, truncated }
lines(&PageText) -> Vec<Line { text, dir, bbox, size, chars }>
columns(&PageText, Vec<Line>, &[Table]) -> Vec<Part { lines, column: bool }>
plain(&[PageText]) -> String          // lines, '\n' each, '\x0c' after each page (as pdftotext)
tables(&PageText, Mode::Auto | Lattice | Stream) -> Vec<Table { rows: Vec<Vec<Cell { text, row_span, col_span }>>, bbox, mode }>
```

`Options` also holds the limits: `max_ops` (50 M operators per page),
`max_depth` (8 form levels), `max_glyphs` (4 M), `max_segments` (1 M); a page
that hits one is cut there and says `truncated`. `dedupe: false` keeps
overprinted copies.

Segments are the straight pieces of stroked paths, and of filled subpaths
at most 2 pt thick (a cell border drawn as a thin rectangle). Wider fills are
not rulings: Hancom draws gradients and bands as stacks of rectangles, which
otherwise make 110 × 84 grids.

## Tables

`Mode::Lattice` (P27): horizontal and vertical segments longer than 3 pt,
those within 1.5 pt merged into one line, split into groups of connected lines
(one table per group, so two tables on a page stay two). The grid comes from
all lines of a group; a boundary between two grid cells counts only where a
line really runs through it, so merged cells come out as `row_span` /
`col_span` (covered positions have spans 0). A glyph goes to the cell holding
its centre. `Mode::Stream`, for tables without lines: in rows with at least
two chunks (gap over 0.8 × size), word edges (gap 0.25 × size) that line up
within 1.5 pt in at least a quarter of the rows (and two) are anchors; anchors
one word lines up with are one column; a word with no anchor joins the word
before it, or the column holding its middle when it is further than one size
away. `Mode::Auto` gives the lattice tables when there are any, else the
stream table.

## Paint log

For redaction checks (maskcheck, P33): with `Options { paint_log: true, .. }`
the same pass also records, in paint order, what was painted. Off, every
other output and the speed are unchanged (the gate compares them on all
fixtures and on the 234 public pages).

| op | what |
|---|---|
| `Glyph { bbox, glyph_index, mode }` | a glyph with ink (white space left out): advance × the font's −0.2..0.8 em; `mode` `Invisible` for `Tr 3`; `Tr 7` (clip only) left out; `Tr 4–6` visible; from `ET` on, the boxes of `Tr 4–7` glyphs are a glyph clip until the `Q` that restores. `glyph_index` is the glyph's number in `glyphs` (a removed overprint points at the copy kept); `None` for a glyph with no Unicode, which is not in `glyphs` |
| `Fill { bbox, alpha, normal_blend, neutral, rect }` | one per subpath of `f F f* B B* b b*`, cut to the clip box: `alpha` is `/ca` (at most 0.5 under a soft mask), `normal_blend` for `/BM` Normal or Compatible, `neutral` when the fill colour (`g rg k sc scn` as RGB) has channels within 0.08, `rect` when every edge is horizontal or vertical and the shoelace area is at least 98 % of the box (LibreOffice's six-point rectangles). Subpaths that hold another subpath of the same path (frames), those under 2 pt either way and anything painted under a glyph clip (Hancom's gradient text) are left out |
| `Image { bbox, w, h, name, form_path }` | an image XObject (`name`, drawn from the forms in `form_path`) or an inline image (empty name): its unit square through the CTM, and its size in pixels |

Clipping is approximated by boxes: `W`/`W*` intersect the clip with the path's
box at the path's end, `q`/`Q` save and restore it. `pdftext paint` writes the
log in maskcheck's paint-log JSON (images numbered in the file in order, for
the caller's pixel tiles), so `pdftext paint f.dump > f.json && maskcheck
pdflog f.json` works as is.

## Command line

```
pdftext text <dump>...                  plain text, pages end with a form feed
pdftext lines [--json] <dump>           lines with page, direction, size and box
pdftext tables [--json] [--mode=auto|lattice|stream] <dump>
pdftext glyphs <dump>                   every glyph as JSON Lines
pdftext segments <dump>                 ruling segments as JSON Lines
pdftext paint <dump>                    the paint log (maskcheck's paint-log JSON)
pdftext info [--json] <dump>...         per page: glyphs, duplicates, unmapped, scanned
```

`-` reads standard input; `--keep-duplicates` keeps overprinted copies. Exit
0 when read, 1 when a file is not a dump, 2 on usage or I/O errors. `--json`
follows [CLI.md](../../CLI.md) with findings `pdftext/unmapped` and
`pdftext/scanned` (low).

```
$ pdftext tables lo_merged.dump | head -3
# page 1 lattice table, 8 rows
구분 [2x1]	2026년 상반기 [1x3]	<	<	비고 [2x1]
<	1분기	2분기	합계	<
```

(`[r x c]` is a merged cell's span; `<` marks a position it covers.)

## Gate

`make verify` (about 30 s cold, 10 s warm on 4 vCPU): no_std,
`forbid(unsafe_code)`, wasm32 build, and `cargo test --release`:

- truth: every sentence and cell of the P26 set (1,441) and of this crate's
  own fixtures (1,691 in all) is in the text;
- pdftotext: characters in common 100 % on the 15 fixtures pdftotext can read
  (it cannot read non-embedded CJK fonts on predefined CMaps without
  poppler-data: those are checked against the truth only);
- tables: every cell of the bordered, plain, CID, TTF and bank-statement
  tables; a header merged down and across comes out with its spans; two
  bordered tables on one page stay two;
- overprint: 11 copies of a heading → 1; all 333 dot-leader dots kept;
  unmapped codes counted, scans flagged, the share of a page its images cover
  (strips, layers, clips, forms, inline images), a `/Rotate 90` page read as
  shown;
- columns: 144 pages of 2 to 4 columns under a title (gutters from 1 × size,
  lines level or not, one that sticks out, a last column of one line) read a
  column at a time; a heading or a wide line between two sections, `/Rotate 90`,
  a line painted late, a heading beside its text; tables without rulings, tabbed
  lists, list numbers, a fraction, long indices and the labels of a drawing stay
  in rows; ruled tables are never divided; no glyph lost on any fixture;
- speed: `page()` at least 1 M glyphs/s;
- paint: pdftext's log judged with maskcheck's rules gives P33's verdict on all
  15 trap and clean fixtures (black, white and semi-transparent boxes, a
  Square and a Redact annotation, a box over a scan, an OCR layer, LibreOffice's
  shape, text removed, a highlighter, masked pixels with and without a box, a
  shaded table, Hancom gradient text and band); with the log on nothing else
  changes;
- robust: 8,000 mutated content streams and CMaps, 2,000 mutated dumps and
  8,000 token soups, a self-drawing form, 200,000-deep arrays and strings,
  and every limit: no panic;
- cli; plus `compare.py` and `tables_check.py` through the binary, and the
  wasm32 build in Node on every fixture (at least 300 k glyphs/s, the same
  text as the native CLI).

`make verify-full` (about 3 min; network, LibreOffice, reportlab, pypdf,
poppler) adds: `tests/data` rebuilt from the generators byte for byte;
`src/tables.rs` rebuilt from reportlab's AFM data, the Adobe Glyph List
(pinned by SHA-256) and Python's cp949 codec; the 3 public Hancom PDFs
(`research/nondev/probes9/fetch_fx.sh`, not kept in the repository) at ≥ 99.9 %
characters and ≥ 97 % words against pdftotext and the same text with the paint
log on (skipped with a notice when they cannot be downloaded); and 50,000
mutations per robustness target.

Fixtures and generators: `research/pdftext/` (`mk_fixtures.py`, `dump.py`,
`gen_tables.py`, `compare.py`, `tables_check.py`, `wasmbench/`). Nothing in
`tests/data` is a real document.

## Limits

- No glyph outlines: a font's embedded program is not read, so a simple
  TrueType font without ToUnicode and with symbol-only codes, or a Type3 font
  whose names say nothing, gives the encoding's guess or counts as unmapped.
- Clipping is boxes, not shapes; shadings, patterns and soft-mask contents are
  not looked at.
- Text at angles other than 0/90/180/270° is grouped by its nearest direction;
  no right-to-left reordering.
- Columns are told by the order of painting: a page whose columns were painted
  across, row by row, stays in rows, and only level text is looked at.
- Stream tables need at least two rows that line up; a single-column list is
  not a table. Lattice tables need lines in the content stream (not in an
  image).
- Widths under Uni\* CMaps outside ASCII are approximate (500 / 1000), as P27
  chose; glyph boxes in the paint log follow them.

License: MIT OR Apache-2.0.
