# textmeasure

How long is this text? It depends on who counts, and language models cannot
count characters at all. `textmeasure` counts exactly, in every unit at once,
with Unicode 17.0 tables built in, and as platforms count: X (Twitter)
weighted length, SMS messages, CP949 and EUC-KR bytes, and what an `INSERT`
into each database's `VARCHAR(n)` does. No external dependencies (it reuses
two crates of this repository: [hanenc](../hanenc) for the CP949 tables and
NFC, [globdiff](../globdiff)'s JavaScript regular expression engine for
twitter-text's expressions), `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`,
builds for `wasm32-unknown-unknown`.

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
{"input":"abcd","ok":false,"utf8":4,"utf16":4,"code_points":4,"graphemes":4,"width":4,"width_ignoring_controls":4,"line_breaks":0,"hidden":0,"limit":{"unit":"utf16","max":3,"length":4},"findings":[{"rule":"textmeasure/over-limit","severity":"high","message":"utf16 4 is over 3 by 1","unit":"utf16","max":3,"length":4}]}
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
  syllable written as jamo, or a conjunct) and before a character the unit
  cannot count (`stopped_at` in JSON). Exit 1 if it had to cut.
- `platforms`: every platform length of the text (next section).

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
of ASCII), `compat::wcswidth`, `UNICODE_VERSION`; for platforms the modules
`x`, `sms`, `legacy` and `column`, and `Unit::X`, `Unit::Sms`, `Unit::Cp949`,
`Unit::EucKr`, `Unit::Column(_)` in `length` and `fit`.

## Platform lengths

```console
$ textmeasure platforms 'Hi 😀 https://example.com 똠'
text                   "Hi 😀 https://example.com 똠"
x                      32 weighted of 280 (1 URL at 23, 1 emoji at 2)
sms                    UCS-2 27 UTF-16 units, 1 message of up to 70 (not in GSM: U+1F600 U+B620)
cp949                  - lacks U+1F600; a form on an EUC-KR page sends 35 bytes (&#N; for those)
euc_kr                 - lacks U+1F600, U+B620
mysql_utf8mb4          26 characters: fits MySQL VARCHAR(26) CHARACTER SET utf8mb4
mysql_utf8mb3          26 characters; cannot store U+1F600
postgres               26 characters: fits PostgreSQL varchar(26)
sqlserver_nvarchar     27 UTF-16 units: fits SQL Server nvarchar(27)
sqlserver_varchar_utf8 31 bytes: fits SQL Server varchar(31) _UTF8 collation
oracle_byte            31 bytes: fits Oracle VARCHAR2(31 BYTE)
oracle_char            26 characters: fits Oracle VARCHAR2(26 CHAR)
oracle_nvarchar2       27 UTF-16 units: fits Oracle NVARCHAR2(27)

$ textmeasure fit --unit x --max 30 'Read this: https://example.com/a/very/long/path ok'
Read this: 
$ textmeasure --unit sqlserver_nvarchar --max 3 '😀😀' | tail -1
limit        OVER  sqlserver_nvarchar 4 is over 3 by 1: SQL Server nvarchar(3) fails with Msg 2628: String or binary data would be truncated
```

Each unit works with `count --unit U --max N` (exit 1 when over, or when the
`INSERT` would fail) and `fit --unit U --max N`; `--max` defaults to 280 for
`x` and to 1 message for `sms`.

| Unit | Rule | Checked against |
|---|---|---|
| `x` | twitter-text 3.1.0 `parseTweet` (`configs.version3`): NFC first; code points U+0000..U+10FF and three punctuation ranges (U+2000..U+200D, U+2010..U+201F, U+2032..U+2037) weigh 1, everything else 2 (Hangul, CJK, kana); every URL 23 however long (TLD list, domains without `https://`, t.co); every emoji sequence twemoji-parser 11.0.2 knows 2; at most 280; U+FFFE, U+FEFF, U+FFFF make a post invalid | the 44 weighted-length cases of twitter-text's conformance suite (tag v3.1.0); the npm package on 8,000 recorded and 40,000 fresh strings: 0 differences |
| `sms` | GSM 03.38: a basic character is 1 septet, an extension character (`^ { } \ [ ~ ] \|`, euro sign, form feed) 2; 160 septets in one message, 153 per part. One character outside GSM makes it UCS-2: 70 UTF-16 units, 67 per part. Parts end between grapheme clusters | Twilio's sms-segments-calculator 1.3.1: encoding, units and parts equal on 48,000 strings; split-sms 0.1.7: encoding and units equal (finding 5) |
| `cp949` | CP949 (Unified Hangul Code), the WHATWG `euc-kr` encoder browsers use for pages labelled EUC-KR: ASCII 1 byte, every other character it has 2 | CPython `cp949` on 48,000 strings: 0 differences; `legacy::form_bytes` (what a form submits, `&#N;` for missing characters) against Chromium on 418 texts (finding 7) |
| `euc_kr` | strict KS X 1001: 2,350 Hangul syllables (`똠`, `햏`, `뷁` and 8,819 more are missing) | CPython `euc_kr`, which writes the missing syllables as 8-byte sequences (finding 6) |
| columns | below | MySQL 8.4.13, PostgreSQL 17.12, SQL Server 2022 CU28, Oracle AI Database 26ai Free 23.26.4: 824 cases inserted into all 8 column types, 6,592 results, 0 differences |

