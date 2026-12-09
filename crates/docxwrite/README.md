# docxwrite

Write Word documents (`.docx`, WordprocessingML, ECMA-376 / ISO/IEC 29500)
from a small document model, with no dependencies: `no_std` + `alloc`,
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`, so the same
code runs in a CLI and in a single offline HTML page.

It is the Word half of the Anollim tool `aidoc` (AI answer → 한글·워드 문서):
`mdparse` reads the Markdown, `docxwrite` writes `.docx`, `hwpxwrite` writes
`.hwpx`. The model types and their JSON are **the same as `hwpxwrite`'s**, so
the bundle fills one model and gets both files.

| model | written as | what Word shows |
|---|---|---|
| heading 1..6 | built-in styles `heading 1`..`heading 6` with outline levels 0..5 | "제목 1".. in the style gallery, navigation pane, generated table of contents |
| paragraph | `Normal` | 맑은 고딕 10 pt, line 1.08, 8 pt after (Korean Word's new document) |
| bold / italic / underline / strike / sup / sub | `w:b` `w:i` `w:u` `w:strike` `w:vertAlign` | as is |
| inline code | Consolas (Hangul: 맑은 고딕) on a light shade | |
| link | `w:hyperlink` + built-in `Hyperlink` character style; ` (address)` after the text, unless the text already is the address (`mailto:`, `http(s)://` and a trailing `/` ignored) | Ctrl+click opens it; printed pages keep the address |
| `#name` link | `w:hyperlink w:anchor` | jumps to a bookmark of that name |
| numbered / bulleted list, 9 levels | `numbering.xml`: one numbering per list, items in `List Paragraph` | real Word lists: numbers restart per list and follow edits, Tab / Shift+Tab change level |
| task item | ☐ / ☑ before the text | |
| table | `Table Grid` style, fixed column widths from the text, header row bold, shaded and repeated on every page (`w:tblHeader`), column alignment | |
| quote | built-in `Quote` style: indented, grey, bar on the left | |
| code block | `Code` style: one paragraph per line, Consolas, shaded box, tabs to 4 spaces | |
| rule | empty paragraph with a bottom border | |
| page break | `w:pageBreakBefore` on the next paragraph (or the table's first cell) | no empty paragraph at the top of the new page |

For converters from other formats (`hwpconv`: 한글 .hwp → .docx) the model also has:

| model | written as | what Word shows |
|---|---|---|
| aligned paragraph (`Block::Aligned`: left, center, right, justify, distribute) | `w:jc` `left` `center` `right` `both` `distribute` | 왼쪽 / 가운데 / 오른쪽 / 양쪽 / 배분 맞춤 |
| run size and font (`Style::size` in hundredths of a point, `Style::font`) | `w:sz`/`w:szCs` in half points, `w:rFonts` on every script slot | the size and font in the toolbar |
| merged cells (`Table::spans`: top-left cell, rows, columns) | `w:gridSpan` on the first cell, `w:vMerge restart` / continuation cells in the rows below | 셀 병합: one cell over the merged places |
| cells holding blocks (`Table::cells`: paragraphs, aligned paragraphs, lists, pictures, nested tables) | the blocks inside `w:tc` (paragraphs in `No Spacing`), an empty paragraph after a nested table | a table inside a cell; tables nested more than 16 deep are written as text, one paragraph per row |
| picture (`Block::Image`: PNG, JPEG, GIF, BMP, EMF or WMF bytes, size in hundredths of a point) | `word/media/image<n>.<ext>` (identical pictures share one part), an inline `w:drawing` in its own paragraph, the description as `descr` | the picture in line with text; no size → its pixel size at 96 dpi; wider than the column → scaled down to it; other data → its description as text (or `[그림]`) |

None of these change what the writer makes for a document without them (the
recorded fixtures are byte for byte the same).

## Use

```rust
use docxwrite::{Block, Doc, Inline, Options, Style};

let doc = Doc {
    title: "보고서".into(),
    blocks: vec![
        Block::heading(1, "개요"),
        Block::Paragraph(vec![
            Inline::text("자세한 내용은 "),
            Inline::styled("누리집", Style { link: Some("https://example.go.kr".into()), ..Style::default() }),
            Inline::text("에 있습니다."),
        ]),
    ],
};
let parts = docxwrite::write(&doc, &Options::report()); // Vec<Part { name, data, compress }>
let file = docxwrite::write_docx(&doc, &Options::basic()); // stored ZIP, ready to save
```

From JSON (the CLI and other languages; same JSON as `hwpxwrite`):

```rust
let doc = docxwrite::json::doc_from_json(br#"{"title":"보고서","blocks":[
  {"type":"heading","level":1,"content":"제목"},
  {"type":"paragraph","content":["보통 ",{"text":"굵게","bold":true},{"text":"링크","link":"https://example.com"}]},
  {"type":"list","ordered":true,"start":1,"items":[{"blocks":[{"type":"paragraph","content":"항목"}]},{"checked":true,"blocks":[]}]},
  {"type":"table","align":["left","center",null],"header":["가","나","다"],"rows":[["1","2","3"]]},
  {"type":"quote","blocks":[{"type":"paragraph","content":"인용"}]},
  {"type":"code","lang":"rust","text":"fn main() {}\n"},
  {"type":"rule"},{"type":"pagebreak"}]}"#)?;
```

The additions in JSON: `{"type":"paragraph","align":"center",...}`, inline
`"size": 1200` and `"font": "바탕"`, `{"type":"image","data":"<base64>","width":7200,"height":3600,"alt":"…"}`,
and on a table `"spans": [{"row":0,"col":0,"rows":2,"cols":1}]` (rows counted
with the header first) and `"cells": [{"row":1,"col":0,"blocks":[...]}]`.

### Packing (for the bundle)

`write` returns the parts in this order: `[Content_Types].xml`, `_rels/.rels`,
`word/document.xml`, `word/_rels/document.xml.rels`, `word/styles.xml`,
`word/numbering.xml`, `word/settings.xml`, `docProps/core.xml`,
`docProps/app.xml`. Any ZIP writer works (stored or deflated, any order; the
order above is Word's habit). The `aidoc` bundle packs them with `zipkit`
(deflated); `write_docx` packs them stored with the small writer in `zip.rs`
(CRC-32, UTF-8 names, fixed 1980-01-01 time, so output is reproducible).

### Options and presets

| preset | body | headings | lists | page |
|---|---|---|---|---|
| `basic` | 맑은 고딕 10 pt, line 1.08, 8 pt after | 16 / 14 / 13 / 12 / 11 / 10 pt bold, unnumbered | `1.` `가.` `1)` `가)` `(1)` `(가)` `①` `ㄱ.` `1.` | A4, Korean Word margins (top 30 mm, others 25.4 mm) |
| `report` | 11 pt | numbered `1.` `가.` `1)` `가)` `(1)` `(가)` through a multilevel list linked to the heading styles | same | same |
| `gongmun` | 바탕 15 pt, line 1.6 | 맑은 고딕, numbered as `report` | same | A4, top 30 mm, left 20 mm, right and bottom 15 mm |

Every field of `Options` can be set: fonts by role (`body`, `heading`, `code`,
`code_hangul`), sizes in half-points, line spacing in percent, space after a
paragraph, paper and margins in twips (`options::mm`), `list_numbers`
(`Korean` or `Arabic` = `1.` at every depth), `link_urls`, and the metadata
`creator` and `created` (both empty by default: no author is written).

## Why the XML looks the way it does

- **Every script slot of the font is set.** `w:rFonts` carries `ascii`,
  `hAnsi`, `eastAsia` and `cs`, and the document's East Asian language is
  `ko-KR`. Setting only `ascii` (what many writers do) leaves Hangul in the
  theme's East Asian font, which on a non-Korean Windows is not a Korean one.
- **Built-in style names.** `heading 1` (lower case), `Quote`, `List
  Paragraph`, `No Spacing`, `Hyperlink`, `Table Grid`: Word recognises these
  as its own, shows their Korean names, and the table of contents and
  navigation pane use the headings.
- **One numbering per list.** Each list gets its own `w:abstractNum` and
  `w:num`, with the list's start on its own level and its indent in the level.
  Lists that share one definition continue each other's numbers in Word.
- **Numbered headings follow the outline.** With heading numbers on, the
  written level is the heading's depth in the outline: a heading closes every
  open heading at its level or deeper and opens itself (`text::HeadingLevels`).
  AI answers often start at `###`, so `### A`, `### B`, `#### C`, `## D` is
  written as levels 1, 1, 2, 1 (`1.`, `2.`, `가.`, `3.`). Siblings stay
  siblings, no level is skipped, and an outline that starts at `#` without
  gaps is unchanged. Numbering an orphan level is not pinned down between
  applications: LibreOffice counts the invisible parent, so the next `#`
  becomes `2.` (found by the gate on 178 of 2,000 random documents). An
  earlier rule, "at most one level below the heading before", turned siblings
  into a staircase (`1.`, `가.`, `1)`); the aidoc bundle found it. Without
  heading numbers, levels are kept.
- **Tables never touch.** Word joins two tables with nothing between them, so
  an empty paragraph separates them; the body never ends with a table either.
- **A page break is a paragraph property**, not a break character: a
  page-break run leaves an empty paragraph at the top of the next page in
  LibreOffice. Before a table it goes on the first cell, which both Word and
  LibreOffice turn into "table starts on a new page".
- **Link addresses are URIs.** Spaces, Hangul, `"<>\^`{|}`, a `%` without two
  hex digits and a second `#` are percent-encoded (UTF-8) in the relationship
  target; anything else is kept, so `https://예시.한국/a b` opens.
- **Word's limits are kept.** List starts are clamped to 0..=32767, list levels
  to 9 (deeper lists stay at level 9, indents stop at two thirds of the text
  width), a `created` time that is not W3CDTF is left out (Word refuses the
  file otherwise).
- **No recursion on the model.** Blocks are walked with an explicit stack, so a
  Markdown line of ten thousand `>` cannot overflow a WASM stack.

## Gate

`make verify` (quick, no network, no LibreOffice; about 30 s cold on 4 vCPU):

- **roundtrip**: 1,000 seeded random documents in the three presets, both
  list number styles, with and without link addresses, lists 11 deep, touching
  tables and page breaks before tables, aligned paragraphs, run sizes and
  fonts, pictures (PNG, GIF, JPEG and non-pictures, sized and unsized), merged
  cells (overlapping and past the edge too) and cells holding blocks, nested
  tables three deep → parts → `check.rs` (content types,
  relationships, defined styles and numbering, table shape, schema child order
  of every property element written, URI targets, W3CDTF) finds nothing, and
  `readback.rs` (styles, numbering and relationships resolved as Word does)
  reads back exactly the outline `outline.rs` predicts from the model: kind,
  heading level, list level, number format and start, indent, page break, and
  every run's text, fonts, size, colour, shade, bold, italic, underline,
  strike, sup, sub and link; paragraph alignment; each cell's grid place and
  span, with its paragraphs and nested tables; each picture's printed size
  and relationship. 20,000 nested quotes and lists are written on a 256 KiB
  stack.
- **additions**: merged cells as `w:gridSpan` / `w:vMerge` read back at their
  grid places; touching nested tables in a cell; 21 nested tables written 16
  deep and the rest as text; a distributed paragraph, a 20.5 pt 바탕체 run,
  pictures deduplicated, sized from their pixels and scaled to the column.
  (LibreOffice 24.2 reads such a file with `rowspan`, `colspan`, the nested
  table, the 72 × 36 pt picture and the alignments; python-docx 1.2 sees the
  merged grid and the inline shape.)
- **escape**: every BMP scalar value and astral samples through runs (the
  32 characters XML 1.0 cannot carry dropped, everything else read back
  exactly); 3,000 documents with hostile strings (`]]>`, `<!--`, `&#0;`, lone
  controls, U+FFFE, random scalars) in title, headings, runs, links, code,
  cells, items, quotes, font names, author and time.
- **json**: 1,000 documents through JSON and back unchanged; 50,000 mutated
  inputs without a panic; nesting past 128 refused.
- **check**: 32 kinds of broken package each reported; malformed XML refused;
  3,000 damaged parts and 8,000 damaged ZIPs without a panic.
- **fixtures**: the demo document (`docxwrite demo`) in the three presets
  equals the XML recorded in `tests/data/expected/` byte for byte.
- **oracle** (when python-docx is installed): 200 random documents open in
  Python's `zipfile` (CRC), `lxml` and python-docx with the model's paragraph
  and table counts.

`make verify-full` adds, with LibreOffice 24.2 headless and python-docx 1.2:

- **office**: 2,000 random documents (fresh seed; generated in Python,
  independently of the Rust tests) and the demo in four looks are converted
  by LibreOffice to HTML and to text, and `research/docxwrite/oracle.py`
  compares them with its own reading of the model: heading levels and
  numbers, list depth (nesting of `ol` / `ul`) and kind, table rows, columns,
  header row and every cell's text, every other paragraph's text, page breaks;
  in the text export every list number and bullet as drawn (`1.`, `가.`, `①`,
  `ㄱ.`, starts, restarts per list). Every part also validates against the
  ECMA-376 transitional schema (`wml.xsd` and the extended-properties schema,
  fetched once and pinned by SHA-256 in `research/docxwrite/xsd.sha256`).
  Last run: 2,000 of 2,000 agree (2,282 headings, 11,994 list items of which
  1,487 at level 9, 2,175 tables with 13,472 cells, 1,575 page breaks).
- **fuzz**: 100,000 damaged parts with a random seed.

## Word 호환 확인 항목 (사람이 Word에서 열어 볼 것)

이 환경에는 Word가 없어서, 아래 항목은 사양(ECMA-376)과 스키마 검증, LibreOffice로
확인했다. `docxwrite demo --preset report demo.docx`로 만든 견본을 Word에서 열어
하나씩 확인하면 된다.

| # | 확인할 것 | 근거 |
|---|---|---|
| 1 | "읽을 수 없는 내용" 경고 없이 열린다 | 모든 부분이 wml.xsd 스키마 통과, 요소 순서 검사(`check.rs`), 관계·콘텐츠 형식 검사 |
| 2 | 호환 모드 표시가 없다 | `settings.xml`의 `compatibilityMode` 15 |
| 3 | 탐색 창과 [참조 → 목차]에 제목 1~6이 잡힌다 | 내장 스타일 `heading N` + `w:outlineLvl` |
| 4 | 스타일 갤러리에 "제목 1", "인용", "목록 단락", "간격 없음"이 한국어 이름으로 보인다 | 내장 스타일 이름 |
| 5 | 한글이 맑은 고딕으로 보이고 영문 글꼴로 바뀌지 않는다 | `w:eastAsia` 지정, `w:lang w:eastAsia="ko-KR"` |
| 6 | 보고서 양식에서 제목이 1. 가. 1) 가)로 번호 매겨지고, 제목을 옮기면 번호가 다시 매겨진다 | 제목 스타일에 연결된 다단계 목록 |
| 7 | 목록이 Word 목록이다: 항목 끝에서 Enter로 다음 번호, Tab으로 한 단계 아래 | `numbering.xml`, 목록마다 따로 번호 |
| 8 | 3부터 시작하는 목록이 3., 4.로 보인다 | 해당 수준의 `w:start` |
| 9 | 표 머리글 행이 굵고 음영이 있으며, 표가 다음 쪽으로 넘어가면 머리글이 반복된다 | `w:tblHeader` |
| 10 | 연속한 두 표가 하나로 합쳐지지 않는다 | 사이에 빈 문단 |
| 11 | 링크를 Ctrl+클릭하면 열리고, 글자 뒤에 (주소)가 있다; `#schedule` 링크는 문서 안 이동 | `w:hyperlink` + 외부 관계, `w:anchor` |
| 12 | 코드 블록이 고정폭 글꼴의 회색 상자 하나로 보인다 | `Code` 스타일의 테두리·음영(같은 테두리의 문단은 한 상자) |
| 13 | "붙임" 제목과 마지막 표가 새 쪽에서 시작하고 그 위에 빈 줄이 없다 | `w:pageBreakBefore` |
| 14 | [파일 → 정보]에 작성자가 비어 있다 | `core.xml`에 `dc:creator`를 쓰지 않음 |
| 15 | 공문 양식의 여백이 위 30, 왼쪽 20, 오른쪽·아래 15 mm다 | `w:pgMar` |

## Command line

```
docxwrite build [--preset basic|report|gongmun] [--arabic] [--no-link-urls] [--title T] MODEL.json OUT.docx
docxwrite batch [OPTIONS] DIR          every DIR/*.json to DIR/*.docx
docxwrite parts [OPTIONS] MODEL.json OUTDIR   the parts as files (order in OUTDIR/ORDER)
docxwrite demo [OPTIONS] OUT.docx      a sample with every feature
docxwrite outline FILE.docx            rule check and the body outline of a file this tool wrote
```

Exit status: 0 ok, 1 a rule check failed, 2 usage or I/O error.

## Limits

- No footnotes, headers / footers, comments or tracked changes, and no
  floating pictures or text boxes: the model has none. Pictures are inline;
  table column widths come from the text, not from the source document.
- `#name` links point at a bookmark; no bookmarks are generated for headings.
- `readback` and `outline FILE` read only what this writer writes (stored
  ZIP, its own styles); they are test tools, not a general `.docx` reader
  (that is `doctext`).
