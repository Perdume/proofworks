# aidoc

AI answers to Hangul (`.hwpx`) and Word (`.docx`) documents. Paste what ChatGPT, Claude or
Gemini wrote, as Markdown or as the browser's copy of the rendered answer, and get a document
with real headings, lists, tables and code instead of `**`, `##` and `|---|`. A CLI and an
offline single-file web app (안올림 · AI 답변을 한글·워드 문서로) built from the same Rust code.

A bundle of workspace crates only: [`mdparse`](../mdparse) (CommonMark 0.31.2 + GFM),
[`docxwrite`](../docxwrite), [`hwpxwrite`](../hwpxwrite), [`gongmun`](../gongmun) (the
official-letter rules) and [`zipkit`](../zipkit) (the ZIP container).

## 사용법

**붙여넣기.** AI 답변 아래의 "복사" 단추를 누르거나 답변을 마우스로 끌어 선택해 복사한 뒤 화면 위
칸에 붙여넣습니다. 복사 단추는 마크다운 원문(`**굵게**`, `### 제목`, `| 표 |`)을, 끌어 선택한 복사는
웹 화면의 서식(HTML)을 클립보드에 넣는데 둘 다 읽습니다. 미리보기에 받을 문서 모양이 바로 보이고,
"한글 문서 받기"(.hwpx)나 "워드 문서 받기"(.docx)를 누르면 됩니다. 메일이나 메신저에 붙일 때는
"깨끗한 글로 복사"가 기호 없이 문단과 목록만 남긴 글을 복사합니다.

**양식.**

| 양식 | 제목 | 목록 | 그 밖 |
|---|---|---|---|
| 기본 | 답변 모양 그대로(제목 1·2·3) | 1. 2. 3. / • ◦ ▪ | |
| 보고서 | 1. → 가. → 1) → 가) 번호 | 가. 나. 다. 차례 | 답변이 혼자 쓴 맨 위 큰 제목은 문서 제목으로, 건너뛴 제목 단계는 한 단계씩 |
| 공문 | 제목도 항목으로: 1. → 가. → 1) → 가) → (1) → (가) → ① → ㉮ | 같은 항목 체계 | 붙임은 왼쪽 끝에, 본문 끝에 "  끝.", 날짜·시각·금액·띄어쓰기 표기 고침(2026년 4월 17일 → 2026. 4. 17., 1,250,000원 → 금1,250,000원(금일백이십오만원)) |

표는 표로(머리글 줄, 가운데·오른쪽 정렬), 코드는 고정폭 글꼴로, 링크는 글자 뒤에 주소를 함께 적어
인쇄해도 남습니다(끌 수 있음). 답변이 제목에 직접 쓴 번호(`### 1) 개요`)는 양식 번호와 겹치지
않게 뺍니다. 화면은 인터넷 연결 없이 이 컴퓨터 안에서만 동작합니다.

**한글에서 열어 보기.** `.hwpx`는 한글 2014 이후(한컴오피스 2014 VP, 2018, 2020, 2022, 2024,
한컴독스)에서 바로 열립니다. 옛 `.hwp`가 필요하면 한글에서 "다른 이름으로 저장"을 고르세요.
처음 쓸 때 확인할 것:

1. 예시 답변을 넣고 세 양식으로 받아 한글에서 엽니다.
2. 보고서: 제목이 개요 1·2·3 스타일이고 번호가 1. 가. 1)로 보이는지, "보기 → 개요 보기"에 차례가 나오는지.
3. 공문: 항목 기호가 1. 가. 1) 순서이고 맨 끝에 "  끝."이 있는지, 날짜가 2026. 4. 17.로 고쳐졌는지.
4. 표: 칸 너비와 머리글 줄 음영, 줄 바꿈 없는 시각(09:00~09:30).
5. 코드: 고정폭 글꼴과 회색 바탕, 링크를 누르면 열리는지.

## What it does

