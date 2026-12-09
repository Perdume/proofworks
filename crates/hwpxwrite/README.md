# hwpxwrite

Writes Hangul word processor documents (`.hwpx`, OWPML / KS X 6101) from a
small document model, with zero dependencies: `no_std` + `alloc`,
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`.

It is the HWPX engine of the Anollim tool "AI 답변 → 한글·워드 문서" (`aidoc`,
R3-07): Markdown parsed by `mdparse` becomes a document model, this crate turns
it into the parts of an HWPX package, and the bundle packs them with `zipkit`.

| model | in Hangul |
|---|---|
| `Heading { level: 1..=6 }` | paragraph styles **개요 1 .. 개요 6** (outline level 1..6): shows in the outline pane and in a generated table of contents. `Options::report()` / `gongmun()` number them through Hangul's outline numbering `1.` `가.` `1)` `가)` `(1)` `(가)`; a numbered heading's level is its depth among the open headings (`###` `###` `####` `##` → levels 1 1 2 1), so an answer that starts at `###` reads `1.`, not `1)` under an invisible `1.` |
| `Paragraph` | style **본문** (no indent), justified |
| runs: bold, italic, underline, strike, super/subscript | character shapes (`hh:bold`, `hh:italic`, underline `BOTTOM`, strikeout `SOLID`, `hh:supscript` / `hh:subscript`) |
| inline `code` | code font (Courier New / 함초롬돋움) on a light shade |
| `link` | a Hangul hyperlink field (`hp:fieldBegin type="HYPERLINK"`, web, `mailto:` or `#bookmark`), blue and underlined, followed by ` (address)` unless `link_urls` is off |
| `List { ordered }` | Hangul paragraph numbering (`hh:heading type="NUMBER"`), one numbering definition per list so numbers restart per list, start number kept; depth 0..9 as `1.` `가.` `1)` `가)` `(1)` `(가)` `①` `㉮` (or `1.` everywhere with `ListNumbers::Arabic`) |
| `List { ordered: false }` | Hangul bullets (`hh:bullets`): `●` `○` `■` `□` `◆` `◇` by depth; task items `☑` / `☐` |
| later blocks of an item | indented to the item's text, no mark |
| `Table` | `hp:tbl` that flows across pages (not "treat as character"), header row bold on a gray fill and repeated on each page, column alignment per cell paragraph, widths from the cell text |
| `Quote` | style **인용**, indented 20 pt per level with a gray bar on the left |
| `Code` | style **코드**, one paragraph per line, monospace, tabs to 4 columns, on a shaded box (connected paragraph borders) |
| `Rule` | an empty paragraph with a bottom border |
| `PageBreak` | `pageBreak="1"` on the next paragraph |
| `Inline::Break`, `\n` | `hp:lineBreak` |

For converters from other formats (`hwpconv`: 한글 .hwp → .hwpx) the model also
has (the same types and JSON as `docxwrite`):

| model | in Hangul |
|---|---|
| `Block::Aligned` (left, center, right, justify, distribute) | the paragraph shape's `hh:align` `LEFT` `CENTER` `RIGHT` `JUSTIFY` `DISTRIBUTE` (왼쪽 / 가운데 / 오른쪽 / 양쪽 / 배분) |
| run size and font (`Style::size` in hundredths of a point = HWPUNIT, `Style::font`) | the character shape's `height` (1..4096 pt) and a font face of its own in every script |
| merged cells (`Table::spans`: top-left cell, rows, columns) | one `hp:tc` with `hp:cellSpan colSpan rowSpan`, the places it covers left out (as Hangul writes them) |
| cells holding blocks (`Table::cells`: paragraphs, aligned paragraphs, lists, pictures, nested tables) | the blocks inside the cell's `hp:subList`; tables nested more than 16 deep are written as text, one paragraph per row |
| `Block::Image` (PNG, JPEG, GIF, BMP, EMF or WMF bytes, size in hundredths of a point) | `BinData/image<n>.<ext>` (stored, identical pictures share one, manifest item `image<n>` with `isEmbeded="1"`), an `hp:pic` treated as a character in its own paragraph, the description as `hp:shapeComment`; no size → its pixel size at 96 dpi; wider than the column → scaled down to it; other data → its description as text (or `[그림]`) |