| Column (`--unit`) | `n` counts | Past `n` but dropped without error | Rejected |
|---|---|---|---|
| MySQL `VARCHAR(n)` utf8mb4 (`mysql_utf8mb4`) | code points | trailing space, tab, LF, VT, FF, CR | longer: 1406 |
| MySQL `VARCHAR(n)` utf8mb3 (`mysql_utf8mb3`) | code points | same | a character outside the BMP within the first `n`: 1366; longer: 1406 |
| PostgreSQL `varchar(n)` (`postgres`) | code points | trailing U+0020 | NUL anywhere: 22021; longer: 22001 |
| SQL Server `nvarchar(n)` (`sqlserver_nvarchar`) | UTF-16 code units (an emoji is 2) | trailing U+0020 | longer: 2628 |
| SQL Server `varchar(n)` with a `_UTF8` collation (`sqlserver_varchar_utf8`) | UTF-8 bytes | trailing U+0020 | longer: 2628 |
| Oracle `VARCHAR2(n BYTE)` (`oracle_byte`) | UTF-8 bytes (AL32UTF8) | nothing | longer: ORA-12899 |
| Oracle `VARCHAR2(n CHAR)` (`oracle_char`) | code points, and never more than 4,000 bytes | nothing | longer: ORA-12899 |
| Oracle `NVARCHAR2(n)` (`oracle_nvarchar2`) | UTF-16 code units (AL16UTF16) | nothing | longer: ORA-12899 |

Oracle stores `''` as `NULL`. MySQL in a non-strict `sql_mode` and an
explicit `CAST(... AS varchar(n))` in PostgreSQL cut instead of failing; those
are not modelled. `count` reports a drop as a `low` finding and `NULL` as a
`medium` one, with `ok` true; a failing `INSERT` is `high` and exits 1.

X weighs a prefix by its own parse, and a longer prefix can weigh less (a URL
becomes 23 once complete), so `fit` for `x` is a search, not a running sum:
binary search over the ASCII spaces (nothing carries over a space), then
inside the word. It never ends inside a URL of the whole text, and on every
corpus string of up to 300 bytes it returns the same cut as weighing every
cluster boundary one by one. twitter-text's own expressions are generated into
`src/x_tables.rs` from the pinned npm package (`make x-tables`) and run in
globdiff's JavaScript regular expression engine, so URL detection is the
library's, not a rewrite. One core: weighing a 280-character post takes 0.03
to 0.12 ms, cutting one 0.2 to 0.4 ms, compiling the expressions about 3 ms
(once per process with `std`).

```rust
use textmeasure::column::{insert, Column, Outcome};
use textmeasure::legacy::{bytes, Legacy};
use textmeasure::sms::{sms, Encoding};
use textmeasure::x::Counter;

let x = Counter::default(); // compile once, reuse
assert_eq!(x.parse("Hi http://test.co").unwrap().weighted_length, 26);
assert_eq!(sms(&("a".repeat(159) + "😀")).segments, 3); // UCS-2: 161 units
assert_eq!(bytes("똠", Legacy::Cp949), Some(2));
assert_eq!(bytes("똠", Legacy::EucKr), None);
assert_eq!(insert("😀😀", Column::SqlServerNvarchar, 3).outcome, Outcome::TooLong);
assert_eq!(insert("abc  ", Column::Postgres, 3).outcome, Outcome::Trimmed { kept: 3 });
```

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

## Known limitations

- **Unicode 17.0, not 18.0.** The tables and grapheme rules are Unicode 17.0, the
  version of the oracles (Node 22, ICU 78). Unicode 18.0 (September 2026) adds rule 9.3,
  which keeps a conjunct linker (a virama such as U+094D, and a few Vedic, Balinese and
  Zanabazar Square signs) with the consonant after it even when no consonant comes before:
  on 18.0's `GraphemeBreakTest.txt` textmeasure passes 843 of 853 cases, and all 10
  differences are such sequences. Libraries already on 18.0 (Python `regex` 2026.12.8,
  Rust `unicode-segmentation` 1.14.0) can count fewer clusters in Indic text
  ([measurements](../../research/text-length-limits/README.md)). Emoji, Hangul, accents
  and every other unit are unaffected.

## Gates

```sh
make verify          # < 60 s: unsafe audit, no_std, wasm32, tests, conformance, selftest, speed floor
make verify-full     # + tables regenerated and diffed, 3 x 200,000 fresh strings through Node and Python,
                     #   2 x 20,000 through twitter-text, both SMS calculators and CPython's codecs
make survey          # FINDINGS.md finding 1 (glibc)
make x-tables        # regenerate src/x_tables.rs from twitter-text (npm ci of the pinned lock file)
make db-oracle       # re-insert every case into the four databases (Docker, images pinned by digest)
```

Speed (one core, `textmeasure bench`): graphemes about 400 MB/s, width about
400 MB/s, every unit at once about 120 MB/s, scan about 200 MB/s.
