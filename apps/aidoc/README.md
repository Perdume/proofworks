# 안올림 · AI 답변을 한글·워드 문서로 (app)

The web page of [`aidoc`](../../crates/aidoc). `src/` holds `index.html`, `style.css`, `app.js`
and `glue.js` (the WASM calling convention, shared by the worker and the main-thread fallback).
`build.py` also embeds the sample answer (`crates/aidoc/tests/data/answers/chatgpt-plan.md`)
behind "예시 답변 넣어 보기".

```
python3 apps/aidoc/build.py          # cargo build --target wasm32-unknown-unknown, then inline
python3 apps/aidoc/build.py --check  # rebuild the pages around the committed WASM and compare
```

`dist/aidoc.html` is the offline single file with a strict CSP; `dist/aidoc.artifact.html`
is the same page without the CSP meta, saving through the artifact viewer's downloads
capability. Both are committed and checked by `make verify.aidoc` (`tests/node_wasm.mjs`: the
WASM inside the page, run in Node, gives the CLI's results byte for byte);
`make verify-full.aidoc` also runs `tests/e2e.mjs` in Chromium.

Pasting: a paste whose clipboard carries structural HTML (`<p>`, `<li>`, `<table>`, `<pre>`, …)
is read as the page's HTML and the textarea shows its plain text; editing that text switches back
to Markdown. A paste of plain text, typing, or a `.md` / `.txt` file is read as Markdown; an
`.html` file as HTML.
