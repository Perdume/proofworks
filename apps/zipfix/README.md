# 안올림 · 압축파일 이름 고치기 (app)

The web page of [`zipfix`](../../crates/zipfix). `src/` holds `index.html`, `style.css`, `app.js`
and `glue.js` (the WASM calling convention, shared by the worker and the main-thread fallback).

```
python3 apps/zipfix/build.py          # cargo build --target wasm32-unknown-unknown, then inline
python3 apps/zipfix/build.py --check  # rebuild the pages around the committed WASM and compare
```

`dist/zipfix.html` is the offline single file with a strict CSP; `dist/zipfix.artifact.html`
is the same page without the CSP meta. Both are committed and checked by `make verify.zipfix`;
`make verify-full.zipfix` also runs `tests/e2e.mjs` in Chromium.