**Reading.** Markdown goes through `mdparse` with its AI profile (GFM tables, task lists,
strikethrough, footnotes, `$…$` / `$$…$$` math kept as TeX), which reads Korean answers as they
are meant: a single `~` is a range (`14:00~16:00`, `1~3학년`), only `~~` strikes through, and a
bare `www.a.kr에서` ends its link before the particle. A copied page is read
by a tolerant HTML tokenizer: ChatGPT's and Claude's clipboard shapes (inline styles, Prism
spans, a language label and a copy button outside `<pre>`, KaTeX with its TeX annotation,
MathML, task-list checkboxes, footnote sections, a table inside `<pre>`, `colspan`, `<caption>`),
hidden elements dropped, entities decoded. When the clipboard's HTML is just styled Markdown
source (some editors), the plain text is read as Markdown instead. Both readers end in the same
document model (`docxwrite`'s, shared by `hwpxwrite`), with nesting capped at 32 so hostile input
cannot exhaust the stack.

**Forms.** All in `src/form.rs`, before the writers see the model, so the preview, the
`.hwpx`, the `.docx` and the clean text agree:

- heading levels follow one outline rule (a heading closes every open heading at its size or
  smaller; its level is the depth), so `##` / `####` / `###` become 1 / 2 / 2, never a
  staircase; an answer that opens with the only heading of its size gets it as the title;
- 공문 turns headings into items, continues numbering across split lists, lifts lines the answer
  typed as `가. …` into real items, moves `붙임` to the left margin, starts every list at its
  first symbol, and runs the gongmun engine's notation rules (date, weekday, time, range, amount,
  colon, comma, bracket spacing, spelling, spacing) on text outside code and links; the result
  passes the gongmun checker with 0 item / 끝 / 붙임 findings;
- a numbered task item (`1. [ ] 할 일`) keeps its box in the text (`1. ☐ 할 일`), since Hangul
  draws boxes only as bullets;
- link addresses are written into the text once (` (https://…)`, or `(…)` against the word in
  공문), not when the text already is the address.

**Writing.** `docxwrite` and `hwpxwrite` produce the parts; `zipkit` packs them (Deflate,
`mimetype` first and stored for HWPX, fixed 1980-01-01 times, so the same answer gives the same
bytes everywhere: the CLI, the WASM in a browser and the WASM in Node).

## CLI

```
aidoc hwpx <answer> [-o <out.hwpx>] [options]   write a Hangul document
aidoc docx <answer> [-o <out.docx>] [options]   write a Word document
aidoc text <answer> [options]                   the text without Markdown symbols (clean copy)
aidoc show <answer> [--json] [options]          what the answer holds (--json: everything the page shows)
aidoc model <answer> [options]                  the document model as JSON (docxwrite / hwpxwrite JSON)

  --form basic|report|gongmun   기본 / 보고서 / 공문
  --md | --html                 read as Markdown / HTML (default: HTML if it looks like a page)
  --no-end-mark                 공문: do not add "끝."
  --no-link-urls                do not print link addresses after the link text
  --no-fix                      공문: do not fix dates, times, amounts, spacing
  --title <text>                document title (default: the opening heading, the bold name in
                                the opening sentence, the first heading, or the first line)
```

```
$ aidoc show --form gongmun 답변.md
title: 2026학년도 봄 체육대회 운영 계획
headings 0 · paragraphs 16 · lists 5 (13 items) · tables 1 (20 cells) · code 0 · quotes 1 · links 2
headings as numbered items (gongmun): 3
end mark added: 끝.
$ aidoc hwpx --form gongmun 답변.md
aidoc: 2026학년도 봄 체육대회 운영 계획.hwpx (10341 bytes, gongmun): 0 headings, 5 lists, 1 tables, 0 code blocks
$ aidoc text --form gongmun 답변.md | head -5
좋아요! 요청하신 2026학년도 봄 체육대회 운영 계획을 정리했어요. 😊

1. 행사 개요
   ◦ 일시: 2026. 4. 17.(금) 09:00~15:00
   ◦ 장소: 본교 운동장(우천 시 체육관)
```

## Library and WASM

```rust
let opts = aidoc::Options { form: aidoc::Form::Report, ..Default::default() };
let (doc, notes) = aidoc::convert(&answer, &opts);   // read + apply the form
let hwpx = aidoc::hwpx(&doc, &opts);                  // bytes of the .hwpx
let docx = aidoc::docx(&doc, &opts);
let text = aidoc::render::text(&doc, aidoc::look(&opts)); // clean copy
let json = aidoc::describe(&answer, &opts);           // what the page shows
```

