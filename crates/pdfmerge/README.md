# pdfmerge

Merge, split, reorder and turn PDF pages without uploading them anywhere. A CLI and an offline
single-file web app (안올림 · PDF 합치기·나누기) built from the same Rust code. Depends on one
workspace crate, [`zipkit`](../zipkit) (inflate for compressed cross-reference data, the ZIP
writer for split results), and on nothing outside this repository.

## 사용법

"PDF 합치기"는 많이 찾는 일이지만 흔한 도구는 파일을 올려야 하는 웹사이트(iLovePDF, Smallpdf)거나
설치해야 하는 프로그램(알PDF, WPS)입니다. 공공기관·회사 업무망에서는 둘 다 막히는 일이 많고,
계약서나 증빙처럼 밖으로 내보내기 꺼려지는 문서를 다룹니다. pdfmerge 화면은 HTML 파일 하나라
망연계로 들여가 더블클릭하면 인터넷 없이 동작하고, 파일은 그 컴퓨터 밖으로 나가지 않습니다.

**합치기.** PDF를 모두 놓으면 쪽마다 카드가 생깁니다. 파일마다 색이 다르고, 카드에는 쪽의 실제
비율과 방향(A4 세로, 레터 가로 등)이 그려집니다. 끌어서 순서를 바꾸고, ⟲ ⟳로 돌리고, ✕로
지우고, `1-3, 5, 8-`처럼 번호를 적어 여러 장을 한 번에 고를 수 있습니다. 잘못 지웠으면
"되돌리기". "합친 PDF 받기"를 누르면 `계약서 외 2개 (합침).pdf`가 저장됩니다
(명령줄: `pdfmerge merge -o 합본.pdf 계약서.pdf 증빙.pdf --pages "2-4" --rotate 90`).

**나누기.** 같은 카드 목록을 *n*쪽마다, 적은 범위마다(`1-3, 4-6, 7-`), 또는 한 쪽씩 끊어
`계약서 (1-3쪽).pdf` 같은 이름의 PDF들을 zip 하나로 받습니다
(`pdfmerge split 계약서.pdf --ranges "1-3, 4-6, 7-"`).

암호가 걸린 PDF, 손상돼 쪽을 찾을 수 없는 파일, PDF가 아닌 파일은 그 이유를 평이한 말로 알립니다.
교차 참조 표가 틀린 파일은 객체를 훑어 복구해서 읽고, 그렇게 읽었다고 표시합니다.

## What it does

The model is the app's: a list of cards `(file, page, extra turn)`.

- `merge(files, cards)` writes the cards as one PDF.
- `split(files, cards, how, base)` cuts the list into parts (`Every(n)`, `Ranges("1-3, 4-6, 7-")`,
  `Single`) and writes each; `zip_parts` packs them with UTF-8 names.
- `parse_ranges` / `select` read page lists the way people type them: `1-3, 5, 8-`, `5-3`
  (backwards), `-2`, `~` or dashes for `-`, full-width digits and commas, a trailing `쪽` or `p`.
  A page past the end, page 0 or an unreadable piece is an error that says which, never a
  silent clamp.
- `info(pdf)` gives each page's media box, crop box and turn for the cards.

Pages are moved at the object level and never drawn: the page dictionary is copied with its
inherited `/Resources /MediaBox /CropBox /Rotate` made explicit, `/Rotate` becomes the old turn
plus the extra one, and only the objects the kept pages reach are written, renumbered, with a
classic cross-reference table. Content streams, images and fonts are copied byte for byte.
Annotations and links stay; a link to a page that is not kept becomes inert. Document-level
parts are dropped and not merged: outlines (bookmarks), named destinations, the interactive
form dictionary (`/AcroForm`; widget appearances still print), the structure tree, optional
content properties, page labels. The output is deterministic (the same input gives the same
bytes).

### The engine

The PDF reading and writing is the `pdfpages` engine's job (R5-02, its own crate). Until that
crate merges, [`src/engine.rs`](src/engine.rs) stands in for it with the same API contract
(`Doc::open`, `page_count`, `page_info`, `recovered`, `assemble(docs, &[(doc, page, turn)])`):
classic tables, cross-reference streams (Flate with PNG predictors), object streams, hybrid
files, the `/Prev` chain of incremental updates, recovery by scanning for `N G obj` and
`trailer` when the table is missing or wrong, the page tree with inheritance and cycle
guards. Encrypted files (`/Encrypt` in the trailer) are refused. Limits: nesting 64,
an inflated cross-reference or object stream 64 MB, 4 million objects, 200,000 pages.
When `pdfpages` lands, `engine.rs` goes and `lib.rs` imports the same names from it.

## Command line

```
pdfmerge info <file.pdf>... [--json]
pdfmerge merge -o <out.pdf> <file.pdf> [--pages <list>] [--rotate <deg>] [<file.pdf> ...]
pdfmerge split <file.pdf> [--pages <list>] [--rotate <deg>] [...] (--every <n> | --ranges <list> | --single)
               [-o <out.zip>] [--base <name>] [--mtime <seconds>]
  --plan <cards>   the card list directly: file:page[@turn],... (1-based), e.g. 1:1,2:3@90,1:2-4
  --json           print what was written as JSON (the app's reports)
```

Exit status: 0 ok, 1 a PDF was refused or a page list does not fit, 2 usage or I/O error.

## Gate

`make verify.pdfmerge` (about 15 s warm, 35 s cold on 4 vCPU, no network):

- the nine fixtures in `tests/data` (LibreOffice headless, pypdf 6.17, a hand-made
  cross-reference stream + object stream file with an inherited two-level page tree, an
  incremental update, wrong xref offsets, an RC4 encrypted file, a truncated file, a text file)
  read exactly as pypdf and poppler read them (`expect.tsv`: count, turn, media box, crop box)
  and refused for the same reasons;
- merges (all 18 pages, a card list with turns and repeats, reversed, one page) and 48 split
  parts reopen with the right pages, turns and boxes; output is byte-identical run to run;
- every output opened by pypdf (strict) and poppler: each page's turn, boxes, `pdfinfo` size
  and `pdftotext` equal its source page's; the 18-page merge equals `pdfunite`'s, the
  single-page splits equal `pdfseparate`'s (count and text);
- 30,000 mutated fixtures (bit flips, truncation, digit changes in offsets and lengths, spliced
  tokens) plus page-tree cycles, 100,000-deep nesting, self-references and a 70 MB
  object-stream bomb: no panic, and every file that opens writes a file that reopens;
- the app's `dist/` is fresh and under 1.5 MB, and its WASM in Node gives byte-identical PDFs
  and ZIPs and identical JSON to the CLI.

`make verify-full.pdfmerge` also rebuilds the fixtures with LibreOffice and pypdf and checks
the oracle readings, rebuilds the WASM, and runs both app editions in Chromium from `file://`:
three files dropped (one encrypted), the cards edited with buttons, keyboard, drag and a page
list, undo, the merged download equal to the CLI's bytes, the split ZIP's PDFs equal to the
CLI's, zero network requests and zero console errors.
