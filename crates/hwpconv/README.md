# hwpconv

Hangul `.hwp` (HWP 5.0) documents to HWPX, Word (`.docx`), Markdown, plain text and a zip of
their pictures, with a conversion report that says what is kept, what is approximated and what
is left out. A CLI and an offline single-file web app (안올림 · 한글(.hwp) 문서를
HWPX·워드·텍스트로) built from the same Rust code; nothing leaves the computer.

A bundle of workspace crates only: [`hwp5read`](../hwp5read) reads the `.hwp` (compound file,
records, compression), [`docxwrite`](../docxwrite) and [`hwpxwrite`](../hwpxwrite) write the
documents, [`zipkit`](../zipkit) packs the zips.

## 사용법

**파일 넣기.** `.hwp` 파일을 화면에 끌어 놓거나 "파일 고르기"로 여러 개를 한 번에 고릅니다. 파일마다
"바꿀 수 있어요 / 잠긴 문서 / 바꿀 수 없어요"가 보이고, 고른 파일의 문단·표·그림이 미리보기에
나옵니다.

**받기.** 한글 HWPX(.hwpx, 한글 2014 이후), 워드(.docx, 워드·구글 문서·리브레오피스·Pages), 마크다운(.md),
텍스트(.txt), 그림 모음(.zip, 문서 속 그림을 원래 파일 그대로)을 받습니다. "글만 복사"는 텍스트를
클립보드에 넣습니다. 파일이 둘 이상이면 "모두 한 번에 받기"가 고른 형식으로 zip 하나를 만듭니다
(같은 이름은 `보고서 (2)`처럼, 마크다운은 `이름/이름.md`와 `이름/그림/`).

**변환 보고서.** 파일마다 옮긴 것(문단·표·합친 칸·그림 수), 비슷하게 옮긴 것(각주는 문단 뒤 작은
글씨, 머리말·꼬리말은 한 번, 글상자는 글만, 쪽 배치와 간격), 빠진 것(수식, OLE, 차트, 글맵시,
양식 개체, 도형, 글자 색), 알림(옛한글 등 한글 전용 글자)을 적습니다.

**멈추는 문서.** 암호, 배포용, 보안(DRM) 문서는 바꾸지 않고 이유와 푸는 방법을 알려 줍니다.
HWP 3.0 문서, 이미 HWPX인 문서, 손상된 파일도 이유를 말합니다.

**한글에서 열어 보기.** 처음 쓸 때 확인할 것:

1. 표가 많은 문서를 HWPX로 받아 한글에서 엽니다. 합친 칸, 칸 안의 여러 문단, 표 안의 표가 그대로인지.
2. 같은 문서를 워드로 받아 워드나 리브레오피스에서 엽니다. 굵게·밑줄·글자 크기와 가운데·오른쪽 정렬, 번호(1. 가. ①)가 글자로 남았는지.
3. 그림이 있는 문서: HWPX·워드에 그림이 들어가고, 그림 모음 zip의 파일이 열리는지.
4. 각주가 있는 문서: 각주가 그 문단 바로 뒤에 작은 글씨로 있는지(쪽 아래 각주가 아님).
5. 배포용 문서를 넣으면 받기 단추 없이 이유가 나오는지.

## What it does

**Reading.** `hwp5read` gives paragraphs (runs with bold, italic, underline, strikeout,
super/subscript, size, font; alignment; outline, numbering and bullet labels as text), tables
(the occupied grid plus every cell with its spans and its own blocks), notes, headers and footers,
pictures (`BinData` references) and warnings. Stored pictures are decoded once: raw when they
already sniff as PNG, JPEG, GIF, BMP, EMF or WMF, else inflated (한글 deflates `BinData` in
compressed documents); others stay as `[그림: …]` text.