The `wasm32` build exports `mem_alloc`, `mem_free`, `op_show`, `op_hwpx` and `op_docx` with the
workspace convention (`[u32 LE JSON length][JSON][bytes]`); only `src/wasm.rs` has `unsafe`.

## The app

`apps/aidoc/` holds the page source, `build.py` and the two built pages:
`dist/aidoc.html` (one offline file with a strict CSP, `default-src 'none'`) and
`dist/aidoc.artifact.html` (the same page without the CSP meta, saving through the artifact
viewer's downloads capability). The WASM (about 620 KB) runs in a Web Worker.

## How it is checked

`make verify.aidoc` (no network; about 25 s warm on 4 vCPU, a cold build adds about 30 s):

```
aidoc gongmun: 7 answers in the 공문 form, 0 item / 끝 / 붙임 findings by the gongmun engine
aidoc parity: 2 answers, Markdown = copied page HTML in all 3 forms
aidoc doctext: 42 files (.docx and .hwpx) read by doctext = the clean text (960 lines with list numbers), 78 headings at the model's levels and numbered alike in Word and Hangul, 48 tables
aidoc fixtures: 7 answers x 3 forms -> 42 files read back as the model says (1393 outline lines), models, clean text and file digests as recorded
aidoc deep: 8 inputs nested 3,000-10,000 deep, 3 forms, on a 512 KiB stack, packages valid
aidoc robustness: 600 mutated answers x 2 readers x 3 forms without a panic; 150 x 3 forms read back exactly
aidoc oracle: 21 .docx read by python-docx and LibreOffice (HTML + text): 39 headings, 166 list items, 184 paragraphs, 24 tables (285 cells) as the model says; 21 .hwpx valid for python-hwpx 7.3.1 (package, schema, open safety, ids) and read back line by line (410 lines, 7803 characters' look); clean text without Markdown marks; 6 Markdown/HTML pairs read alike
aidoc app: dist is fresh: aidoc.html 862,116 B, aidoc.artifact.html 861,930 B (WASM 621,263 B, budget 1,500,000 B)
app engine (dist/aidoc.html WASM + glue in Node): 7 answers × 5 option sets: 35 descriptions identical to `aidoc show --json` and `aidoc text`, 70 files byte-identical to the CLI; 12 broken inputs answered
```

The fixtures in `tests/data/answers/` are answers in the shapes Korean users paste: a ChatGPT
plan (Markdown, and the HTML Chrome on Windows puts on the clipboard), a Claude how-to with code,
math, a task list, a table and a footnote (Markdown, and Chrome-on-macOS HTML with Claude's
markup), a 공문 draft, and Markdown / HTML edge cases. `tests/data/expected/` records each
model, its clean text and the digest of every file; `AIDOC_RECORD=1 cargo test -p aidoc --test
fixtures` rewrites them, `AIDOC_DUMP=<dir>` writes the files out. Every file is also read
back by [`doctext`](../doctext), a reader that shares no code with the writers: the text
with the list numbers and bullets Word and Hangul show equals the clean text, and the headings
have the model's levels and the same numbers in both files. The reader oracle
(`research/aidoc/oracle.py`) reuses the docxwrite and hwpxwrite oracles, which compute the
expected structure from the model in Python, independently of the Rust writers.

`make verify-full.aidoc` rebuilds the WASM and both pages and runs `apps/aidoc/tests/e2e.mjs`
in Chromium (Playwright) from `file://`, for both editions: a paste event carrying Claude's
`text/html` and `text/plain`, 보고서 downloads (`.hwpx`, `.docx`) equal to the CLI's bytes, a
typed Markdown answer as 공문 with a custom name, an `.html` file through the picker, the clean
copy equal to `aidoc text`; 0 network requests, 0 console errors.

Not checked here: Hangul itself (no Linux build). The `.hwpx` files pass python-hwpx's package,
schema and editor-open-safety checks and hwpxwrite's own package checks; opening them in Hangul
is the manual step above.

## License

MIT OR Apache-2.0.
