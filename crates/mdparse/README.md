# mdparse

CommonMark 0.31.2 and GitHub Flavored Markdown parser without dependencies, `no_std`, no
`unsafe`, builds for wasm32.

Answers from language models arrive as Markdown: headings, bold, lists, tables, code,
`$x^2$` math, footnotes. To put one into a Word or HWP document, the Markdown has to become
a tree of paragraphs and styled runs first, and it has to be the same tree a reader sees on
GitHub or in a chat window. mdparse is that step. It ports the reference implementations
(cmark 0.31.2 and cmark-gfm 0.29.0.gfm.14) block for block and delimiter for delimiter,
gives a document model that writers can walk, and renders HTML byte for byte the way the
reference implementations do.

It also handles what strict CommonMark gets wrong for Korean: `**"인용"**을` is not bold in
CommonMark (the closing `**` follows a quote and precedes a letter), and AI answers write it
all the time. With `cjk_friendly` (on in `Options::ai()`), emphasis next to Korean, Chinese
and Japanese text follows the CommonMark CJK-friendly amendment, checked against its
reference implementation.

```rust
use mdparse::{parse, runs, to_html, NodeKind, Options};

let md = "## 결과\n\n**\"인용\"**을 보면 $E=mc^2$ 입니다[^1].\n\n| 항목 | 값 |\n|:--|--:|\n| 가 | 1<br>2 |\n\n[^1]: 출처.\n";
let opts = Options::ai(); // GFM + footnotes + math + Korean-friendly emphasis, ~ and links; raw HTML escaped
let doc = parse(md, &opts);
for block in doc.children(doc.root()) {
    match doc.kind(block) {
        NodeKind::Heading(h) => println!("heading {}: {}", h.level, doc.plain_text(block)),
        NodeKind::Paragraph => {
            for r in runs(&doc, block) {
                // Run { kind: Text | Code | Math | SoftBreak | HardBreak | Image | FootnoteReference | Html,
                //       text, emph, strong, strike, link, node }
                println!("{:?} {:?} bold={}", r.kind, r.text, r.strong);
            }
        }
        NodeKind::Table(t) => println!("table, alignments {:?}", t.alignments),
        _ => {}
    }
}
let html = to_html(&doc, &opts);
```

## What is in it

