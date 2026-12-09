# pdfpages

A PDF **page engine**: merge, split, pick, reorder and turn pages, and put
photos into a PDF, without drawing a page. Zero dependencies, `no_std` +
`alloc`, `#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`, so
the same code runs in a CLI and in a single offline HTML page.

It works on the objects, never on pixels: text stays text, fonts and
pictures are copied byte for byte, and a 200-page file merged with its own
reversed, turned copy (400 pages) takes about 5 ms on one core (pdfunite: 43
ms on the same files).

It is the engine of the Anollim tools `pdfmerge` (R5-03, merge and split
PDFs in the browser) and `img2pdf` (R5-04, photos to PDF), and of the
picture and revision features that build on them.

| side | what |
|---|---|
| read | `%PDF-` header; classic cross-reference tables; cross-reference streams (`/W`, `/Index`, PNG predictors); hybrid files (`/XRefStm`); object streams (`/ObjStm`); incremental saves (`/Prev` chains, the newest entry wins); a recovery scan of `n g obj` when the table is missing or lies; stream extents from `/Length` checked against `endstream`; the page tree with inherited `/Resources`, `/MediaBox`, `/CropBox`, `/Rotate` |
| filters | FlateDecode (own inflate, cross-tested against zipkit), LZWDecode (both `/EarlyChange`), ASCII85Decode, ASCIIHexDecode, RunLengthDecode, filter chains, PNG predictors (all five row filters) and the TIFF predictor at 1 to 16 bits; DCT/JPX/JBIG2/CCITT are passed through as stored |
| write | only the objects the chosen pages reach, renumbered, with a classic cross-reference table written as runs of used numbers; inherited page entries made explicit; `/Rotate` = (own + turn) mod 360; annotations and links kept |
| photos | JPEG as DCTDecode, not re-encoded (Adobe CMYK JPEGs get `/Decode [1 0 1 0 1 0 1 0]`); PNG's IDAT data as FlateDecode with `/Predictor 15`, palette and 16-bit included; paper, margin, fit, orientation and EXIF orientation. A file it cannot pass through untouched (PNG alpha or tRNS transparency, interlaced PNG; lossless, hierarchical, arithmetic or 12-bit JPEG, or one with 2 or more than 4 components; damaged) is refused with the reason, so the caller can re-encode it |

## Use

```rust
use pdfpages::{Doc, assemble};

let a = Doc::open(&std::fs::read("a.pdf")?)?;
let b = Doc::open(&std::fs::read("b.pdf")?)?;
// a's page 1, then b's pages 3 and 2 turned 90 degrees clockwise.
let out = assemble(&[a, b], &[(0, 0, 0), (1, 2, 90), (1, 1, 90)])?;
std::fs::write("out.pdf", out)?;
```

| call | gives |
|---|---|
| `Doc::open(&bytes)` | a document, or `Error::NotPdf`, `Encrypted`, `Damaged`, `TooLarge`, `Unsupported` |
| `doc.page_count()`, `doc.page_info(i)` | pages; `PageInfo { media_box, crop_box, rotate }` with inheritance applied |
| `doc.recovered()`, `doc.version()` | whether the recovery scan was needed; the header (or catalog `/Version`) version |
| `assemble(&docs, &[(doc, page, turn)])` | a new PDF of those pages in that order; the same page may appear twice; `turn` is a clockwise multiple of 90, negative allowed |
| `images_to_pdf(&[Image], &ImageOpts)` | a PDF with one photo per page; `probe(&bytes)` says whether a file is taken as it is (`Facts`) or why not (`Refusal`) |
| `doc.images()` | every image XObject: `ImageInfo { obj, generation, width, height, bpc, color_space, filters, decode_parms, smask, image_mask, length, pages, placed }`; `placed` is the drawn size on each page, found by walking `q`/`Q`/`cm`/`Do` through forms |
| `doc.stream_raw(n)`, `doc.stream_decoded(n)` | a stream as stored, or with its filters undone |
| `doc.assemble_with_replacements(&[(obj, dict, data)])` | the document with those streams replaced (pictures swapped for smaller JPEGs, say), original object numbers kept, unreachable objects dropped |
| `doc.get(n)`, `doc.resolve(&obj)`, `doc.page_dict(i)`, `doc.page_contents(i)` | the object model (`Obj`, `Dict`) for readers that need more than pages |
| `revisions(&bytes)` | the incremental-save revisions, oldest first: `Revision { end, startxref, xref_kind, prev }`; `Doc::open(&bytes[..end])` opens that revision |
| `Doc::open_with(&bytes, &hook)`, `doc.encrypt_dict()`, `assemble_with(.., Some((&dict, &hook)))` | encryption hooks (below) |

