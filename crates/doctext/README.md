# doctext

Body text **with its structure** from word-processor files: Word `.docx`,
Hangul `.hwpx`, OpenDocument `.odt` and `.txt`. Paragraphs carry their heading
level and the list number or bullet a reader sees (`제1조`, `1.`, `가.`, `1)`,
`①`, `•`), tables come as rows of cells, footnotes and endnotes as notes after
the paragraph that cites them, headers and footers apart from the body, tracked
changes in the accepted reading, the rejected reading, or both with marks, and
hidden text marked.

It is the reading engine for comparing documents (`doccompare`) and for turning
a document into text an AI or a person can work with (`aidoc`): two versions of
a contract or a 공문 compare by paragraph and by numbered clause, not by page.

No dependencies: `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`. The crate does not unzip; the caller hands it a map of
part names to bytes from any ZIP reader. XML is read by the crate's own parser.

## Use

```rust
use doctext::{extract, extract_with, plain, Block, Kind, Options, Parts, Revisions};

let mut parts = Parts::new();
for (name, bytes) in &unzipped {            // e.g. from zipkit, or a browser's DecompressionStream
    parts.insert(name, bytes);              // "word/document.xml", "/Contents/section0.xml", ...
}
let kind = doctext::detect(&parts).unwrap(); // Docx, Hwpx, Odt (from the part names) or Txt
let doc = extract(&parts, kind)?;            // accepted reading, hidden text kept and marked
print!("{}", plain(&doc));                   // one line per paragraph, as below

let both = extract_with(&parts, kind, &Options { revisions: Revisions::Show, ..Options::default() })?;
for b in &both.blocks {
    if let Block::Para(p) = b {
        for m in &p.marks { /* m.kind: Inserted | Deleted | Hidden | NoteRef, byte range m.start..m.end */ }
    }
}
```

The model:

| type | fields |
|---|---|
| `Doc` | `blocks`, `has_revisions` (the file has tracked changes), `has_hidden` |
| `Block::Para(Para)` | `style_level` (1..=9 heading, 0 body), `list_level` (1..=10 list depth, 0 none), `list_label` (`"1.1."`, `"가."`, `"•"`, `""`), `text`, `marks` |
| `Block::Table(Table)` | `rows: Vec<Vec<String>>`; merged cells keep the grid (text in the first cell, `""` in the covered ones); a cell's paragraphs are joined with `\n`, its list labels kept, a nested table's rows become tab-separated lines |
| `Block::Note(Note)` | `kind` (`Footnote`, `Endnote`, `Header`, `Footer`), `label` (`"1"`, `"i"`, `"*"`, `"①"`; for headers and footers `""`, `"first"`, `"even"`, `"odd"`), `blocks` |
| `Mark` | `start..end` byte range in `text`, `kind`: `Inserted` / `Deleted` (only in `Revisions::Show`), `Hidden`, `NoteRef` (the citation `1` in the text) |

`Options`: `revisions` (`Accept` default, `Reject`, `Show`), `hidden` (`Keep`
default, marked; `Drop`), `notes` (footnotes and endnotes, default on; the
citation stays in the text), `headers` (default on). Notes follow the block
that cites them (after the whole table for a note in a cell); text boxes follow
their anchoring paragraph; headers and footers come at the start of their
section.

`plain(&doc)`:

```
[머리말] 2026년 업무 계획
제1조 목적
이 계획은 업무 절차를 정한다.1
1. 첫째 항목
가. 세부 항목
구분	담당	기한
접수	민원팀	3일
[각주 1] 「행정업무규정」 제2조
```

`json::to_json(&doc)` gives the same model as JSON, with mark offsets in UTF-16
code units (JavaScript string indexes).

## What each format gives

