# 안올림 · 문서 비교 (app)

The web page of [`doccompare`](../../crates/doccompare). `src/` holds `index.html`, `style.css`,
`app.js` and `glue.js` (the WASM calling convention, shared by the worker and the main-thread
fallback).

```
python3 apps/doccompare/build.py          # cargo build --target wasm32-unknown-unknown, then inline
python3 apps/doccompare/build.py --check  # rebuild the pages around the committed WASM and compare
```

`dist/doccompare.html` is the offline single file with a strict CSP (no network at all);
`dist/doccompare.artifact.html` is the same page without the CSP meta, saving through the
artifact viewer's downloads capability when there is one. Both carry the engine and an example
pair (a Word contract with automatic article numbers and its revision as a .hwp file). Both are
committed and checked by `make verify.doccompare` (`tests/node_wasm.mjs`: the page's WASM in Node
equals the CLI); `make verify-full.doccompare` also runs `tests/e2e.mjs` in Chromium.
