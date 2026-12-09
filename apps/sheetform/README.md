# 안올림 · 양식 변환기 (app)

The web page of [`sheetform`](../../crates/sheetform). `src/` holds `index.html`, `style.css`,
`app.js` and `glue.js` (the WASM calling convention, shared by the worker and the main-thread
fallback).

```
python3 apps/sheetform/build.py          # cargo build --target wasm32-unknown-unknown, then inline
python3 apps/sheetform/build.py --check  # rebuild the pages around the committed WASM and compare
```

`dist/sheetform.html` is the offline single file with a strict CSP; `dist/sheetform.artifact.html`
is the same page without the CSP meta (saves through the artifact viewer's downloads capability).
Both are committed and checked by `make verify.sheetform` (`tests/node_wasm.mjs`);
`make verify-full.sheetform` also runs `tests/e2e.mjs` in Chromium.

The page: saved recipes (this browser's localStorage, recipe files in and out, an example
recipe) → 1 source file → 2 target form (a blank form file, or headers typed in) → what was read
(sheet, header row, encoding) → 3 matching (a source column or a fixed value per target column,
columns joined, steps added as chips, row steps; source columns can be dragged onto a row) → 4
preview of 10 rows with findings highlighted, output format, save, download.