The `hp:pic` element order and attributes follow pictures in public documents
written by Hangul. None of these change what the writer makes for a document
without them (the recorded fixtures are byte for byte the same).

## Use

```rust
use hwpxwrite::{write, Doc, Block, Inline, Options};

let doc = Doc { title: "보고서".into(), blocks: vec![Block::heading(1, "제목"), Block::para("본문")] };
let parts = write(&doc, &Options::report());          // Vec<Part { name, data, compress }>
assert!(hwpxwrite::check::check(&parts).is_empty());  // package rules, see below
let file: Vec<u8> = hwpxwrite::zip::stored_zip(&parts); // or pack with zipkit
```

### Packing (for the bundle)

`write` returns the parts **in the order to put them in the ZIP**. The rules:

1. `mimetype` is the **first** entry, **stored** (method 0), content exactly
   `application/hwp+zip`, no extra field (`Part::compress == false`).
2. Every other part may be deflated (`Part::compress == true`), except the
   pictures `BinData/…`, which Hangul stores as they are; names are ASCII.
3. Order as Hangul writes it: `mimetype`, `version.xml`, `Contents/header.xml`,
   the pictures `BinData/image<n>.<ext>` (if any),
   `Contents/section0.xml`, `Preview/PrvText.txt`, `settings.xml`,
   `META-INF/container.rdf`, `Contents/content.hpf`, `META-INF/container.xml`,
   `META-INF/manifest.xml`.

With zipkit:

```rust
use zipkit::write::{Writer, FileOptions, Method};
let mut w = Writer::new();
for p in hwpxwrite::write(&doc, &opts) {
    let method = if p.compress { Method::Deflate(6) } else { Method::Stored };
    w.add_file(p.name.as_bytes(), &p.data, &FileOptions { method, ..FileOptions::default() })?;
}
let hwpx = w.finish(b"");
```

`zip::stored_zip` (all entries stored, used by the CLI and tests) is a valid
HWPX too; it is just larger.

### Options and presets

| preset | body | headings | paper | heading numbers |
|---|---|---|---|---|
| `Options::basic()` (default) | 함초롬바탕 10 pt, line spacing 160 % | 함초롬돋움 bold 16/14/13/12/11/10 pt | A4, Hangul's margins (left/right 30 mm, top 20 + header 15 mm, bottom 15 + footer 15 mm) | none |
| `Options::report()` | 함초롬바탕 11 pt | 함초롬돋움 | as basic | `1.` `가.` `1)` ... |
| `Options::gongmun()` | 휴먼명조 15 pt | HY헤드라인M | A4, top 30 mm, left 20 mm, right 15 mm, bottom 15 mm (행정업무의 운영 및 혁신에 관한 규정 시행규칙 제2조) | `1.` `가.` `1)` `가)` `(1)` `(가)` `①` `㉮` (the official order) |

Fonts, sizes, line spacing, paper, list number style, `link_urls`, and the
metadata `creator` / `created` (empty by default: nothing personal or
time-dependent is written, so output is byte-for-byte reproducible) are fields of
`Options`. Font names are written as given; Hangul substitutes a font that is not
installed.

## Why the XML looks the way it does

Hangul is not available here, so every choice is copied from a document Hangul
saved or from what python-hwpx 7.3.1 (PyPI, Apache-2.0; its notes record checks in
Hangul 2024 for Windows and Hangul for Mac) found Hangul to require:

- the part skeleton, namespaces, `secPr`, the 23 built-in styles in Hangul's
  order, border fill, character and paragraph shape layout: from the
  `Skeleton.hwpx` python-hwpx ships, captured from Hangul 2024
  (`appVersion 13, 0, 0, 1408`); `version.xml` is that file's, typo
  `tagetApplication` included (python-hwpx measured it in 47 of 47 Hangul files);
- **Hangul finds header definitions by place, not by `id`**: every list is
  written with `id` = position (`check` enforces it);
- paragraph margins sit in `hp:switch`: Hangul reads the `HwpUnitChar` case
  (actual HWPUNIT), the default branch keeps the doubled legacy values, as
  Hangul writes them;
- no `hp:linesegarray` layout caches: Hangul lays out on opening (a stale cache
  makes it draw text over itself or skip line breaks);
