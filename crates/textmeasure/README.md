# textmeasure

How long is this text? It depends on who counts, and language models cannot
count characters at all. `textmeasure` counts exactly, in every unit at once,
with Unicode 17.0 tables built in. Zero dependencies, `#![no_std]` + `alloc`,
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`.

```console
$ textmeasure '👨‍👩‍👧 가족'
text         "👨‍👩‍👧 가족"
utf8         25    bytes (Rust/Go len, MySQL LENGTH, Content-Length)
utf16        11    code units (JavaScript .length, HTML maxlength, Java, C#)
code_points  8     (Python len, PostgreSQL char_length, MySQL CHAR_LENGTH)
graphemes    4     characters as a reader sees them
width        7     terminal cells
```

| Unit | Who counts this way |
|---|---|
| `utf8`: UTF-8 bytes | Rust `str::len`, Go `len`, Python `len(s.encode())`, MySQL `LENGTH`, HTTP `Content-Length` |
| `utf16`: UTF-16 code units | JavaScript `.length`, HTML [`maxlength`](https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#attr-fe-maxlength) ([length](https://infra.spec.whatwg.org/#string-length) = code units), Java/C# `String.length`, SQL Server `nvarchar(n)` |
| `code_points`: Unicode scalar values | Python `len`, Rust `chars().count()`, PostgreSQL `char_length`, MySQL `CHAR_LENGTH` |
| `graphemes`: extended grapheme clusters ([UAX #29](https://www.unicode.org/reports/tr29/)) | what a reader counts, `Intl.Segmenter`, Swift `String.count` |
| `width`: terminal cells | `wcwidth`, column alignment in a terminal |

## How it is checked

| What | Oracle | Result |
|---|---|---|
| grapheme clusters | official Unicode 17.0 [`GraphemeBreakTest.txt`](https://www.unicode.org/Public/17.0.0/ucd/auxiliary/GraphemeBreakTest.txt) | 766 of 766 cases |
| grapheme clusters | Node 22 `Intl.Segmenter` (ICU 78.3, Unicode 17.0) | 15,000 recorded strings + 600,000 fresh ones in `verify-full`: 0 differences |
| width of one code point | Python [`wcwidth`](https://pypi.org/project/wcwidth/) 0.8.3 (last release on Unicode 17.0) | all 1,112,064 scalar values, both `ambiguous_width` settings, alone and in 8 more contexts (VS16, VS15, after a letter, between consonants, after a virama, before a skin tone, before ZWJ, after a regional indicator): 0 differences |
| width of a string | Python `wcwidth.wcswidth` 0.8.3 | `compat::wcswidth` (narrow, wide and controls-removed) on 15,000 recorded + 600,000 fresh strings: 0 differences; `width` differs only on strings with a ZWJ or VS15 (checked for every difference) |
| tables | regenerated from the pinned UCD files (`research/textmeasure/SOURCES.sha256`) | byte-identical (`make tables-check`) |

The generated strings (`research/textmeasure/oracle/corpus.py`) concentrate on
where the rules are delicate: Hangul jamo sequences, Indic conjuncts (GB9c,
viramas, nukta, ZWJ/ZWNJ), prepend and spacing marks, emoji with skin tones,
VS15/VS16, ZWJ and keycaps, flags and tag sequences, controls, format and bidi
characters, and uniformly random code points. `make oracle-drift.textmeasure`
(repository root) reinstalls the pinned oracles and re-derives every recorded
file byte for byte.

## Command line

```sh
cargo install --git https://github.com/Perdume/proofworks textmeasure
```

```console
$ textmeasure graphemes "e$(printf '\u0301')👍🏽🇰🇷क्षि"
   1  "é"            w1   U+0065 U+0301
   2  "👍🏽"           w2   U+1F44D U+1F3FD
   3  "🇰🇷"           w2   U+1F1F0 U+1F1F7
   4  "क्षि"           w2   U+0915 U+094D U+0937 U+093F

$ textmeasure scan "pay$(printf '\u200b')pal"; echo "exit=$?"
invisible          U+200B ZERO WIDTH SPACE: invisible character (index 3, utf16 3, byte 3)
exit=1

$ textmeasure fit --unit utf16 --max 5 '가나다👍🏽라'; echo "exit=$?"
가나다
exit=1

$ textmeasure --json --unit utf16 --max 3 abcd
{"input":"abcd","ok":false,"utf8":4,"utf16":4,"code_points":4,"graphemes":4,"width":4,"width_ignoring_controls":4,"line_breaks":0,"hidden":0,"limit":{"unit":"utf16","max":3},"findings":[{"rule":"textmeasure/over-limit","severity":"high","message":"utf16 4 is over 3 by 1","unit":"utf16","max":3,"length":4}]}
```

- `count` (the default): every unit; `--unit U --max N` exits 1 when a text is
  over the limit. Line breaks are reported because a browser submits each one
  as CRLF: a `<textarea maxlength=100>` accepts 100 UTF-16 units with LF, and
  the server receives more (FINDINGS.md, finding 2).
- `graphemes`: each cluster with code points, offsets (`--json`) and width.
- `scan`: characters a reader cannot see or that change what they see, with
  their position as a byte offset, a Python index and a JavaScript index. Kinds:
  `bidi` (Trojan Source), `tag` (invisible ASCII hidden in tag characters,
  decoded as `hidden tag text`), `variation_selector`, `invisible` (zero width
  space, joiners, soft hyphen, BOM, Hangul fillers, ...), `control`, `space`
  (no-break, ideographic, en/em, line separator, ...), `private_use`,
  `noncharacter`, `unassigned`. Emoji parts are not reported: a ZWJ that joins
  two emoji, VS15/VS16 after a character that has that variation sequence, and
  the tags of a flag tag sequence (U+1F3F4, 1 to 7 tags `a-z0-9`, U+E007F).
  Exit 1 if anything is found.
- `fit --unit U --max N`: the longest start of the text that fits, cut between
  grapheme clusters (never inside an emoji, an accented letter, a Hangul
  syllable written as jamo, or a conjunct). Exit 1 if it had to cut.

Input: each argument is one text, exactly as given. Without arguments, `-f
FILE` (repeatable, `-` for stdin) or standard input is one text, line breaks
included (`echo` adds one; use `printf '%s'` or an argument), and `--lines`
makes every non-blank line a text. `--ambiguous-wide` counts East Asian
Ambiguous characters (`①`, `★`, `°`, Greek, Cyrillic, box drawing) as two
cells, as CJK terminals and fonts do. `--json` writes one object per text per
line. Exit status 0 ok, 1 over the limit / found / cut, 2 usage or I/O error.

## Library

```rust
use textmeasure::{fit, measure, scan, Options, Unit};

let o = Options::default();
let m = measure("한글👍🏽", &o);
assert_eq!((m.utf8, m.utf16, m.code_points, m.graphemes, m.width), (14, 6, 4, 3, Some(6)));

let s = "가나다👍🏽라";
assert_eq!(&s[..fit(s, Unit::Utf16, 5, &o).end], "가나다");

assert_eq!(scan("pay\u{200B}pal").len(), 1);
```

`graphemes`, `grapheme_count`, `grapheme_boundaries`, `length(s, unit)`,
`char_width`, `width`, `width_ignoring_controls`, `scan`, `kind_of`,
`hidden_tag_text`, `name` (Unicode names of the characters `scan` reports, and
of ASCII), `compat::wcswidth`, `UNICODE_VERSION`. `Unit` is `#[non_exhaustive]`
so platform units (X/Twitter weighted length, SMS segments, CP949 bytes,
database columns) can join it.

## The width model

Per code point, `char_width` is exactly Python `wcwidth` 0.8.3: `None` for
C0/C1 controls (NUL is 0), 0 for combining and enclosing marks, format
characters, Default_Ignorable code points, Hangul medial vowels and final
consonants, and (alone) spacing marks; 2 for East Asian Wide and Fullwidth,
regional indicators, and, with `ambiguous_wide`, East Asian Ambiguous; 1
otherwise.

For strings, `width` runs wcwidth's `wcswidth` state machine: a grapheme
cluster is at most 2 cells, VS16 widens a narrow emoji-capable base, VS15
narrows a wide one, a spacing mark makes its cluster 2 cells, a virama joins
the next consonant into the same cluster, the second regional indicator of a
pair and a skin tone after an emoji add nothing, and an emoji ZWJ sequence is
one 2-cell cluster. It differs from wcwidth 0.8.3's `wcswidth` in two places: the
character after a ZWJ joins the ZWJ's cluster only in an emoji ZWJ sequence
(UAX #29 GB11; any other ZWJ is zero-width by itself), and VS15 narrows a
character at most once. `compat::wcswidth` returns exactly what wcwidth 0.8.3
returns, to predict what a Python program using that library computes.

Terminals differ in what they actually draw, mostly for emoji sequences and
complex scripts; the model is what wcwidth-based programs (and terminals that
follow Unicode's width properties) assume, not a rendering of any one
terminal.

## Gates

```sh
make verify        # < 60 s: unsafe audit, no_std, wasm32, tests, conformance, selftest, speed floor
make verify-full   # + tables regenerated and diffed, 3 x 200,000 fresh strings through Node and Python
make survey        # FINDINGS.md finding 1 (glibc)
```

Speed (one core, `textmeasure bench`): graphemes about 400 MB/s, width about
400 MB/s, every unit at once about 120 MB/s, scan about 200 MB/s.
