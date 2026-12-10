# 안올림 · 한글(.hwp) 문서를 HWPX·워드·텍스트로 (app)

The web page of [`hwpconv`](../../crates/hwpconv). `src/` holds `index.html`, `style.css`, `app.js`
and `glue.js` (the WASM calling convention, shared by the worker and the main-thread fallback).

```
python3 apps/hwpconv/build.py          # cargo build --target wasm32-unknown-unknown, then inline
python3 apps/hwpconv/build.py --check  # rebuild the pages around the committed WASM and compare
```

`dist/hwpconv.html` is the offline single file with a strict CSP (no network at all, works from
`file://`); `dist/hwpconv.artifact.html` is the same page without the CSP meta, saving through
the artifact viewer's downloads capability. Both are committed and checked by
`make verify.hwpconv` (`tests/node_wasm.mjs`: the WASM inside the page, run in Node, gives the
CLI's files and report byte for byte); `make verify-full.hwpconv` also runs `tests/e2e.mjs` in
Chromium and the corpus gate (`research/hwpconv/gate.py`).

The page keeps each dropped file's bytes and sends a copy to the engine (in a Web Worker) for
each action: `op_show` once per file (report and preview), `op_convert` per download, and
`op_bundle` for "모두 한 번에 받기" (`[u32 count]` then per file `[u32 name length][name][u32
length][bytes]`, all little-endian). Pictures the browser cannot draw in the preview turn into
their label; the files keep them.