| | Word `.docx` | Hangul `.hwpx` | OpenDocument `.odt` |
|---|---|---|---|
| parts | main part found through `_rels/.rels`; styles, numbering, footnotes, endnotes, settings, headers and footers through the part's relationships; transitional and strict namespaces; UTF-8 or UTF-16 | `Contents/content.hpf` spine (or `Contents/section*.xml` in order), `Contents/header.xml` | `content.xml`, `styles.xml` |
| headings | `w:outlineLvl` on the paragraph or its style chain, or a style named `heading N` | paragraph shape heading `OUTLINE` (level + 1) through `paraPrIDRef` or the style | `text:h` with `text:outline-level` |
| list labels | `numbering.xml`: `abstractNum`/`num`, `lvlOverride`/`startOverride`, `%N` templates, `isLgl`, number formats decimal, zero-padded, full-width, roman, letters, `ganada`, `chosung`, Korean digital, counting and legal, CJK ideographs, circled, ordinal; numbering from paragraph styles; Symbol and Wingdings bullets mapped to Unicode | `hh:numbering` `paraHead` `^N` templates (outline numbering of the section, `NUMBER` paragraphs), `hh:bullet` characters | outline style and list styles: `num-format` (`1 a A i I 가`…), prefix, suffix, `display-levels`, `start-value`, `loext:num-list-format`; `continue-numbering`, `continue-list`, list headers |
| counters | per abstract numbering; a level never used before a deeper one counts as its start value (`1.1.` then `2.`), as Word and LibreOffice show | per numbering, per section chain | per list, shared by continued lists |
| tables | `gridSpan`, `gridBefore`/`gridAfter`, `vMerge`, rows through `sdt`, inserted and deleted rows | `cellAddr` grid, `cellSpan` | `number-rows-repeated`, `number-columns-repeated`, covered cells, header rows and row groups |
| tracked changes | `w:ins`, `w:del`, `moveFrom`/`moveTo`, deleted and inserted paragraph marks (paragraphs join in the accepted or rejected reading) | `insertBegin`/`End`, `deleteBegin`/`End` | `text:tracked-changes` regions inside and across paragraphs: an insertion still open at a paragraph's end joins it to the next one when rejected; restored deleted paragraphs are paragraphs again |
| hidden | `w:vanish` direct, through character and paragraph styles and the document defaults | (not marked: OWPML hides by character shape, not read) | `text:display="none"` styles with parents, `text:hidden-text` |
| also | fields (result text, not the code), `fldSimple`, content controls, `mc:AlternateContent`, text boxes, `w:sym`, math text, ruby base, soft and non-breaking hyphens | text boxes (`drawText`), tab, line break, non-breaking and fixed-width spaces | text boxes in frames, sections and indexes, ruby base, `text:s`/`tab`/`line-break` with whitespace collapsed |

Old binary files are recognised and refused with what to do, from the first
bytes (`sniff`): `.hwp` 5 and 3 (`옛 한글 파일(.hwp)이에요. 한글에서 [파일 → 다른
이름으로 저장]으로 파일 형식을 HWPX(*.hwpx)로 골라 저장한 뒤 다시 넣어 주세요.`),
`.doc`, password-protected Office files, other compound files, RTF, PDF and
single-file XML. (The workspace's [`hwp5read`](../hwp5read) reads `.hwp` 5
files into the same paragraph, table and note model; a bundle can send a file
that `sniff` calls `Hwp5` there instead of refusing it.)

## Gate

`make verify` (about 25 s on 4 vCPU from a cold build, no network, no
LibreOffice) and `make verify-full`; the Makefile header lists every step.
The expectations do not come from doctext:

- **LibreOffice oracle** (`research/doctext/oracle.py`): a random document
  model (headings 1–3 with outline numbering `I.`/`1.1.`/`가.`, paragraphs with
  tabs, line breaks, footnotes, endnotes, hidden text, insertions and
  deletions inside paragraphs and across them (inserted, deleted and joined
  paragraphs before body text or headings), empty paragraphs, lists three deep
  in numbered and bullet styles, tables with merged cells, headers and footers)
  is written once as flat ODF, saved by LibreOffice headless as `.docx` and
  `.odt`, and read back. Each file in each of the three readings must equal
  what the model says a reader sees (computed in Python without doctext), its
  text must equal LibreOffice's own text export of that file, and every body
  paragraph's text and outline level must equal what LibreOffice itself holds
  after **Accept All** and **Reject All** (run through UNO,
  `research/doctext/lo_revisions.py`). **500 documents, 3,000 extractions, 1,000
  text comparisons and 800 accept/reject comparisons: 0 differences.**
