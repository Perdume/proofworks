# sendcheck

**보내기 전 점검.** Check an Excel file before sending it: every place a
recipient could find text the sender never saw on screen, the Korean personal
data in each place, and a copy without it, checked again from its own bytes.

A product crate (`bundle = true`): it bundles three engines of this workspace
and nothing else.

- [zipkit](../zipkit) reads and writes the `.xlsx` container (inflate with
  output limits, overlap refusal, CRC checks).
- [ooxmlscan](../ooxmlscan) finds the hidden places: hidden and very hidden
  sheets, hidden, filtered and collapsed rows and columns, `;;;` formats,
  white and tiny text, cells merged away, outside the print area, headers and
  footers, comments and threaded comments with their authors, pivot caches,
  chart caches, external link values, hidden names, document properties,
  thumbnails, picture GPS, embedded files, revisions, custom XML and more.
- [kpii](../kpii) finds Korean personal data in every piece of text, cells
  with their column header as context; document authors and comment authors
  count as names.

The page for people is [apps/sendcheck](../../apps/sendcheck): one HTML file
that runs this crate as WebAssembly, offline.

## Command line

```console
$ sendcheck check 명단.xlsx
명단.xlsx: 숨은 곳 4곳에 개인정보 106건이 있어요

숨은 곳
  - 숨긴 시트: 숨긴 시트 '신청자 명단': 값이 든 칸 155개. 개인정보 90건 (전화번호 30, 주소 30, 이름 30).
      예: '신청자 명단'!A2 박*민 (이름), '신청자 명단'!D2 010-****-3195 (전화번호), ...
      처리: 숨긴 시트 지우기
  ...
보이는 곳: 글 65개, 개인정보 0건

$ sendcheck copy 명단.xlsx 명단-보내기용.xlsx
숨은 곳의 개인정보가 든 글 106개를 가렸어요.
숨긴 시트 1개를 지웠습니다: 신청자 명단.
...
명단-보내기용.xlsx: 숨은 곳이 1곳 있어요. 그 안에서 개인정보는 찾지 못했어요
```

`check` exits 0 when nothing is hidden, 1 when something is, 2 when the file
cannot be read (`--json` for one line with `input`, `ok` and `findings`, one
`sendcheck/<place>` per hidden place, followed by the report the app shows;
`--texts` adds every piece of text). `copy` takes `--remove recommended|all|none|LIST`,
`--keep LIST`, `--mask hidden|all|off`, `--style partial|full`;
`sendcheck actions` lists the removals. The recommended copy removes every
hidden place whose removal leaves the visible cells as they are (it keeps a
hidden sheet that formulas read, and a pivot table whose source sheet goes
becomes plain cells), leaves out clearing hidden cells and external link
values (both can change what visible cells show), and masks the personal data
left in hidden places (`홍*동`; number cells stay numbers, `9001011000000`, so a
`;;;` format still hides them).

Files it refuses, in plain words: empty, not a ZIP, Excel 97-2003 `.xls`,
password-protected (compound file with `EncryptedPackage`, or encrypted
entries), Word and PowerPoint (not yet), duplicate entry names, compression
bombs (a part over 16 MiB that inflates more than 500 times its size), and
files over the caps (200 MiB input, 256 MiB per part, 512 MiB in all).

## Library

```rust
let bytes = std::fs::read("명단.xlsx")?;
let checked = sendcheck::check(&bytes, &sendcheck::Settings::default())?;
println!("{}", sendcheck::json::headline(&checked.summary));
let copy = sendcheck::copy(&bytes, &sendcheck::CopyOptions::recommended())?;
assert_eq!(copy.after.hidden_pii, 0);
```

## WebAssembly

`mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and
`op_check` / `op_copy` / `op_version` taking `(in_ptr, in_len, opt_ptr, opt_len)`
(the file and a query string such as `remove=recommended&mask=hidden&year=2026`,
see `src/opts.rs`) and returning `(ptr << 32) | len` of
`[u32 LE JSON length][JSON][binary]`; the binary part of `op_copy` is the new
`.xlsx`. `#![deny(unsafe_code)]`; only `src/wasm.rs` may use `unsafe`.

## How it is checked

`make verify.sendcheck`:

| check | result |
|---|---|
| 13 cases shaped like real leaks (research/sendcheck/gen_cases.py; openpyxl, hand-written pivot cache, LibreOffice round trips) | 1,658 planted values counted in exactly their places (1,586 hidden, 72 visible), nothing else |
| recommended copy of the 13 cases and the 60 ooxmlscan fixtures | 0 personal data left in hidden places, nothing asked for left, sound packages, visible text unchanged, same bytes twice |
| zip path vs unpacked path, 60 fixtures | same report |
| copy with nothing asked | every part byte for byte |
| refusals | empty, not zip, .xls, encrypted ×2, Word, duplicate names, bomb ratio, total/part/input caps |
| 1,500 damaged files (bit flips, cuts, damaged parts inside intact containers) | no panic |
| page engine (WASM in the built page and in the committed dist) vs command line, 73 files | same check report, copy report and copy bytes |

`make verify-full.sendcheck` adds: the cases regenerated and counted again;
every copy opened by openpyxl (same visible cells, formulas and values) and
LibreOffice (same visible values as its own re-save of the original); the
committed pages in Chromium from `file://` (drop, report, download: the copy
is byte-identical to the command line's, 0 network requests, 0 console
errors).

## Limits

- Excel workbooks only (`.xlsx`, `.xlsm`, `.xltx`, `.xltm`); Word, PowerPoint
  and HWPX are refused for now.
- Names are found where something says they are names (a column header such as
  `이름`, a label, an honorific, a title, an author field); a name alone in
  free text is not.
- Personal data inside pictures, embedded files and binary metadata is reported
  as a place but can only be removed, not masked.
- External link values are masked in the link's cache; programs that recompute
  from that cache (LibreOffice) then show the masked value in the cells that
  read it, while Excel shows the value stored in the cell until links are
  updated.
