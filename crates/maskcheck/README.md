# maskcheck

"I covered it before sending it. Is it really covered?" A checker for masked
photos and PDFs: an ID card with the back half of the resident number painted
over, a bank statement with the account blacked out, a screenshot with a name
hidden. Zero dependencies, `no_std` + `alloc`, `#![forbid(unsafe_code)]`,
builds for `wasm32-unknown-unknown`. It is the engine of the Anollim
safecopy page.

**What is safe, in one line: an opaque fill, then a fresh save without the
old metadata.** Nothing else is.

- **Mosaic, blur and semi-transparent pens can be undone.** The P32 probe
  masked the 7-digit back half of a resident number on 100 synthetic ID cards
  (856×540, JPEG quality 85) and matched candidate digits back, knowing the
  font and the place (which a fixed ID card layout gives away):

  | masked with | digits recovered |
  |---|---|
  | semi-transparent black 80 / 90 / 95 / 98 % | 100 % |
  | mosaic 8 px, 12 px | 100 % |
  | mosaic 16 px | 95.6 % (all seven right on 85 of 100 cards) |
  | blur 3 px | 100 % |
  | blur 6 px | 97.7 % |
  | opaque black | 9.6 % (guessing) |
  | opaque black, but the EXIF thumbnail (320 px) made before | 100 % |

- **A PDF box over text hides nothing.** The text is still in the file: copy,
  search and every text extractor get it (P33, checked with pypdf on all nine
  traps below).
