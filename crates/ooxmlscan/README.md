# ooxmlscan

Find what an Office file carries where nobody looks, and write a copy without it.

An `.xlsx` that shows one harmless sheet can also carry a hidden sheet of student
records (Jeju, March 2024: 409 students' names, classes and grades in a hidden tab of a
file posted to a school website), a pivot table's copy of its whole source table, comments
with their authors' names, a photo with the GPS position it was taken at, and the author's
name in its properties. Korea's privacy regulator tells staff to check hidden sheets,
rows, columns, comments, change history and properties by hand before posting a file.
Excel's Document Inspector removes some hidden places but does not say whether there is
personal data in them, does not look at pivot caches, and is not there for Hancell or web
users. `ooxmlscan` reads the parts of the package and reports every such place with what
is in it, as text items a personal-data detector can run over.

- 41 places in spreadsheets, each with a plain Korean explanation: hidden and *very* hidden
  sheets, hidden rows and columns (and zero height / width), rows hidden by a filter or a
  collapsed group, `;;;`-style number formats, text the same colour as its fill (theme
  colours and tints resolved as Excel does), 1-point text, values under merged cells, cells
  outside the print area, headers and footers, comments and threaded comments with their
  authors, pivot-cache records and the field values no pivot table shows, chart caches,
  values copied from external workbooks and their paths, shared-workbook change history,
  shared strings no cell uses, hidden and constant defined names, core / app / custom
  properties, the `fileSharing` user name, embedded files and the paths inside them, photo
  EXIF / XMP (GPS, camera owner, serial numbers), thumbnails, shapes and hidden shapes,
  alt text, hyperlinks to local paths and mail addresses, data-connection strings (with
  passwords), custom XML, printer names, data-validation messages, macros, signatures,
  add-in data, rich data, parts nothing refers to, and parts that cannot be read.
- `clean`: a copy without what you choose (comments, properties, pivot records, hidden
  sheets, hidden cells, photo metadata, thumbnails, printer settings, external values,
  change history, custom XML, unused strings, orphan parts, hidden names). Edits are byte
  spans, so everything else in a part stays as written. Hidden sheets that formulas use are
  kept, with a warning (removing them would turn those formulas into `#REF!`); strings only
  removed content used are blanked from the string table; the digital signature, which any
  change breaks, is removed and said so.
- `mask`: rewrite chosen text items in place (cells become plain text cells so a
  recalculation cannot bring the value back; other places are rewritten where they are).
- A strict XML 1.0 + Namespaces tokenizer that keeps byte spans: prefixes resolved to URIs
  (so `x:sheet` and `sheet` are the same element, and attribute order does not matter: the
  regex scan this replaced missed both), only the predefined entities (no DTD, so no entity
  bombs), bounded depth, attributes and nodes, UTF-8 and UTF-16 parts.
- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds for
  `wasm32-unknown-unknown`. The zip container is read by the caller (the `sendcheck`
  product uses the workspace's `zipkit`); this crate takes a map of part names to bytes.

## Use

```rust
use ooxmlscan::{Package, Place, scan, clean::{self, Options}};

let mut pkg = Package::new();
for (name, bytes) in parts { pkg.insert(name, bytes); }        // from any zip reader
let report = scan(&pkg);
for f in report.hidden_findings() {
    println!("[{}] {}", f.place.id(), f.summary);             // 숨긴 시트 '명단': 값이 든 칸 1,200개.
}
for t in report.texts.iter().filter(|t| t.place.is_hidden()) {
    // run a personal-data detector over t.text; report.location(t) is e.g. 명단!B3
}
let out = clean::clean(&pkg, &report, &Options::all());     // out.package, out.done, out.warnings
```

Command line (on an unpacked file, e.g. `unzip notice.xlsx -d notice`):

```
$ ooxmlscan scan notice
xlsx (14 parts, 1,214 text items)
  [hidden-sheet] 숨긴 시트 '명단': 값이 든 칸 800개.
  [very-hidden-sheet] 숨긴 시트 '원본': 값이 든 칸 800개. 엑셀 메뉴로는 숨기기 취소도 안 되는 '아주 숨김' 상태입니다.
  [hidden-columns] '행사안내' 시트 숨긴 열 1개(E)에 값이 든 칸 1개
  [invisible-format] '행사안내' 시트 표시 형식(';;;')으로 화면에 안 보이게 한 칸 1개
  [comments] '행사안내' 시트 메모 1개 (작성자: 홍길동)
  [doc-properties] 파일 속성에 만든 이: 홍길동 (교무부)
$ ooxmlscan scan notice --json --texts      # everything, for tools
$ ooxmlscan clean notice clean-dir          # all actions; --only a,b / --keep a,b
$ ooxmlscan mask notice masked-dir 900101-1234568 '900101-1******'
$ ooxmlscan places                          # every place, with its explanation
```

`scan` exits with 1 when a hidden place holds content, `clean` when something it should
have removed is still there on a re-scan.

## How it is checked

`make verify` (about 35 s):

- **Fixtures.** `research/ooxmlscan/gen_fixtures.py` writes 60 files, one per hiding place
  and writer: openpyxl, hand-written parts patched into openpyxl output (threaded comments,
  pivot caches, external links, revisions, shapes, connections, signatures, ...), the same
  files round-tripped through LibreOffice, and a real pivot table made by LibreOffice through
  UNO over a hidden sheet. Writer variants: a prefixed SpreadsheetML namespace with reversed
  attribute order, Strict OOXML namespaces, a UTF-16 part, inline rich text without cell
  references. Each fixture lists every place the scanner must report: all 83 planted places
  are found in exactly their place and nothing else is reported (100%, 0 unexpected).
- **Clean and mask.** For every fixture: the cleaned copy is sound (every XML part parses,
  every internal relationship resolves, every part has a content type), a re-scan finds
  nothing the chosen actions cover, the visible cells are unchanged, and cleaning the copy
  again changes nothing. Masking every planted marker leaves none behind except where the
  place cannot be rewritten (photo metadata, printer names: those are removed instead).
- **XML tokenizer.** Every input of up to 6 symbols over a 15-symbol XML alphabet (12.2
  million), 30,000 mutations of the fixtures' real parts: no panic, spans in order. 50,000
  generated OOXML-shaped documents, a third corrupted by one edit, give the same verdict
  and the same elements, namespace URIs, attributes and text as expat 2.9 (30,665
  well-formed, 0 differences). Linear time, about 190 MB/s.
- **Robustness.** 2,700 fixture packages with a part deleted, swapped or mutated (bad
  references, ranges over the whole sheet, huge indexes, broken XML), plus garbage:
  scanned, cleaned and masked without a panic.

`make verify-full` adds the live oracles: the fixtures regenerated from scratch (catches
drift in openpyxl or LibreOffice), expat re-run on the corpus, and every cleaned and masked
copy (180) opened by openpyxl and converted by LibreOffice, with the visible values and
the first sheet as CSV equal to the original's for copies that keep hidden cells.

## Limits

- Excel itself is not among the oracles (not available here); LibreOffice and openpyxl
  are. The cleaner only deletes parts and relationships, deletes or rewrites elements and
  attributes the schema marks optional, and blanks text, so what Excel accepts before it
  accepts after; Excel acceptance of every action is still a thing to confirm on Windows.
- Conditional formatting and table styles can colour a cell differently from its own
  style, so text inside those ranges is not judged by colour (no false "faded" reports on
  styled tables, at the cost of missing white-on-white inside them).
- Word and PowerPoint places (tracked changes, hidden text, speaker notes, hidden slides)
  are defined in the report types; their checkers are next.
