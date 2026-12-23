# 안올림 · 입금 대조 (app)

The web page of [`depositmatch`](../../crates/depositmatch). `src/` holds `index.html`,
`style.css`, `app.js` and `glue.js` (the WASM calling convention, shared by the worker and the
main-thread fallback).

```
python3 apps/depositmatch/build.py          # cargo build --target wasm32-unknown-unknown, then inline
python3 apps/depositmatch/build.py --check  # rebuild the pages around the committed WASM and compare
```

`dist/depositmatch.html` is the offline single file with a strict CSP;
`dist/depositmatch.artifact.html` is the same page without the CSP meta (saves through the
artifact viewer's downloads capability). Both are committed and checked by
`make verify.depositmatch` (`tests/node_wasm.mjs`); `make verify-full.depositmatch` also runs
`tests/e2e.mjs` in Chromium.

The page: 1 the statement (file or drop) → 2 the roster (file, drop, or text pasted from a
spreadsheet; names only work with "모두가 낼 돈") → what was read in each (file kind, encoding,
header row, the columns found; every row of the statement whose money could not be read, with
the reason; the people whose due is no number; "열이 틀렸으면 직접 고르기" to pick the sheet, the
header row and every column, with the first rows shown; an unreadable table shows its first rows
and asks for the header row) → 3 the totals, the 확인 필요 cards (the deposit, the reasons, the
suggestion as the first button, the other candidates, "다른 사람…" for anyone on the roster,
관계없음), the decisions made with 되돌리기, the two downloads (result workbook, roster with the
learned depositor names), and the 명단별 and 입금별 tables with filters. 바꾸기 in the 입금별 table
opens the same card for a deposit that is not doubtful, so every deposit can be given to somebody
else. Every choice runs the engine again (`op_inspect`, then `op_match` with `decide`); nothing
is kept between visits. 예시로 해 보기 loads one month of a class's fees.
