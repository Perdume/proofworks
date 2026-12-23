# doccompare

What changed between two versions of a contract, a regulation or a press release, read from
Word (.docx), Hangul (.hwp, .hwpx), OpenDocument (.odt), PDF or text files, or from pasted text,
in any mix. A CLI and an offline single-file web app (안올림 · 문서 비교) built from the same Rust
code. A product bundle of workspace crates only: [`wdiff`](../wdiff) (word- and character-level
Korean comparison with amount, date, period, ratio and clause classes), [`doctext`](../doctext)
(body of .docx, .hwpx, .odt: headings, list numbers, tables, notes, tracked changes),
[`hwp5read`](../hwp5read) (Hangul's binary .hwp), [`pdfpages`](../pdfpages) (PDF objects and
pages) with [`pdftext`](../pdftext) (PDF text, lines and ruled tables), [`zipkit`](../zipkit) (the
packages) and [`hanenc`](../hanenc) (text file encodings).

## 사용법

계약서·규정·보도자료의 수정본을 받았을 때 [`apps/doccompare/dist/doccompare.html`](../../apps/doccompare/dist/doccompare.html)을
내려받아 더블클릭하고, 옛 판과 새 판 파일을 끌어다 놓는다(두 파일을 한꺼번에 놓으면 먼저 만든 파일이 옛 판). 워드와
한글, PDF처럼 형식이 달라도 되고(PDF는 글자로 된 PDF만, 스캔한 PDF는 글자가 없어 안내 후 뺀다), 웹 페이지의 글은
복사해 붙여넣기 칸에 넣는다. 인터넷이 없어도 되고 파일은 그 컴퓨터 밖으로 나가지 않는다.

화면 맨 위에 "바뀐 곳 16곳, 그중 꼭 확인할 곳 12곳"처럼 결론이 나오고, 금액·날짜·기간·비율·조항 번호가 바뀐 곳은
`9,400,000원 → 9,900,000원`처럼 따로 모아 보여 준다. 아래에는 바뀐 곳 목록과 문서가 나란히(옛 판 | 새 판) 또는
한 줄로 나오고, **다음**(또는 `n`, `j`)을 누르면 바뀐 곳을 차례로 짚는다. 위치는 "제5조(대금 지급) · 표 1 · 2행 3열"처럼
조항과 표 칸으로 알려 준다. 다른 자리로 옮긴 문단은 지우고 새로 쓴 것이 아니라 "이동"으로 나온다.

설정: 띄어쓰기만 다른 곳 빼기(기본), 숫자 표기만 다른 곳 빼기(`1,000,000` = `1000000`), 줄바꿈 차이 무시(PDF나 웹에서
복사해 붙여넣은 글), 옮긴 문단 찾기, 변경 추적이 남은 문서는 모두 수락한 판 또는 모두 거부한 판으로 읽기.

**보고서 받기**는 인쇄용 HTML 한 파일(외부 주소 0개, A4 인쇄)을, **바뀐 곳 목록 받기**는 엑셀에서 열리는 CSV를 준다.

명령줄:

```sh
doccompare 계약서_1차.docx 계약서_수정.hwp         # 바뀐 곳 한 줄씩 (종료 코드 0 같음, 1 바뀜, 2 못 읽음)
doccompare --key-terms 옛.hwpx 새.docx              # 금액·날짜·기간·비율·조항만
doccompare report 옛.docx 새.docx -o 보고서.html    # 인쇄용 보고서
doccompare csv 옛.docx 새.docx -o 바뀐곳.csv        # 엑셀용 목록 (UTF-8 BOM)
doccompare text 계약서.hwp                          # 비교하는 글: 문단·칸마다 한 줄, 위치와 함께
```

`--exact`(띄어쓰기도), `--numbers`(숫자 표기 무시), `--ignore-line-breaks`, `--reject`(변경 추적 거부), `--no-moves`,
`--json`(화면이 받는 것과 같은 JSON, CLI.md 형식).

## What it reads