| Item | What it does |
|---|---|
| `parse(input, &Options) -> Document` | The whole document as one flat array of nodes in document order (`NodeId` = position), linked as a tree: `children`, `parent`, `walk` (enter/exit events), `plain_text`, `depth`. Nothing recurses, so a document nested 100,000 levels deep parses, walks, renders and drops on a small stack |
| `NodeKind` | Blocks: `Document`, `BlockQuote`, `List` (bullet or ordered, start, tight), `Item` (task `Some(checked)`), `CodeBlock` (fenced, info, language, literal), `HtmlBlock`, `Paragraph`, `Heading` (level, setext), `ThematicBreak`, `Table` (column alignments), `TableRow` (header), `TableCell` (column, align), `FootnoteDefinition` (label, number, reference count). Inlines: `Text`, `SoftBreak`, `HardBreak`, `Code`, `HtmlInline`, `Emph`, `Strong`, `Strikethrough`, `Link`/`Image` (url, title, autolink), `FootnoteReference` (number, index), `Math` (display, delimiter, TeX) |
| `runs(&doc, block)` | The inline content of a paragraph, heading or table cell flattened into runs with emphasis, strong, strikethrough and enclosing link, adjacent text merged; images become their alt text, raw `<br>` a hard break (AI answers put `<br>` in table cells) |
| `to_html(&doc, &Options)`, `markdown_to_html` | HTML as cmark (CommonMark) and cmark-gfm (GFM) write it, including tables, task lists, footnote sections and the tag filter |
| `to_json(&doc)` | The tree as one line of JSON |
| `Options` | `tables`, `strikethrough`, `strikethrough_double_tilde`, `autolinks`, `cjk_autolinks`, `tasklists`, `footnotes`, `math`, `cjk_friendly`, `tagfilter`, `gfm_strong`, `raw_html` (`Pass`, `Omit` like cmark's safe mode, `Escape`; the last two also blank `javascript:`/`vbscript:`/`file:`/non-image `data:` URLs and keep `<br>`). Presets: `commonmark()`, `gfm()`, `ai()` |
| `mdparse` (binary) | `mdparse [--commonmark\|--gfm\|--ai] [--html\|--json\|--runs] [--safe\|--escape\|--pass-html] [FILE]`, standard input when FILE is missing or `-`. Follows the repository's [command-line conventions](../../CLI.md): `--help`, `--version`, exit 0, or 2 on a usage error or when the input cannot be read |

Math (`$..$`, `$$..$$`, `\(..\)`, `\[..\]`) is kept verbatim: no emphasis, escapes or links
inside it. `$` math needs no space after the opening `$`, none before the closing one, and no
digit right after it, so `$5 and $10` stays text. HTML output follows pandoc:
`<span class="math inline">\(..\)</span>` and `<span class="math display">\[..\]</span>`,
which MathJax and KaTeX pick up.

Footnotes work as on GitHub (cmark-gfm): numbered in the order of first reference,
referenced definitions moved to the end, unreferenced ones dropped, a reference without a
definition left as text.

## How it is checked

`make verify` (no network, about 30 s on 4 vCPU from a cold build). Every count is pinned
in the tests, so a change that gains or loses a case fails until the pin is updated.

- **Conformance, byte for byte, no HTML normalization.** CommonMark 0.31.2 `spec.json`
  652/652. The GFM specification (`spec.txt` of cmark-gfm at the pinned commit) 672/672,
  each example with the extensions its header names, as cmark-gfm's own runner does.
  cmark-gfm's `extensions.txt` 30/30 (all extensions on) and `regression.txt` 26/26.
- **CJK-friendly emphasis, against its reference implementation.** 28 Korean, Chinese and
  Japanese sentences and 4,000 generated strings (emphasis delimiters, Hangul, Han, kana,
  CJK and ASCII punctuation, emoji, variation selectors) rendered by markdown-it 15.0.3 with
  and without markdown-it-cjk-friendly 3.0.0: mdparse equals both, 4,028/4,028 each, with
  `cjk_friendly` on and off (92 cases differ between the two modes).
- **A second reference implementation.** 5,000 random documents rendered by commonmark.js
  0.31.2: 4,990 identical. The other 10 differ only where cmark (ported here) and
  commonmark.js differ: spaces and tabs before a soft line break that end in a tab, which
  cmark strips and commonmark.js keeps.
- **Linear time.** Every case of cmark's and cmark-gfm's `pathological_tests.py` (nested
  emphasis, unclosed links and comments, `[ (](` and `![[]()` patterns, 1,000-deep lists,
  backtick runs, wide tables, ...) and the same treatment for the extensions (unclosed `$`,
  `$$`, `\(`, CJK emphasis chains, thousands of footnotes, bare URLs, emails): the expected
  output, and at 4 times the input the time per byte stays flat. 100,000-deep block quotes,
  lists, emphasis and links parse, render, serialize and drop.
- **No panics.** 400,000 random documents over the syntax alphabet, 55,200 mutations of
  every specification example and every prefix of the CommonMark examples, each with random
  options and every output mode; the tree invariants hold (ids in document order, no block
  inside inline content, no empty text) and the safe modes never emit `<script` or a
  `javascript:` link.
- Tables, AI-answer cases (math, footnotes, `<br>` in cells, Korean bold), the document
  model and runs, the command line tool.

`make verify-full` re-downloads the pinned sources (`research/mdparse/SOURCES.sha256`) and
requires the test data to equal them, regenerates `src/tables` (Unicode 17.0 punctuation and
case folding, WHATWG entities, CJK ranges of the amendment) byte for byte, and re-runs both
oracle corpora with `npm ci` of the exact lockfile in `research/mdparse/oracle`.

## Choices where the references disagree or say nothing

- **Task list HTML.** The GFM specification writes `<input disabled="" type="checkbox">`;
  cmark-gfm writes `<input type="checkbox" disabled="" />`. mdparse writes the
  specification's form; `extensions.txt` is compared with the checkbox tag canonicalized
  (nothing else).
- **Nested `<strong>`.** cmark-gfm (and so the GFM specification) renders `<strong>` inside
  `<strong>` as one; CommonMark does not. That is the `gfm_strong` option, on in `gfm()`.
- **Footnote labels** are the source text between `[^` and `]`, as earlier cmark-gfm
  releases did and as its `extensions.txt` still expects (the pinned code joins only the
  text nodes, which cuts `[^"><b>x</b>]` at the tag), so `[^a&amp;b]` matches
  `[^a&amp;b]:` and labels with markup keep their whole text. `![^1]` is a footnote
  reference after `!` only when footnotes are on.
- **Autolink host names** treat only Unicode punctuation (P*) as invalid, as cmark-gfm does,
  while emphasis uses CommonMark 0.31.2's punctuation (P* and S*).
- **Korean text next to `~` and bare links** (both on in `ai()`, off in `gfm()`). Korean
  writes ranges with one tilde, `14:00~16:00` and `1~3학년`; GFM's `~single~`
  strikethrough strikes the text between two of them. `strikethrough_double_tilde` keeps
  only `~~double~~`, as cmark-gfm's `CMARK_OPT_STRIKETHROUGH_DOUBLE_TILDE` does. GFM bare
  links run to the next space, so `(www.weather.go.kr)에서` links `www.weather.go.kr)에서`.
  With `cjk_autolinks` a bare link ends before a CJK character written right after an ASCII
  character other than `/ ? = & # % + - _ .`, and the usual trimming of an unmatched `)` and
  trailing punctuation then applies: the link is `www.weather.go.kr`, while
  `https://ko.wikipedia.org/wiki/서울_특별시` and `?query=날씨` keep their Korean. Bare email
  addresses already stop at non-ASCII letters.

## Performance

About 15 to 20 MB/s of Markdown to HTML on one core (CommonMark specification text and a
Korean AI-answer-like document), so a typical answer of a few kilobytes takes well under a
millisecond.