**One model, two writers.** `src/model.rs` builds `docxwrite`'s model (shared by `hwpxwrite`):
a paragraph is an aligned block (distribute and divide become distribute) with its label as text
in the first run's style; a table keeps its grid, merged cells as spans and every cell's blocks
(nested tables included); a caption sits before or after its table as in the file; notes follow
their paragraph as 9 pt paragraphs `1) …`; headers and footers stay where their control sits.
A table whose cells do not fit its grid (hwp5read's `big_table` fallback) becomes one line per
cell and the report says so. Writer options: `.docx` 10 pt body with 120 % line spacing and no
space after paragraphs (한글 documents carry their spacing as empty lines); `.hwpx` 함초롬바탕
10 pt, 160 %, links not spelled out.

**Markdown.** CommonMark with GFM pipe tables and strikethrough: numbers escaped (`1\.` stays
text), bold/italic/strike merged across runs with spaces outside the marks, hard line breaks,
every Markdown-active character escaped, pictures as `![설명](<그림/BIN0001.png>)`, a table's
first row the header, a cell's paragraphs joined with `<br>`, a nested table as `a / b`.

**Text.** Exactly `hwp5read`'s plain text (reading order, tables as tab-separated rows).

**Preview.** Safe HTML: every text escaped, no scripts or links, alignment, sizes and marks,
tables with `rowspan`/`colspan`, pictures as `data:` URLs up to 2 MB each and 12 MB in all,
the first 1,500 blocks.

## CLI

```
hwpconv hwpx   <file.hwp>... [-o <out>]   Hangul HWPX (.hwpx)
hwpconv docx   <file.hwp>... [-o <out>]   Word (.docx)
hwpconv md     <file.hwp>... [-o <out>]   Markdown; pictures linked as 그림/<name>
hwpconv text   <file.hwp>... [-o <out>]   plain text
hwpconv images <file.hwp>... [-o <out>]   the pictures stored in the document, as 그림/<name> in a .zip
hwpconv report <file.hwp>... [--json]     what is moved, approximated and left out
```

One file: `-o <path>` (`-` for standard output); without `-o`, `md` and `text` print and the
others write `<name>.hwpx`, `.docx`, `-그림.zip` here. Markdown written to a file gets its
pictures in `그림/` beside it. Several files: `-o <folder>` writes each there (Markdown with
pictures in `<folder>/<name>/`), otherwise one zip (`-o <out.zip>`, default
`hwpconv-<format>.zip`) laid out like the page's. `-` or a pipe reads standard input.

`report --json` prints JSON Lines (CLI.md): `input`, `ok`, `findings` (`hwpconv/<rule>` with
severity), then `version`, `moved`, `read`, `stored_pictures`, `usable_pictures`, `chars`,
`warnings`, `lines`; a refused file has `error`, `error_kind`
(`encrypted|distribution|drm|hwp3|hwpx|not_hwp|damaged`), `locked` and sometimes `detail`.

Exit status: 0 done, 1 a file could not be read (damaged, not `.hwp`), 2 usage or I/O error,
3 a document is locked (password, distribution, DRM), as `hwp5read`.

## Library and WASM

```rust
let file = std::fs::read("보도자료.hwp")?;
let doc = hwpconv::open(&file)?;                       // Err(Error::Distribution) etc.
let (hwpx, report) = hwpconv::convert(&doc, "보도자료", hwpconv::Format::Hwpx);
println!("{}", report.summary());                      // 문단 30개, 표 5개(칸 24개), 그림 5개를 옮겼어요.
let (zip, outcome) = hwpconv::bundle(&[("a.hwp".into(), file)], hwpconv::Format::Docx);
```

`src/wasm.rs` (the only place `unsafe` is allowed) exports `mem_alloc`, `mem_free` and
`op_show` (report + preview JSON), `op_convert` (`{"name","format"}` → file) and `op_bundle`
(many files → zip), each returning `[u32 LE JSON length][JSON][binary]`.

## The app

[`apps/hwpconv`](../../apps/hwpconv): one HTML file (about 555 KB with the engine), Korean,
light and dark, a Web Worker for the engine. `dist/hwpconv.html` has a CSP that forbids every
network request; `dist/hwpconv.artifact.html` saves through the artifact viewer.

## How it is checked

`make verify.hwpconv` (no network, about 30 s on 4 vCPU):

- documents written record by record from the format description (`tests/common`, hwp5read's
  fixture writer) with runs, outline numbers, bullets, a captioned table with merged cells, a
  nested table, header and footer, footnote and endnote, a text box, breaks, old Hangul, an
  equation, a hidden comment, an unknown control, Markdown-active text, underline and strikeout,
  a PNG, a JPEG and a non-picture;
- `.docx` and `.hwpx` pass the writers' package checks and read back line for line as the model
  predicts; `doctext` (R3-02, no shared code) reads the same text and the same table sizes;
  pictures byte-identical; compressed and plain files give the same bytes;
- Markdown, report (counts, findings, JSON), refusals with their reasons, file names, the zip of
  many, 3,000 damaged files without a panic, and the CLI (every command = the library, exit codes);
- `apps/hwpconv/dist` fresh and under 1.5 MB; its WASM in Node = the CLI byte for byte.

`make verify-full.hwpconv` adds the gate of the brief on hwp5read's 24 government press releases
(`research/hwp5read/corpus.tsv`, SHA-256 pinned, downloaded, not committed), all through the
page's WASM in Node (`research/hwpconv/gate.py`):

| check | result |
|---|---|
| `.docx` → LibreOffice text vs the original (hwp5read's text), in order | 1.0000 on all 23 readable documents and the sample (need ≥ 0.98) |
| `.hwpx` → doctext vs the original | 1.0000 on all 23 and the sample (need ≥ 0.98) |
| both vs the published PDF (`pdftotext -layout`, hwp5read's "near" ratio) | 0.9923 weighted, each at or above the corpus minimum (0.97–0.98) |
| tables: rows and columns, in order (python-docx for `.docx`, doctext for `.hwpx`) | 257 of 257 equal, captions holding tables included |
| distribution (배포용) document | refused as locked, with the reason |
| page WASM in Node vs CLI | 115 files and 5 zips byte-identical |

The gate takes about a minute (LibreOffice once for all files, `research/hwpconv/gate.py`).

and the browser test: both editions in Chromium from `file://` (four files at once, every
download = CLI bytes, the zip of many, locked and damaged files explained, copy, drop), 0 network
requests, 0 console errors.

## License

MIT OR Apache-2.0.