- **python-hwpx oracle** (`research/doctext/hwpx_oracle.py`): random HWPX files
  written by python-hwpx 7.3 (headings with outline numbers, tabs, line breaks,
  footnotes, endnotes, insertions and deletions, merged cells, headers and
  footers) against the model and python-hwpx's own text. **300 + 200
  documents, 2,000 checks: 0 differences.**
- **hand-written fixtures** (`research/doctext/hand.py`): Word numbering edge
  cases (style-linked `제%1조`, `isLgl`, `startOverride`, Symbol bullets), a
  strict-namespace UTF-16 package with entities and CDATA, fields, content
  controls, text boxes, deleted paragraph marks, inserted rows, nested tables,
  hidden text through styles; HWPX numbering and bullets, circled footnote
  numbers, a second section; ODT outline and list numbering, continued lists,
  start values, hidden paragraphs, block deletions, repeated cells, frames and
  page headers; one contract as DOCX and as ODT (written the way LibreOffice
  saves it) with an inserted, a deleted and a moved paragraph, a deleted
  paragraph mark and an insertion running from inside a paragraph to the next
  heading. LibreOffice's text export, and its own Accept All / Reject All, were
  checked against them.
- `tests/`: the 43 recorded readings of 15 fixtures; 360 option sets over them
  with consistent marks and readings; 4,000 damaged packages per run with
  integer overflow checks on (180,000 more in development, no panic, slowest
  11 ms); 160 nested tables, 500 nested spans and 250 nested lists on a
  256 KiB stack; self-citing footnotes and style cycles; repeat counts of four
  billion capped at 2^20 cells; the CLI.

A 19 MB `document.xml` (60,000 paragraphs, 1,200 tables) reads in 0.16 s with
a 105 MB peak.

## Command line

```
doctext report/                        # an unpacked package: unzip report.docx -d report
doctext --json --revisions show a/ b/  # JSON Lines, both sides of tracked changes marked
doctext --sniff 보고서.hwp              # what a file is, and why it cannot be read
doctext memo.txt
```

Options: `--json`, `--kind docx|hwpx|odt|txt`, `--revisions accept|reject|show`,
`--drop-hidden`, `--no-notes`, `--no-headers`, `--sniff`. Exit status 0 every
input read, 1 an input could not be read (old `.hwp`/`.doc`, a packed ZIP,
broken XML), 2 usage or I/O error. A `.docx` given as a file is not unpacked:
the engine takes parts, so the CLI takes a directory (the bundles unzip).

## Limits

- XML: nesting deeper than 512, more than 1,024 attributes on an element,
  parts over 256 MiB, DOCTYPE entity declarations (not expanded, a reference
  to one is an error), and duplicate attributes are refused. An undeclared
  namespace prefix is read as an unknown namespace, as office programs do.
- Walkers stop descending 64 levels deep (nested tables, notes in notes, text
  boxes in text boxes); tables are capped at 2^20 cells after spans and repeats
  are spelled out.
- Number formats beyond the common ones (`hebrew`, `thaiNumbers`, …) fall back
  to decimal; `ganada`/`chosung` cycle after 14 letters.
- HWPX hidden text, Word `w:altChunk` and embedded objects' own text, comments,
  and field codes are not read. Page and column breaks are not kept.
- Labels of a list item whose number Word computes from a level that never
  appears before it follow LibreOffice's reading (an unused level counts as its
  start value).
- When a reading removes a paragraph mark, the joined paragraph keeps the first
  paragraph's look (heading level, list label) if some of its text stays, and
  the next one's look otherwise, as LibreOffice Writer does. A deleted
  paragraph restored in an `.odt` keeps the look stored with it (as the `.docx`
  of the same document has it); LibreOffice restores one in front of a heading
  with the heading's look.
- In `w:t` without `xml:space="preserve"`, white space at both ends is dropped,
  as Word and LibreOffice do.
