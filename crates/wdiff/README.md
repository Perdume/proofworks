# wdiff

Document comparison for Korean text without dependencies, `no_std`, `forbid(unsafe_code)`,
builds for wasm32.

Two versions of a contract, a regulation or a press release: what changed, exactly where, and
whether it is an amount, a date, a period, a ratio or a clause number. Line-based "text compare"
pages mark whole paragraphs; whitespace word diffs glue Korean units and brackets to the number
(`9,400,000원(부가세`). wdiff is the engine of the 안올림 (Anollim) document compare tool (R3-03),
which runs in the browser with nothing uploaded.

```text
$ wdiff 계약서-v1.txt 계약서-v2.txt
    42줄 [기간] 바꿈: 30일 → 60일
   151줄 [금액] 바꿈: 9,400,000원 → 9,900,000원
   223줄 [글자] 바꿈: 계좌 이체로 → 현금으로
바뀐 곳 3곳 (금액 1, 기간 1, 글자 1) · 다시 읽을 글자 35자 (두 판 합계 51,179자)
```

That is the probe that motivated the crate (`research/nondev/probes3/p10_wdiff.py`): 300
clauses, three edits. A line diff makes the reader re-read 317 characters, Python's `difflib` on
whitespace words takes 186 ms and reports `9,400,000원(부가세 → 9,900,000원(부가세`; wdiff takes
3 ms and reports the three changes with their unit and their class.

```rust
use wdiff::{diff, apply, Class, Options};

let d = diff(old, new, &Options::default());
for h in &d.hunks {
    // h.a_range, h.b_range: byte ranges in old and new; h.kind: Insert | Delete | Replace | Move
    // h.class: Amount | Date | Period | Ratio | Clause | Number | Text | Format | Space
    // h.parts: the characters that differ inside a replacement (`4` → `9` in 9,400,000 → 9,900,000)
    // h.pair: the other half of a moved paragraph
}
let s = d.stats();               // changes per kind and class, characters to re-read
assert_eq!(apply(old, &diff(old, new, &Options::EXACT)), new);
```

## How it compares

1. **Tokens that fit Korean** (`tokens`). An eojeol keeps its particles (`을에게`, `이체로`),
   but numbers, the unit after them, brackets and punctuation come apart:
   `금 9,400,000원(부가세 별도)을` → `금` `9,400,000` `원` `(` `부가세` `별도` `)` `을`. A number keeps
   its thousands separators and one decimal point (`3.5`), but a dotted date is three numbers
   (`2026.12.9` → `2026` `.` `12` `.` `9`). Circled item markers (`①`) are tokens of their own.
   White space is not a token; a line break between paragraphs is.
2. **Paragraphs first** (patience): paragraphs that occur once in each version anchor the
   alignment, the gaps between anchors are aligned again, and Myers' algorithm finishes the
   gaps without unique paragraphs.
3. **Moves.** A paragraph left over in the old version that equals one left over in the new
   version elsewhere is a move. So is one that differs in a single place (a clause renumbered
   as it moved: `제2조(해지)` → `제4조(해지)`): its edit is listed in the move's `parts`. Paragraphs
   edited in place are paired first, in order, so they are not taken for moves; a clause with
   the same template but other numbers in several places is not a move.
4. **Tokens between anchors**: patience anchors on tokens, Myers (linear space) for the rest,
   then a cleanup that drops matches that only fragment one change (a single `의` shared by two
   rewritten sentences).
5. **Hunks over bytes.** Between two equal tokens, the bytes of both texts form a hunk when a
   token was deleted or inserted there or the white space differs. A changed number keeps the
   unit and word written with it (`30` → `30일`, `5` → `제5조`); white space both sides share is
   trimmed off the ends.
6. **Classes.** A number's role comes from its neighbours: 원, 만원, 달러, `₩`, `$` → amount;
   `2026. 12. 9.`, `12월 9일`, `2027년`, `15:00`, `9일(목)` → date; `30일 이내`, `3개월`,
   `2년간`, `14영업일` → period; `%`, `퍼센트`, `3분의 2`, `2배` → ratio; `제5조`, `제2항`, `①` →
   clause. A hunk gets the most important role among its numbers (amount, date, period, ratio,
   clause, other number), else words, unless only the way it is written changed (`1,000` →
   `1000`, `05` → `5`, full-width digits, Hangul saved as jamo: format) or only white space
   (space).
7. **Characters**: inside a replacement, a character diff gives `parts`, unless the two sides
   have too little in common for that to help.

| Option | Default | |
|---|---|---|
| `ignore_space` | true | spacing-only changes are left out (counted in `ignored_space`) |
| `ignore_number_format` | false | number-format-only changes are left out (`ignored_format`) |
| `ignore_line_breaks` | false | a single line break is a space; paragraphs end at blank lines (text copied out of a PDF) |
| `moves` | true | moved paragraphs are moves, not a deletion and an insertion |
| `chars` | true | character detail in `parts` |