| input | how |
|---|---|
| `.docx`, `.hwpx`, `.odt` | unzipped with zipkit, read by doctext: list labels as the reader sees them (`제1조`, `1.`, `가.`), heading levels, tables as cells, footnotes and endnotes after the paragraph that cites them, headers and footers once at the end, tracked changes accepted or rejected (counted), hidden text compared and counted |
| `.hwp` (HWP 5.0) | hwp5read: the same block model; a password, distribution (배포용) or DRM document is refused with hwp5read's reason; what it leaves out (equations, OLE objects, old Hangul kept as private-use characters) is shown as a note |
| `.txt`, pasted text | hanenc: UTF-8, UTF-16 (BOM or not), CP949; a line is a paragraph, tab-separated lines are table rows (what Word and Hangul put on the clipboard for a table); with `--ignore-line-breaks` paragraphs end at blank lines |
| `.pdf` | pdfpages reads the file (cross-reference tables and streams, object streams, filters, inherited page entries) and `src/page.rs` hands each page to pdftext as plain data (content, fonts with their encodings, CMaps and widths, form XObjects, images, graphics states). From pdftext's lines it rebuilds paragraphs: a line joins the one above when the first thing that could start it would not have fit there (a word; where the producer breaks lines between any two syllables, as LibreOffice does for Korean, one syllable with its closing marks, after the space the line broke at), at the same size, within the document's line pitch, not indented and not a new item (`1.` `가.` `①` `제N조`); over a page break a paragraph goes on unless the page ended with a full stop. Tables drawn with ruling lines become cells, read again from the glyphs on pdftext's grid; a table cut by a page break is one table again (a repeated header row left out, a row cut in two joined). Running headers, footers and page numbers (the same text at the top or bottom of most pages, `- 3 -`, `3 / 12`) are left out and counted; compared with a PDF, a .docx/.hwpx/.odt/.hwp is compared without its own header and footer (said in a note). Spaces pdftext put where a word processor only left a small gap between hangul and digits (`2026 년`, `제 1조`) are taken out against the document's own word space; where the producer draws the space a line broke at, a line that broke without one broke inside a word (`기간` + `을`). Pages that are pictures (scans, bare or with a line a scanner program or a fax put on them) and pages that do not decode to their end are counted and said; a file of only such pages, a locked PDF and a broken one are refused with their reason; characters with no Unicode are counted, never made up. Footnotes stay where the page has them (at its foot), not after the paragraph that cites them |
| refused, with what to do | scanned PDF (its pages are pictures, a stamped line on them or not), locked PDF, HWP 3.0, old .doc, encrypted OOXML, spreadsheets, presentations, RTF, pictures, other ZIP files, binary files, broken packages |

The format is found from the bytes, not the name.

## How it compares

Every paragraph, heading, table cell and note becomes a unit of one text, separated by line
breaks; each unit keeps its place (paragraph number, article `제N조(…)` or heading, `표 t · r행
c열`). `wdiff` compares the two texts (paragraph alignment, then words, then characters) and
classes each change; doccompare then

- slides a pure insertion or deletion to the start of a line when the same text is on both
  sides of it (`.⏎새 문단` becomes `새 문단.⏎`), so a whole new paragraph is shown as one;
- lists a moved paragraph once, where it arrived, with where it came from;
- names the place of each change from the units it touches, and keeps a short context around it.

The side-by-side view aligns the two versions at every change and at every unchanged unit
between changes; runs of unchanged paragraphs far from a change fold into "같은 문단 N개".

## Gates

`make verify` (about 40 s on 4 vCPU):

- **fixtures**: one contract in two versions as .txt (UTF-8, CP949 CRLF), .docx (python-docx,
  LibreOffice, automatic article numbers `제%1조`), .hwpx (python-hwpx), .odt (LibreOffice), .hwp
  (hwp5read's writer), .pdf (LibreOffice's export of the .docx, and of the new version on A5
  pages with a header and page numbers, so paragraphs break over pages) and with
  tracked changes (hand-built Word XML with w:ins/w:del/w:moveFrom/w:moveTo, LibreOffice,
  python-hwpx): all 7 × 10 = 70 old × new pairs give the same 16 changes in
  the same places (`tests/data/expected.tsv`), the same version in any two formats compares equal,
  and the rejected readings equal the old version;
- **properties**: 600 random contracts with random edits, written in five formats: every format
  pair gives the changes of text vs text; views, report and CSV hold together;
- **refusals** (16 kinds of file, scanned, locked, blank and broken PDFs among them, with their
  reason and side; two scans that share a scanner's mark are not the same contract, and a PDF
  with a scanned or a damaged page reads the other and says so), **damage** (6,000
  mutated files, PDFs and packages, no panic), **speed** (about 100 pages read and compared in under
  0.1 s, a PDF whose forms name the dictionary of all of them in 1 ms);
- **app**: `dist/` is fresh and under 1.5 MB, and the WASM and glue inside `dist/doccompare.html`
  run in Node and give the CLI's JSON, report bytes and CSV bytes for every fixture pair and option.

`make verify-full` adds the oracle (`research/doccompare/oracle.py`: the text read from every
fixture and from 80 random documents against LibreOffice's text export and python-hwpx's
TextExtractor; LibreOffice's PDF of each, on A4 and on A5 pages with a header and page numbers
where paragraphs, tables and table rows break over pages, reads as its .docx; 40 random
contracts in two versions give the same changes across about 19 format pairs, LibreOffice's own
text and PDFs included; checked on five sets of 40 with `DOCCOMPARE_ORACLE_SEED`) and the end-to-end test in Chromium (both editions:
drop, list, next change, views, options, report and CSV downloads equal to the CLI's bytes, paste,
a PDF of the new version, scanned PDF refusal, example; 0 network requests, 0 console errors).

## License

MIT OR Apache-2.0.
