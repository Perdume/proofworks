# 안올림 · PDF 합치기·나누기 (app)

The web page of [`pdfmerge`](../../crates/pdfmerge). `src/` holds `index.html`, `style.css`, `app.js`
and `glue.js` (the WASM calling convention, shared by the worker and the main-thread fallback).

```
python3 apps/pdfmerge/build.py          # cargo build --target wasm32-unknown-unknown, then inline
python3 apps/pdfmerge/build.py --check  # rebuild the pages around the committed WASM and compare
```

`dist/pdfmerge.html` is the offline single file with a strict CSP (it opens from `file://` and
makes no network request); `dist/pdfmerge.artifact.html` is the same page without the CSP meta,
saving through the artifact viewer's downloads capability. Both are committed and checked by
`make verify.pdfmerge`; `make verify-full.pdfmerge` also runs `tests/e2e.mjs` in Chromium.

What the page does: every dropped PDF becomes a row of page cards (one colour per file, the
sheet drawn at its true proportions and turn, no rendering). Cards move by dragging or
`Alt`+arrows, turn with their buttons or `R`, go away with their button or `Delete`, and a page
list typed as `1-3, 5, 8-` selects cards for turning, deleting or keeping. Every edit can be
undone (`Ctrl`+`Z`). "하나로 합치기" writes the cards as one PDF; "여러 개로 나누기" cuts them every
*n* pages, by ranges or one page each and saves a ZIP of `<name> (1-3쪽).pdf` files.
Encrypted, damaged and non-PDF files are named with the reason in plain words. "견본 파일로 먼저
해 보기" loads two small PDFs written by the page itself, to try it without a file at hand.