The diff is always exact underneath: the two ignore options only drop hunks of the classes
`Space` and `Format`, so `diff(a, b, defaults)` is `diff(a, b, EXACT)` without its `Space`
hunks, and with `Options::EXACT`, `apply(a, &diff) == b` byte for byte.

`json::diff_json(a, b, &d)` renders a diff for the command line tool and for the browser:
byte offsets (`a`, `b`) and UTF-16 offsets (`a16`, `b16`) for JavaScript strings, line numbers,
old and new text, Korean class labels, parts and move pairs, and the stats.

## How it is checked

`make verify` (no network, about 30 s on 4 vCPU from a cold build):

- **Properties over 4,500 random revisions**: 3,000 of contract-like documents with random
  words, and 1,500 of the probe's templated clauses (every paragraph alike but for its
  numbers, the hard case for paragraph similarity). Edits: word insertions, deletions and
  replacements, changed amounts, dates, periods, ratios, clause numbers and counts, inserted
  and deleted paragraphs, paragraphs moved over at least three others with and without an
  edit, spacing-only changes. Checked: `apply(a, diff(a, b, EXACT)) == b`; hunks sorted and
  disjoint on both sides, the text between hunks equal, kinds consistent, parts inside their
  hunk, move halves linked; the defaults equal the exact diff minus its spacing hunks;
  **recall 100%** (every edit lies in a reported hunk, 11,868 of 11,868), every changed number
  gets its class (3,409 of 3,409), every moved paragraph is reported as a move with its edit
  (3,585 of 3,585); **precision**: every reported hunk matches an edit (the only allowance: a
  deleted and an inserted templated clause that differ in one place may be read as one
  edited move, 48 times in 1,500 documents). 300 re-wrapped paragraphs compare equal with
  `ignore_line_breaks`.
- **75 classification fixtures** (`tests/data/classify.tsv`): amounts (`5천만 원`,
  `금 일천만원정`, `USD 12,000`, `1조원`), dates (dotted, dashed, `매월 25일`, `9일(목)`, `15:00`,
  `2026년도`), periods, ratios (`3분의 2`, `30％`), clauses (`제3조제1항`, `①`, `제12조의2`),
  counts, words, formats (NFD Hangul, full-width digits) and spacing.
- **The probe**: 300 clauses, 3 edits, exactly 3 hunks with their lines and classes.
- **Fuzz**: 20,000 random text pairs over the characters that trip tokenizers (every kind of
  white space and line break including `\r\n`, U+2028, U+3000, zero-width space, BOM;
  combining marks, conjoining jamo, emoji with skin tones and joiners, keycaps, full-width
  digits and commas, item markers, brackets) under six option sets: no panic, every
  structural property, tokens cover every visible character.
- **Speed**: 100 pages (180,000 characters, 2,541 paragraphs) with 60 edits and 5 moves in
  about 25 ms; 400 pages in about 105 ms (4.5× for 4× the text); seven adversarial inputs
  (unrelated documents, reversed paragraphs, 100 pages without a line break, one sentence
  3,000 times, one token 60,000 times, an alternating pair shifted by one, the probe's
  template at 100 pages) each under 0.2 s. Myers runs in linear space with a cap on the edit
  distance and a work budget, every recursion is an explicit stack (no stack overflow in
  wasm), and past the budget a gap is reported as replaced: still exact, only coarser.
- Command line tool, doc and unit tests; `no_std` and wasm32 builds; no `unsafe`.

`make verify-full` adds the probe re-run from its own Python code through the command line
tool (`research/wdiff/p10_check.py`, with Python `difflib` timed), 3,000 random revisions made
in Python and replayed on the JSON's UTF-16 offsets (`research/wdiff/json_check.py`: what the
browser reads, with characters outside the BMP so UTF-16 and code-point offsets differ),
300,000 fuzz cases and 1,000 pages.

## Command line

```text
wdiff OLD NEW          the changes, one per line: line, what changed, old → new
wdiff tokens FILE      the tokens of FILE

--json                 one line: input, ok, findings (one per class of change, as in
                       CLI.md), then stats and hunks: byte and UTF-16 offsets, classes, parts
--summary              counts only
--key-terms            only amounts, dates, periods, ratios and clause numbers
--exact                also spacing changes
--numbers              ignore how a number is written (1,000,000 = 1000000)
--ignore-line-breaks   a single line break is a space (text from a PDF)
--no-moves, --no-chars
```

Exit status 0 when nothing changed, 1 when something did, 2 on a usage error or an unreadable file. `-h`, `--help`, `-V`, `--version` and `--` follow the repository's [command-line conventions](../../CLI.md).

## Limits

- Plain text. Getting the text out of .docx, .hwpx and .odt is `doctext`'s job (R3-02); the
  app puts the two together.
- Classes come from the words around a number, not from understanding the sentence:
  `3주` is a period, `100주` a count of shares; `101호` reads as an item number.
- A paragraph that moved and was edited in more than one place is a deletion and an insertion.
