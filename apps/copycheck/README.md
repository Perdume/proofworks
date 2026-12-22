# 안올림 · 과제 서로 베낀 곳 찾기 (app)

The web page of [`copycheck`](../../crates/copycheck). `src/` holds `index.html`, `style.css`,
`app.js` and `glue.js` (the WASM calling convention, shared by the worker and the main-thread
fallback, and a small zlib inflater).

```
python3 apps/copycheck/build.py          # cargo build --target wasm32-unknown-unknown, compress, inline
python3 apps/copycheck/build.py --check  # rebuild the pages around the committed (compressed) WASM and compare
```

`dist/copycheck.html` is the offline single file with a strict CSP (no network at all);
`dist/copycheck.artifact.html` is the same page without the CSP meta, saving through the
artifact viewer's downloads capability when there is one. Both carry the engine and an example
class (eight essays as .hwp, .hwpx, .docx, PDF, .odt and a CP949 text file, and the assignment
sheet as .hwpx: six pairs). The engine is 1.06 MB of WebAssembly, too big for the 1.5 MB page
budget as base64, so it is stored zlib-compressed (0.45 MB) and inflated in the page with
`DecompressionStream('deflate')`, or with `ccInflate` in `glue.js` where a browser has none;
`build.py --check` reuses the compressed bytes in `dist/` as they are. Both pages are committed
and checked by `make verify.copycheck` (`tests/node_wasm.mjs`: the page's WASM in Node equals
the CLI, and `ccInflate` equals zlib); `make verify-full.copycheck` also runs `tests/e2e.mjs` in
Chromium.

Input: many files, a folder (dropped, or chosen with the folder button), or a .zip; the
assignment sheet and other texts everyone was given in the second box. A file or folder that the
browser cannot open stays in the list and is said among the files not read (the engine gets its
name with the role byte 2 or 3). Output: the pairs in
order of shared characters, both texts of a pair side by side with the shared passages marked
(UTF-16 offsets from the engine), the files that are the same byte for byte (a file added twice by
mistake is one of them: one button leaves one of each), the passages many files share (said once,
not as pairs), the Excel file (`op_xlsx`, the same bytes as `copycheck --xlsx`).
