# tplfill

Fills Word (.docx) and Hangul (.hwpx) templates from a list of people, with no
dependencies (`no_std` + `alloc`, `forbid(unsafe_code)`, builds for
`wasm32-unknown-unknown`). One file per person, and one combined file for printing; the
template's look stays as it is. It is the engine of the 명단으로 문서 채우기 app (`docfill`,
R9-05).

A school office has `가정통신문.docx` with `{{이름}} 학부모님`, a roster of 300 students,
and a deadline. Typing `{{이름}}` in Word rarely leaves it in one piece: spell-check marks,
bookmarks, a bold brace or a tracked change cut it into several runs, and a find-and-replace
that looks at one run at a time misses it. On the 19 templates of this crate's corpus such a
replace fills **63 of 183 placeholders (34%) and not one template completely**; `tplfill`
fills all of them, for 300 people each, and an independent reader and LibreOffice find every
value where it belongs.

- **Placeholders are found however the program stored them.** `{{키}}` and `{{키:형식}}`
  are matched on a paragraph's joined text, across `w:proofErr`, `w:bookmarkStart/End`,
  runs with other formatting, `w:hyperlink`, `w:smartTag`, `w:ins` (tracked insertions);
  `w:delText` (tracked deletions) is left out. A paragraph inside a paragraph (a text box,
  a table cell in Hangul, `w:txbxContent`, `hp:subList`) is read on its own, so the outer
  paragraph is never cut wrong. The value goes into the run where `{{` starts and takes its
  look; the rest of the cut placeholder is emptied, every other element stays.
- **The other ways templates mark a blank** work too: Word MERGEFIELDs (`w:fldSimple` and
  `w:fldChar` begin/instrText/separate/end, with `\b`, `\f`, `\*`, `\#`, `\@`), Word content
  controls (by `w:tag`, then `w:alias`), Hangul click-here fields (누름틀,
  `hp:fieldBegin type="CLICK_HERE"`, by name or, unnamed, by their guide text) and
  mail-merge fields, and pictures whose alternative text is `{{사진}}`.
- **Every file is well-formed and complete.** Values are escaped; line breaks and tabs in
  a value become `<w:br/>`/`<w:tab/>` or `<hp:lineBreak/>`/`<hp:tab/>`. Fuzzing found two
  kinds of well-formed template that gave broken files (an element inside `w:t`; a content
  control whose content ends in an empty element); both are fixed, 240,000 mutated templates
  since gave none, and the gate keeps checking it.

```rust
use tplfill::{Images, Kind, Record, Template};

// parts: the template's ZIP members (the caller unzips, e.g. with zipkit)
let tpl = Template::open(parts, Kind::Docx)?;
for p in tpl.placeholders() {
    println!("{} {} {:?}", p.key, p.kind.name(), p.locations[0].context); // 이름 braces "{{이름}} 학부모님"
}
let mut rec = Record::new();
rec.insert("이름".into(), "O'Neil & <주>".into());
rec.insert("금액".into(), "1234500".into());
let roster = vec![rec];
let report = tpl.report(&roster);              // keys no one has, unused columns, empty values
let one = tpl.fill(&roster[0], &Images::new()); // one.parts: the filled package's members
assert!(one.missing.is_empty());               // keys the record lacks (left as {{key}})
let all = tpl.combine(&roster, &[]);           // one file, each person from a new page
```

`fill_with`, `combine_with` and `preview_with` take a format hook
`fmt(key, spec, value) -> String` (a bundle can add Korean particles with hangulkit there);
call `tplfill::default_format` for the specs it does not handle.

## Placeholders