- hyperlink fields in Hangul's own form: `Command` with `: ? ; #` escaped and the
  `;1;0;0;` kind tail, `Path`, `Category`; `\` and `|` in addresses are
  percent-encoded because Hangul uses them as escape and tool-tip separator;
- tables flow (`treatAsChar="0"`, `pageBreak="CELL"`): a table treated as a
  character never splits across pages and Hangul cuts what does not fit;
- one numbering definition per numbered list: Hangul counts per definition, so
  numbers restart per list; every definition carries all 10 levels;
- body paragraphs use **본문**, not 바탕글: Hangul's table of contents collects
  by style.

## Gate

`make verify.hwpxwrite` (about 40 s on 4 vCPU from a cold build):

- **roundtrip**: 1,000 seeded random documents (three presets, both list styles,
  links with and without the address; nested lists and quotes, tables of
  ragged rows, headings of out-of-range levels, empty items, page breaks
  anywhere; aligned paragraphs, run sizes and fonts, pictures (PNG, GIF, JPEG
  and non-pictures, sized and unsized), merged cells (overlapping and past the
  edge too) and cells holding blocks, nested tables three deep) → parts →
  `check` (package rules, pictures in the manifest and in a picture format,
  every grid place covered by exactly one cell) holds, and the body read back
  from the XML alone (`readback`: styles by name, marks from the paragraph
  shape's numbering or bullet, looks from the header's character shapes, links
  from fields, alignment from the paragraph shape, cells placed on the grid by
  `cellAddr` and `cellSpan`, pictures by `hp:sz` and their manifest item)
  equals the outline the model predicts (`outline`), run by run.
- **additions**: merged cells written once with `cellSpan` and read back at
  their grid places; touching nested tables in a cell; 21 nested tables
  written 16 deep and the rest as text; a distributed paragraph, a 20.5 pt
  바탕체 run, pictures deduplicated into `BinData`, sized from their pixels
  and scaled to the column, a non-picture as text.
- **escape**: every BMP code point and astral samples through runs; 3,000
  hostile strings (C0 controls, U+FFFE/FFFF, `]]>`, quotes, `&`, emoji) in the
  title, headings, runs, link addresses, code, cells and font names: always
  well-formed, read back exactly minus the characters XML 1.0 cannot carry.
- **json**: 1,000 documents → JSON → the same document; 50,000 mutated inputs
  without a panic, every accepted one writes a valid package.
- **check**: each of 19 kinds of broken package is reported; the XML reader
  refuses non-XML and survives 20,000 damaged parts.
- **fixtures**: `tests/data/demo-{basic,report,gongmun}.hwpx` byte-identical to
  the writer's output.
- **oracle** (when python-hwpx 7.3.1 is installed): 100 random documents through
  the oracle below, and the committed demo files read exactly as recorded in
  `tests/data/*.oracle.txt`.

`make verify-full` adds the oracle on **1,000** random documents (installs
python-hwpx 7.3.1 into `/tmp/hwpxwrite-venv` when missing). The generator and
the expected reading are written again, independently, in Python
(`research/hwpxwrite/oracle.py`); per document:

- ZIP: `mimetype` first, stored, no extra field; entries in Hangul's order;
- python-hwpx `validate_package`, the OWPML schema validator (reference schemas
  and the full KS X 6101 schema), `validate_editor_open_safety` (reopens) and
  `check_id_integrity`: **no issue at all**, warnings included;
- python-hwpx's reading equals the model: every body paragraph's style, outline
  level, numbering (which list, start) or bullet and level, page break, text and
  hyperlinks; every table's size, header row, cell text, header flag and
  alignment; and the look of every body character (bold, italic, underline,
  strike, super/subscript, font, size, colour).

Measured: 1,000 / 1,000 documents (12,453 paragraphs, 2,139 tables, 4,053 list
items, 800 links, 126,483 body characters), python-hwpx 51 s. The oracle is
sensitive: an attribute value outside the schema, an unknown element, a
dangling `charPrIDRef`, or `mimetype` not first each fail it.

Round trip through `doctext` (R3-02) is the `aidoc` bundle's gate: an engine
may not depend on another workspace crate.

## 한글에서 열어 보기 (사람이 확인할 항목)

이 환경에는 한컴 한글이 없어서, 아래는 사람이 한글(2018 이후, Windows 또는 Mac)에서
`tests/data/demo-basic.hwpx`, `demo-report.hwpx`, `demo-gongmun.hwpx`를 열어 확인할 항목이다.
`cargo run -p hwpxwrite --release -- demo 견본.hwpx`로 새로 만들 수도 있다.

1. [ ] 세 파일이 경고나 "손상된 파일" 안내 없이 열린다.
2. [ ] 제목이 개요 1·2·3 스타일로 잡히고(서식 → 스타일 목록), 개요 보기·차례 만들기에 나온다.
       `report`·`gongmun`에서는 제목 앞에 `1.` `가.` `1)` 번호가 붙고 `basic`에는 없다.
3. [ ] 본문의 굵게·기울임·밑줄·취소선·위첨자(m²)·아래첨자(H₂O)·고정폭 `hwpxwrite`가 보이는 대로다.
4. [ ] "교육청 누리집"과 "메일"이 파란 밑줄 하이퍼링크로, 누르면 주소가 열리고, 뒤에 (주소)가 붙어 있다.
5. [ ] 번호 목록이 `1. 2. 3.`, 안쪽 목록이 `가. 나.`, 그 안이 `1) 2)`로 매겨지고, 붙임의 목록은 `3.`부터 시작한다.
       항목 안의 둘째 문단은 번호 없이 들여 쓰여 있다.
6. [ ] 글머리표가 `●`, 안쪽은 `○`, 할 일 목록은 `☑` / `☐`이다.
7. [ ] 표: 테두리, 첫 줄 회색 바탕·굵게, 열 정렬(왼쪽·가운데·오른쪽), 셀 안 줄 바꿈("이어달리기 / (학년 대항)").
       행을 늘려 쪽을 넘기면 다음 쪽에서 제목 줄이 반복된다.
8. [ ] 인용 문단이 들여 쓰이고 왼쪽에 회색 세로줄이 있다(스타일 이름 "인용").
9. [ ] 코드 블록이 회색 상자 하나 안에 고정폭으로, 들여쓰기(탭 → 공백 4칸)와 빈 줄이 그대로다(스타일 "코드").
10. [ ] 가로줄이 보이고, "붙임"이 새 쪽에서 시작한다.
11. [ ] `gongmun`: 쪽 여백이 위 30 mm, 왼쪽 20 mm, 오른쪽 15 mm, 아래 15 mm(편집 용지 → 위쪽 20 + 머리말 10, 아래쪽 10 + 꼬리말 5),
        본문 휴먼명조 15 pt.
12. [ ] 다른 이름으로 저장(.hwpx, .hwp) 후 다시 열어도 그대로다.

결과(특히 실패한 번호와 화면)를 알려 주면 해당 XML을 고친다.

## Command line

```
hwpxwrite build [--preset basic|report|gongmun] [--arabic] [--no-link-urls] [--title T] MODEL.json OUT.hwpx
hwpxwrite batch [OPTIONS] DIR            every DIR/*.json to DIR/*.hwpx
hwpxwrite parts [OPTIONS] MODEL.json OUTDIR   parts as files + OUTDIR/ORDER (stored / deflate)
hwpxwrite demo [OPTIONS] OUT.hwpx        the sample document
hwpxwrite outline FILE.hwpx              package rule check + body outline (files this tool wrote)
```

The JSON model is documented in `src/json.rs` (`tests/data/demo.json` is the
sample). `json::to_json` writes it.

The binary follows the repository's [command-line rules](../../CLI.md):
`-h`/`--help` and `-V`/`--version` anywhere, `--` before a path that starts
with `--`, errors on stderr as `hwpxwrite: ...`. Exit status 0 ok, 1 the model
is not valid JSON or a package fails the rule check (`outline`), 2 usage or
I/O error.

## Limits

One section; no footnotes, headers/footers or page numbers, no floating
pictures or text boxes (pictures are treated as characters); table column
widths come from the text, not from the source document; no preview image (`Preview/PrvImage.png` is optional); the preview text
is the first 1 KB of the body. Nesting deeper than half the text width stops
indenting; list depth stops at 10 (Hangul's levels).