`page_contents` joins several content streams with `"\n"`, as pypdf's
`get_contents().get_data()` does: with a plain space, a `%` comment at the
end of one stream would swallow the start of the next.

## What a merged file keeps

Kept: every page's content, resources, annotations, links, boxes, user
unit and the rest of the page dictionary. Links to pages that are kept point
at the new page (the first pick when a page is picked twice). **Named
destinations** (catalog `/Dests`, the `/Names` `/Dests` tree, GoTo actions
naming one) are made explicit, because the name tree itself is not copied.
Links to pages that were left out are made inert (their `/Dest` or GoTo
action removed; the rectangle stays).

Dropped: the **outline** (bookmarks), the document name tree (named
destinations as such, embedded files, JavaScript), the AcroForm dictionary
(form fields still show, but are no longer fillable as a form), the
structure tree (tags), article beads, page labels, the document `/Info`
dictionary and XMP metadata. The output is a fresh PDF 1.x (the highest
input version) with a classic table; nothing of the input's own xref,
object streams or incremental history is kept.

## Encrypted files

`Doc::open` refuses an encrypted file with `Error::Encrypted` ("open it with
its password and save a copy without one"): the engine has no ciphers. A
caller that has them passes a hook:

```rust
type Hook<'a> = &'a dyn Fn(u32 /* obj */, u16 /* gen */, Kind /* String | Stream */, &[u8]) -> Vec<u8>;
```

`encryption(&bytes)` gives the `/Encrypt` dictionary and `/ID` so the caller
can derive a key; `Doc::open_with(&bytes, &decrypt)` calls the hook for every
string and stream; `assemble_with(&docs, &picks, Some((&dict, &encrypt)))`
writes `/Encrypt` and `/ID` and calls the hook with the new object numbers.
Neither direction touches cross-reference streams, the `/Encrypt`
dictionary, or `/Metadata` streams when `/EncryptMetadata` is false. The
tests drive it with a toy XOR hook, and with a 60-line MD5 + RC4 standard
security handler (R3) that opens pypdf's RC4-128 file.

## Revisions

`revisions` follows the `startxref` chain from the last `%%EOF` back through
`/Prev`. A cross-reference section counts as a revision only when some
`startxref` points at it, so a linearized file's first-page table is not a
revision of its own, and a `%%EOF` marker outside the chain does not count.

## Caps

| what | cap |
|---|---|
| nesting of arrays and dictionaries | 100 |
| one object stream decoded | 64 MiB (256 MiB for all of them together) |
| one cross-reference stream decoded | 64 MiB |
| any stream decoded through the API | 512 MiB (`MAX_DECODED`) |
| `/Prev` sections | 1024 (and no section twice) |
| pages | 1,048,576 |
| forms walked for `images()` | 4096 calls, 12 deep |
| photo page | 14,400 pt (200 inches) a side |

Reference cycles (page tree, `/Prev`, forms, name trees) are cut, not
followed. Measured: no input in the fuzz runs made the heap peak above 8.2×
the input size plus 4 KiB.

## CLI

```
pdfpages info [--json] <pdf>
pdfpages pick <out> <file>[:<pages>][@<turn>]...      pick in.pdf:1-3,8-@90 b.pdf
pdfpages split <pdf> <prefix>
pdfpages photos [--paper=a4|letter|original|<w>x<h>] [--margin=<mm>] [--fit=contain|cover]
                [--orient=auto|portrait|landscape] <out> <image>[@<exif orientation>]...
pdfpages probe <image>
pdfpages images [--json] <pdf>
pdfpages replace <in> <out> <obj>=<image>...
pdfpages contents <pdf> <page>       pdfpages stream [--raw] <pdf> <obj>
pdfpages object <pdf> <obj>          pdfpages page <pdf> <page>
pdfpages revisions [--json] <pdf>
```

It follows the repository's [CLI.md](../../CLI.md): `--json` writes one line
per file, `{"input","ok","findings",...}` (a damaged file read by scanning
has the finding `pdfpages/recovered`; a file that cannot be opened is
`"ok":false` with an `"error"`), exit 0 ok, 1 input rejected, 2 usage or
I/O error.

## Gate

`make verify` (about 25 s cold, 10 s warm on 4 vCPU; no network):

- **hygiene**: `#![no_std]`, `#![forbid(unsafe_code)]`, no dependencies; the
  library builds without std and for `wasm32-unknown-unknown`.
- **fixtures**: 18 files (LibreOffice 24.2, pypdf 6.17, reportlab, hand-made
  cross-reference streams, object streams, a hybrid file, 2- and 3-revision
  incremental saves with tables and with streams, an Acrobat-style linearized
  file, every filter, named destinations, wrong offsets, RC4-128, truncated,
  not a PDF). Page count, turn and boxes equal what pypdf reads
  (`tests/data/expect.tsv`); the 3 unreadable ones are refused the way pypdf
  and poppler refuse them.
- **assemble**: all 42 fixture pages merged and reread (boxes, turns,
  content equal), split one by one, turned, reordered, duplicated.
- **images**, **encryption**, **revisions**, **filters** (inflate equals
  zipkit's inflate on 360 zipkit deflate streams, levels 0 to 9).
- **robustness**: every fixture cut at 300 points, 6,000 seeded mutations,
  11 hand-made traps (cycles, lying lengths, huge counts, 100,000-deep
  nesting) and a 300 MiB deflate bomb (refused at 64 MiB, 0.15 s); no panic,
  heap peak ≤ 24× input + 2 MiB.
- **oracle** (when python3 with pypdf and Pillow, and poppler-utils, are
  installed; `research/pdfpages/oracle.py`): the live readers judge the CLI.
  Page info and content streams equal pypdf's for all 42 pages, font streams
  decode the same, merge output equals pdfunite's page for page, split
  equals pdfseparate's, turned pages read the same turn in pypdf and
  pdfinfo, named destinations land on the kept page, photo JPEG streams equal
  the files byte for byte and PNG pixels equal Pillow's, the CMYK JPEG
  renders in the right colours (poppler (224, 201, 176), Pillow (226, 207,
  187)), image lists equal pypdf's and pdfimages', replaced pictures read as
  JPEG with the text unchanged, and each revision's page count and content
  equal pypdf's on `bytes[..end]`.

`make verify-full` adds a rebuild of every fixture (needs LibreOffice and
reportlab; the rebuilt files must still read as `expect.tsv` and
`revisions.tsv` say) and 300,000 mutations with a random seed (39 s, no
panic, heap peak 8.2× input).

## Not covered

- Drawing: it cannot render, flatten or OCR a page.
- Decryption ciphers: RC4 and AES are the caller's, through the hooks.
- Outlines, form fields as a form, tags and page labels do not survive a
  merge (above). Pages keep their look.
- Writing cross-reference streams or object streams: output is always a
  classic table, so files with many small objects can come out somewhat
  larger than an object-stream input.