| In the template | Key | Spec |
|---|---|---|
| `{{이름}}`, `{{ 이름 }}` | `이름` | none |
| `{{금액:쉼표}}`, `{{금액：쉼표}}` (full-width colon) | `금액` | `쉼표` |
| `{{생일:날짜:yyyy.MM.dd (ddd)}}` | `생일` | `날짜:yyyy.MM.dd (ddd)` |
| `MERGEFIELD 금액 \# "#,##0" \b "금액: "` | `금액` | `#,##0` (`\b`/`\f` text only around a non-empty value; `\*` Upper, Lower, FirstCap, Caps) |
| `MERGEFIELD 생일 \@ "yyyy년 M월 d일"` | `생일` | `날짜:yyyy년 M월 d일` |
| content control with tag `보호자` (or title only) | the tag, then the title | none |
| 누름틀 named `반` (or unnamed, guide text `반`) | `반` | none |
| picture with description or title `{{사진}}` (Word: `wp:docPr`/`pic:cNvPr`; Hangul: the picture's comment), or a picture content control tagged `도장` | `사진`, `도장` | none |

Not placeholders: `{{}}`, `{{ }}`, `{ {가} }`, a `{{` with no `}}` before the paragraph ends
or before a tab, line break or object, bodies over 200 characters, text inside deleted
revisions. A key the record lacks keeps its `{{key}}` (or its field) and is listed in
`Filled::missing`; a key with an empty value is filled with nothing and listed in
`Filled::blank`.

## Formats (`default_format`)

| Spec | Value | Result |
|---|---|---|
| none | anything | as it is |
| `쉼표` (`comma`, `천단위`) | `1234567`, `-1234.5`, `1,234` | `1,234,567`, `-1,234.5`, `1,234`; not a number: as it is |
| `#,##0`, `#,##0.00`, `0` (Word picture) | `1234.5` | `1,235`, `1,234.50`, `1235` |
| `날짜` | `2024-03-05`, `2024.3.5`, `2024/3/5`, `20240305` | `2024년 3월 5일`; not a valid date: as it is |
| `날짜:<pattern>` | `2024-03-05` | `yyyy yy MM M dd d` and `ddd`/`aaa` (화), `dddd`/`aaaa` (화요일), `'literal'` |

## What else changes in a filled file

- Hangul `Preview/PrvText.txt` (the text Explorer and Hangul show before opening) is
  written again from the filled body, in the template's encoding: UTF-8 without BOM, CR LF
  lines, table cells and shape text in `<...>`, as in 19 Hancom-saved files checked for this
  (hwpxlib's test files, used as data only). Otherwise every person's preview would show the
  template or the first person.
- Pictures of the template's first page that cannot be redrawn are removed with every
  reference to them: Hangul `Preview/PrvImage.png` (and its `content.hpf` item), Word
  `docProps/thumbnail.*` (its relationship and content type).
- Word: the mail-merge data source (`w:mailMerge` in settings and its relationship) goes, so
  Word does not ask for the old data file; a filled content control loses
  `w:showingPlcHdr`, its `w:dataBinding` and the grey placeholder style; MERGEFIELDs become
  plain runs with the field's own look (other fields such as PAGE stay).
- Hangul: a changed paragraph's `hp:linesegarray` (the line layout cache) is dropped so
  Hangul lays it out again instead of using widths measured for `{{이름}}`; filled click-here
  fields stay fields with the value as their text.
- A picture's `{{사진}}` description becomes `사진`.
- Tracked changes stay as they are (accept them in the template if they should not print).

## The combined file

**Word:** the people's bodies follow one another, each person's last section ending in a
section break (the template's own `w:sectPr`, forced to start a new page), and the last
person keeping the body's final `w:sectPr`. The brief asked for page-break paragraphs and
only the last `w:sectPr`; section breaks were chosen instead because they never leave an
empty page after a full one, keep templates with several sections (a portrait page and a
landscape page) right, and give each person their own filled header and footer. Each
person's first section restarts page numbers at the template's start (1), so a PAGE field
prints as in the person's own file. Bookmark ids and names, revision ids, drawing ids
(`wp:docPr`), content-control ids, footnote and endnote numbers, picture relationships and
file names, header and footer parts, and list numbering (restarted for each person) are made
unique.

**Hangul:** the people's paragraphs follow one another in one section; each person's first
paragraph gets `pageBreak="1"` and a new page number control
(`<hp:ctrl><hp:newNum num="1" numType="PAGE"/></hp:ctrl>`, as Hangul writes it), and
`hp:secPr` stays only with the first person. Object, field and `instid` ids are made unique.
A template with several sections gets several sections per person instead (section files,
`content.hpf` and `secCnt` kept in step), each person's first section starting its page
numbers at 1.

Not handled: NUMPAGES (Word) counts the pages of the whole combined file.

## Pictures

A picture placeholder keeps its frame: the same size on the page, the new picture cropped
to fill it without stretching (Word `a:srcRect`, Hangul `hp:imgClip`/`hp:imgDim`). PNG,
JPEG, GIF and BMP are recognized by their bytes; anything else keeps the template's picture
and is listed in `Filled::bad_images`. Each person's picture is a new part
(`word/media/tplfill_N.png`, `BinData/tplfill_N.png` with its `content.hpf` item); the
combined file holds one per person. The Hangul crop follows the hwpxlib samples (picture
size × 75 per pixel) and is checked for structure, not in Hangul itself.

## Compared with per-run replacement

What a python-docx style replace (each `w:t` / `hp:t` text on its own) fills on the same
templates (`naive_per_run_replace` in `tests/corpus.rs`):

| Template | Per-run replace | tplfill |
|---|---|---|
| word-split (proofErr, bookmarks, bold brace, tab) | 5 of 13 | 13 |
| word-links (hyperlinks, tracked insert and delete) | 4 of 9 | 9 |
| word-merge (MERGEFIELD simple and complex) | 0 of 8 | 8 |
| word-controls (content controls) | 4 of 8 | 8 |
| word-boxes (text box, header, footer, footnote, nested table) | 6 of 11 | 11 |
| word-picture (pictures, numbered list) | 5 of 8 | 8 |
| word-sections (portrait + landscape sections) | 5 of 7 | 7 |
| the same 7 saved again by LibreOffice | 0 of 69 | 69 |
| hangul-split | 4 of 11 | 11 |
| hangul-click (누름틀, mail-merge field) | 5 of 9 | 9 |
| hangul-boxes (table cell, text box, header) | 8 of 11 | 11 |
| hangul-picture | 9 of 10 | 10 |
| hangul-sections | 8 of 9 | 9 |
| **all 19** | **63 of 183 (34%), 0 templates complete** | **183, all 19** |

LibreOffice writes `{{`, the key and `}}` as separate runs whenever they were, so on
LibreOffice-saved files per-run replace finds nothing.

## Speed

300 people, 4 vCPU (`make verify-full` prints these):

| | Word templates | Hangul templates |
|---|---|---|
| native, 300 fills | 2.5–30 ms | 17–58 ms |
| wasm32 (node 22), 300 fills | 2.5–17.5 ms | 10–17 ms |
| wasm32, template unzipped + 300 fills each zipped (deflate) | 41–241 ms | 291–353 ms |
| wasm32, combined file + zip | 9–131 ms | 19–60 ms |

The brief's limit, 300 .docx files in wasm32 under 1 s (P29's CPython prototype: 0.19 s
without ZIP), holds with the ZIP step included; deflate is most of the time.

## Gates

- `make verify` (38 s cold on 4 vCPU, 6 s warm; no LibreOffice): hygiene, `no_std` and
  wasm32 builds, the corpus rebuilt byte for byte by `research/tplfill/mkcorpus.py`, and
  `cargo test --release`: 19 templates × 300 people one by one (42,000 values and every
  promised paragraph read back by doctext, no `{{` or «field» left, every XML part
  well-formed, OPC relationships and content types complete, hwpxwrite's package rules on
  every Hangul file with object ids unique, previews rewritten, thumbnails gone) and combined
  (every value, a section or page break and page number 1 per person, unique ids), the
  per-run comparison, 12 hand-written cases, 8,000 fuzz inputs, and the CLI.
- `make verify-full`: verify, then LibreOffice (`research/tplfill/oracle.py`): 14 Word
  templates × 300 people combined and printed to PDF give exactly people × template pages
  (4,800 pages), every paragraph `preview` promises for person *i* is on person *i*'s
  pages (28,500 paragraphs), the picture templates hold a picture per person and key, 70
  single files read back by LibreOffice with no `{{`, and every XML part of the Hangul
  files parses with expat; the wasm32 timing above; and 200,000 fuzz inputs with a fresh
  seed.

The corpus (`tests/data`, made by `mkcorpus.py`): 7 Word templates written the way Word
stores text (spell-check marks, bookmarks, formatting changes inside a placeholder, tracked
changes, hyperlinks, MERGEFIELD in both forms with format switches, content controls with
placeholder text and data binding, a picture control, text boxes in `mc:AlternateContent`,
header, footer, footnote, nested table, picture descriptions, numbered list, thumbnail,
mail-merge data source, two sections), the same 7 saved again by LibreOffice (`lo-*`), and 5
Hangul templates built on hwpxwrite's demo file (runs cut by character shape, click-here and
mail-merge fields, table cell, text box, header, picture, two sections, preview text and
picture).

## Command line

```
tplfill fields 가정통신문.docx                      # key, kind, where (or --json)
tplfill preview 가정통신문.docx 명단.csv 3            # the filled paragraphs of 3 people
tplfill fill --name '{번호}_{이름}' 가정통신문.docx 명단.csv out/
tplfill combine --images 사진/ 명찰.hwpx 명단.csv 명찰-인쇄.hwpx
```

The template is a .docx or .hwpx file (or an unpacked one); the roster is UTF-8 CSV (BOM,
comma or tab, quoted fields with line breaks). `--images DIR` takes each picture key's file
name from its column. File names are made safe for Windows and numbered when two people
share one. Exit 0 when every key is in the roster, 1 when some are not (the files are still
written, those placeholders left as they are) or the template cannot be read, 2 on usage
errors and missing files. `--json` writes
one line in the shape of [CLI.md](../../CLI.md): `tplfill/missing-column` (medium),
`tplfill/unused-column`, `tplfill/empty-value` (low, with the CSV line),
`tplfill/bad-picture`, `tplfill/left-as-is` for template parts not handled (a content
control around table rows, a click-here field without its end).

The files written by the command line are stored ZIPs (no compression); the app zips with
zipkit.
