# text-length-limits research

Evidence for the [`text-length-limits`](../../skills/text-length-limits/SKILL.md) skill: what
each language's usual "length" and "cut" calls count, and how far each language's grapheme
API agrees with Unicode. The platform rules (X, SMS, CP949/EUC-KR, database columns) were
checked in the [textmeasure](../../crates/textmeasure) crate and are not repeated here.

| script | what it checks | log |
|---|---|---|
| `units.sh` | one text (`👍🏽한글é` with a combining accent: 4 clusters, 6 code points, 8 UTF-16 units, 17 UTF-8 bytes) through Python, Node.js, Java, Go, Ruby, PHP, Perl and Rust: every length call, the usual cut (`[:n]`, `slice`, `substring`, `substr`, `&s[..n]`) and a cut between clusters | [units.LOG.txt](units.LOG.txt) |
| `cut.sh` | the grapheme-safe cut functions of [reference/languages.md](../../skills/text-length-limits/reference/languages.md) (`cut/`: JavaScript `Intl.Segmenter`, Python `regex`, Java `BreakIterator`, Go `uniseg`, PHP `grapheme_extract`) against `textmeasure fit`: 17 texts × 4 units × every limit 0 to 40 | [cut.LOG.txt](cut.LOG.txt) |
| `graphemes.sh` | the grapheme API most people reach for in each language: Node `Intl.Segmenter`, Python `regex` `\X` and `grapheme`, Java `BreakIterator` and `\X`, Ruby `grapheme_clusters`, Perl `\X`, PHP intl `IntlBreakIterator`, Go `rivo/uniseg`, Rust `unicode-segmentation`. Three tests: 14 texts people type (`samples.txt`), the official `GraphemeBreakTest.txt` of Unicode 17.0 and 18.0, and textmeasure's 15,000-string corpus against Unicode 17.0 | [graphemes.LOG.txt](graphemes.LOG.txt) |

Run from the repository root after `cargo build --release -p textmeasure` (the grapheme run
also needs network access to PyPI, the Go module proxy, crates.io and unicode.org; versions
are pinned in the script):

```sh
PATH=$PWD/target/release:$PATH bash research/text-length-limits/units.sh
PATH=$PWD/target/release:$PATH bash research/text-length-limits/cut.sh
PATH=$PWD/target/release:$PATH bash research/text-length-limits/graphemes.sh
```

## Results (2026-12-09)

- **Every language has a different default unit.** `len`/`length` returns UTF-16 units in
  JavaScript and Java, code points in Python, Ruby and Perl, UTF-8 bytes in Go, Rust and PHP
  `strlen`. Only a grapheme API counts what a reader sees.
- **The usual cut breaks text in three different ways.** JavaScript `slice(0, 3)` and Java
  `substring(0, 3)` keep half of a surrogate pair (`"👍\ud83c"`, `isWellFormed()` false;
  Java's UTF-8 encoder writes it as `?`). Go `s[:6]`, PHP `substr` and Ruby `byteslice`
  return invalid UTF-8, and Rust `&s[..6]` panics. Python `[:5]`, Ruby `[0, 5]`, PHP
  `mb_substr`, Go `[]rune` and Rust `chars().take(5)` stay valid but drop the skin tone or
  the accent (`👍🏽한글e`). Cutting between grapheme clusters (`Intl.Segmenter`,
  `BreakIterator`, `grapheme_substr`, `textmeasure fit`) never does.
- **The cut functions are right.** On 2,788 cuts the JavaScript, Python and PHP functions
  return exactly `textmeasure fit`; Java and Go differ on 43, all on the two texts with
  `क्षि` (their Unicode 15.0 data, below).
- **Grapheme APIs agree on everyday text and differ on Indic conjuncts.** All ten agree on
  the 14 typed texts (accents, skin tones, ZWJ families, flags, tag flags, VS16, keycaps,
  Emoji 15.1 and 16.0, Hangul jamo, Thai, CRLF), except Devanagari `क्षि`: Unicode 15.1 made
  a conjunct one cluster (rule GB9c), and the implementations on Unicode 15.0 or older
  (Java 21, Ruby 3.3, Perl 5.38, Go `uniseg` 0.4.7, Python `grapheme` 0.6.0) count 2.
- **Which Unicode version each implements, measured.** On the official test files: Node 22
  (ICU 78.3) and textmeasure pass all 766 cases of Unicode 17.0; Python `regex` 2026.12.8
  and Rust `unicode-segmentation` 1.14.0 pass all 853 of Unicode 18.0; PHP intl (ICU 74.2)
  passes 756 of 766; the Unicode 15.0 group passes 749 of 766. On the 15,000-string corpus
  (aimed at the rare rules) they differ from Unicode 17.0 on 0 (Node), 540 (`regex`,
  `unicode-segmentation`), 2,196 (PHP), 2,713 (Ruby, Perl, Go), 3,036 (`grapheme`) and
  3,874 (Java) strings.
- **Unicode 18.0 changed the conjunct rule again.** Its new rule 9.3 keeps a conjunct
  linker (a virama such as U+094D, and a few Vedic, Balinese and Zanabazar Square signs)
  with the consonant after it even when no consonant comes before. textmeasure, Node 22 and
  ICU 78 implement 17.0 and pass 843 of the 853 cases of 18.0; all 10 differences are such
  sequences, and the 540 corpus differences of the two 18.0 libraries come from the same
  rule. A count of clusters therefore needs its Unicode version for Indic text.

Not run here: Swift (`String.count` counts grapheme clusters by design, see
[the Swift book](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/stringsandcharacters/#Counting-Characters))
and .NET (`String.Length` is UTF-16 units; `StringInfo.LengthInTextElements` follows UAX #29
since .NET 5,
[breaking change note](https://learn.microsoft.com/en-us/dotnet/core/compatibility/globalization/5.0/uax29-compliant-grapheme-enumeration)).