- **Left over even when done right:** the positions and widths of the glyphs
  around a removed word say how wide it was, and that narrows what it could
  have been ([arXiv 2206.02285](https://arxiv.org/abs/2206.02285)). maskcheck
  does not measure this. A page turned into a picture (what safecopy makes)
  has no glyph positions.

**maskcheck is not a recovery tool.** For a photo it says how a box was
covered, never what was under it. For a PDF it says where text or pixels were
left behind and how many glyphs, never what they say: no function returns
hidden text, and the CLI prints places and counts only. (The bundle can name
the *kind*, such as "resident-number shaped", by running kpii on the range
itself; it does not show the text either.) The recovery experiments live in
`research/nondev/probes10/` and nowhere else.

```rust
use maskcheck::{box_verdict, BoxKind, Gray, NoiseFloor, Rect};
let (w, h) = (60, 40);
let mut px = vec![230u8; w * h];
for y in 10..30 { for x in 10..50 { px[y * w + x] = 0; } }
let img = Gray::new(w, h, &px).unwrap();
assert_eq!(box_verdict(&img, Rect::new(10, 10, 40, 20), NoiseFloor::JPEG), BoxKind::Opaque { luma: 0 });
```

## Photos

`box_verdict(img, rect, floor)` judges one box of grey pixels (the caller
decodes: a browser canvas, or `convert photo.jpg photo.pgm` for the CLI).

| verdict | rule (P32's measurements, fixed by the gate) |
|---|---|
| `Opaque { luma }` | standard deviation of the inside, 2 px border left out, at most 1.3 (`NoiseFloor::JPEG`: opaque black measured 0.23-0.95 from JPEG quality 95 to 50, a 98 % semi-transparent cover 1.76-1.86); `NoiseFloor::LOSSLESS` (PNG, screenshots) wants one single grey value |
| `Mosaic { block }` | step energy on a grid: on both axes a period whose lines nearly all carry a step (80 % reach a quarter of their mean, which is at least 6 levels and 4 × the mean between lines) and at most 1 in 12 boundaries between them do; fewest strong boundaries off the grid picks the block size |
| `Blurred` | detail but no sharp detail: mean \|Laplacian\| / standard deviation below 0.25 (blur 0.08-0.10, sharp text or a tint 0.6-0.7) |
| `SemiTransparent` | the whole inside darker (or lighter) than the band 3-5 px around the box by 12 levels or more: its 95th percentile below the surroundings' median (5th above) |
| `NotMasked` | none of these |

Only `Opaque` is safe, and the gate holds that rule exactly: on the 15
fixtures and in the 1,100-box sweep below, nothing that was not an opaque
fill was ever called opaque, and every opaque fill was. When the kind is
uncertain (a mosaic over mostly empty paper may look like a tint) the answer
is still "not opaque".

`find_boxes(img)` looks for covers nobody marked: rectangles whose four sides
are straight steps (opaque fills; tints that darken or lighten by half or
more) and areas with a mosaic grid. Flat rectangles that were never covers (a
printed photo field, a plain button) come back as `Opaque`, which is harmless.
Blurred boxes have no sharp sides and are mostly not found: have the user
mark them and call `box_verdict`.

`thumb_leak(main, thumb, boxes)` compares an EXIF thumbnail with the photo
shrunk to its size (area averaging; a thumbnail with other proportions is
taken as letter- or pillar-boxed). A box whose mean difference is more than
4 × the mean difference elsewhere + 5 is still visible in the thumbnail
(P32: 150.2 against 1.1; a thumbnail made after masking 0.0 against 0.0).
ImageMagick `-draw` and Pillow's common `save(exif=im.info['exif'])` keep the
old thumbnail byte for byte. Reading the thumbnail out of the JPEG is
jpegmeta's job.

Sweep (`make verify-full`, 100 P32 cards × 11 ways, JPEG quality 50-95 at
random, judged through the CLI):

| | result |
|---|---|
| box given: opaque / not opaque right | 1,100 / 1,100 |
| box given: kind right | 1,094 / 1,100 (6 mosaic-16 boxes called semi-transparent) |
| found with no box: opaque, semi 80-98 % | 500 / 500 |
| found with no box: mosaic 8 / 12 / 16 | 99 / 96 / 92 of 100 (misses at quality 50-75) |
| found with no box: blur 3 / 6 | 34 / 0 of 100 |
| reported where nothing was covered | 0 not opaque; 1,101 opaque (the card's flat photo field, once per card, and a few more) |
| thumbnail made before masking / after | 100 alarms / 100 quiet |

## PDF

The engine does not read PDF files. The bundle gives each page's **paint
log**: glyph boxes (and whether each is drawn: text render mode 3 is
invisible), filled areas and images, in the order the page paints them, form
XObjects flattened in place; the page's annotations; and a callback that
returns the grey pixels of an image region when asked. pdftext's paint-log
output and pdfpages' object API give all of it. Text never enters: a glyph is
a box.

`pdf_page(log, annots, pixels, page_area)` returns findings:

| finding | rule (P33) |
|---|---|
| `CoveredText` | more than 60 % of a visible glyph's box under the union of opaque fills (alpha ≥ 0.99, blend Normal; filled Square and Polygon annotations count, painted after everything) painted **after** the glyph. Sure when the cover is black, white or grey, check when coloured |
| `SemiCover` | the same under semi-transparent fills (0.05 ≤ alpha < 0.99, or a grey fill with another blend mode) |
| `UnappliedRedact` | a Redact annotation (always reported, with the glyphs under it) |
| `ImageUnderCover` | an opaque rectangle 90 % on an image (and smaller than 90 % of it) over pixels that are not one colour (standard deviation ≥ 2). Sure when the cover is neutral, no glyph is drawn on it later (a label, a speech bubble) and the image is less than 80 % of the page (not a background); otherwise, or when the pixels are not available, check |
| `InvisibleText` | an invisible glyph whose middle half lies on image pixels of one colour: the scan was masked, its OCR text layer was not. An invisible glyph under an opaque cover is `CoveredText` |

What counts as a cover is decided per subpath by `fills_from_path`: every edge
horizontal or vertical (closing edge included), shoelace area at least 98 % of
its box (LibreOffice draws a rectangle as six points starting mid-bottom), no
curve, not holding another subpath of the same path (a frame), at least 2 pt
each way after the clip. Fills are cut to the `W`/`W*` clip in force, and
nothing filled inside a glyph clip (text render modes 4-7) is a cover: Hancom
paints gradient text and bands as hundreds of thin strips inside such clips,
and before P33 followed the clips they gave 20 false alarms on 248 real pages
(3 after). Highlight annotations are never covers.

`revision_diff(old, new)` gives the byte ranges of an earlier revision's text
that the last revision lacks: the `delete` and `replace` steps of
`difflib.SequenceMatcher(None, old, new, autojunk=False)`, reproduced step for
step (`char_opcodes`; the gate compares 500 recorded and 300 live random pairs
with CPython), keeping ranges with more than white space.
`old_revision_finding` turns that into a count. Splitting the file into
revisions is pdfpages' (`revisions`): the first part of a linearized file ends
in `%%EOF` too but is not a revision, and a signed or form-filled file has
several revisions that are not a mistake.

Fixtures (`make verify`), each judged as P33's `check()` judged it:

| trap (found) | quiet (no finding) |
|---|---|
| black box over text, white box, 60 % black | text removed, then a black box |
| filled Square annotation | highlighter annotation |
| Redact annotation never applied | image pixels masked |
| black box over a scan (pixels intact) | image pixels masked, box on top |
| masked scan, OCR text layer left | table with shaded header cells |
| LibreOffice shape over text, exported | Hancom-shaped gradient text (glyph clip) |
| incremental save over the full number | Hancom-shaped gradient band (`re W n` clip) |
| | linearized file (two `%%EOF`, one revision) |

The gate also removes each clip from the Hancom-shaped pages and checks that
they then alarm (14 and 37 findings), so both rules are load-bearing.

On P33's ten real files (three public Hancom PDFs and seven office files,
248 pages, kept out of the repository) the engine gives what P33 gave: no
text findings, `ImageUnderCover` once sure (a grey box over a screenshot whose
pixels are still there) and twice check (a shape on a background picture, a
box with a label on it). The engine judged the 248 paint logs in 0.6 s.

## Command line

```
maskcheck image [--json] [--lossless] [--box x,y,w,h]... <file.pgm>
maskcheck thumb [--json] <photo.pgm> <thumbnail.pgm> --box x,y,w,h...
maskcheck pdflog [--json] <paintlog.json>
maskcheck revdiff [--json] <old.txt> <new.txt>
```

Exit 0 when nothing is left behind, 1 when something can be recovered (or the
input was refused), 2 on usage or I/O errors. `--json` follows
[CLI.md](../../CLI.md): rules `maskcheck/semi-transparent`, `mosaic`,
`blurred`, `not-masked`, `thumbnail-leak`, `covered-text`, `semi-cover`,
`image-under-cover`, `invisible-text`, `unapplied-redact`, `old-revision`;
severity high for sure findings, medium for check. The PDF CLI takes a paint
log, not a PDF: the PDF-in command is the safecopy bundle's.

```
$ convert scan.jpg scan.pgm && maskcheck image --box 312,226,204,38 scan.pgm
scan.pgm: box 312,226,204,38: mosaic (8 px blocks): can be matched back  [inside std 56.44, sharpness 0.558]
```

Paint-log JSON (what `paint_doc_from_json` reads; a single page object without
`"pages"` works too):

```json
{"pages": [{"area": 501156,
            "ops": [{"op": "glyph", "bbox": [x0, y0, x1, y1], "invisible": false},
                    {"op": "path", "subpaths": [{"pts": [[x, y], ...], "curved": false}],
                     "clip": [x0, y0, x1, y1], "text_clip": false,
                     "alpha": 1, "normal": true, "neutral": true},
                    {"op": "fill", "bbox": [...], "alpha": 1, "normal": true, "neutral": true, "rect": true},
                    {"op": "image", "bbox": [...], "id": 0, "w": 856, "h": 540}],
            "annots": [{"subtype": "Square", "rect": [...], "interior": [0, 0, 0], "ca": 1}]}],
 "images": [{"id": 0, "w": 856, "h": 540,
             "tiles": [{"x": 0, "y": 0, "w": 856, "h": 540, "px": "<base64 grey bytes>"}]}]}
```

Coordinates are page space in points (y up). `path` is a filled path as it
was painted (the engine applies the cover rules); `fill` is one already
judged. `area` (or `w` and `h`) is the page's size. Image tiles are grey
pixels, top row first; the callback answers a region from a tile that holds
all of it.

## Gate

`make verify` (about 20 s cold on 4 vCPU): no_std, `forbid(unsafe_code)`,
wasm32 build; the tests above; difflib re-derived and checked live against
CPython with a fresh seed; the 20 image fixtures rebuilt byte for byte from
the P32 generator. `make verify-full` adds the PDF fixtures rebuilt from the
P33 builders (needs LibreOffice) and the 100-card sweep.

Fixtures and their generators: `research/maskcheck/` (`mk_images.py`,
`mk_paintlogs.py`, `difflib_cases.py`, `imgsweep.py`). Nothing in
`tests/data` is a real document: the cards and PDFs are synthetic, and the
public PDFs P33 also ran on stay outside the repository.

## Limits

- Box verdicts were measured on synthetic cards: printed paper texture,
  JPEG quality 50-95, axis-aligned boxes. A tilted photo of a card, a cover
  drawn with a brush instead of a rectangle, or heavy re-compression after
  masking are not in the fixtures.
- `find_boxes` does not find blurred boxes and misses some mosaics at JPEG
  quality 50-75; covers smaller than 20 × 12 px that are not opaque are not
  reported (they look like the holes in glyphs).
- A picture pasted over text as a cover (an image, not a filled path) is not
  counted as a cover.
- `revision_diff` is quadratic in the worst case, like difflib: a
  40,000-character text takes about 0.7 s.

License: MIT OR Apache-2.0.
