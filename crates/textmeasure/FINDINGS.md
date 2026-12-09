# Findings

What the oracle runs found, with the commands that reproduce each number.
Machine: Node 22.23.5 (ICU 78.3, Unicode 17.0), Python 3.13.18 with
`wcwidth` 0.8.3 (the last release on Unicode 17.0; PyPI), glibc 2.39 (Ubuntu),
Chromium 158.0.8127.88 (Playwright), Unicode 17.0.0 data pinned in
`research/textmeasure/SOURCES.sha256`. Platform units (findings 4 to 8):
twitter-text 3.1.0 with twemoji-parser 11.0.2, sms-segments-calculator 1.3.1
and split-sms 0.1.7 (npm, `research/textmeasure/platforms/package-lock.json`),
MySQL 8.4.13, PostgreSQL 17.12, SQL Server 2022 CU28 (16.0.4335.5) and Oracle
AI Database 26ai Free 23.26.4 (Docker images pinned by digest in
`research/textmeasure/platforms/db/images.txt`).

| # | Finding | Where | Kind | Inputs affected |
|---|---------|-------|------|-----------------|
| 1 | glibc `wcwidth(3)` calls 9,990 assigned characters unprintable and sizes 612 more differently | glibc 2.39 against Unicode 17.0 / `wcwidth` 0.8.3 | version skew and rule differences | 10,602 assigned code points |
| 2 | A `<textarea maxlength=N>` accepts N UTF-16 units counting each line break as 1, and the form submits each line break as CRLF | Chromium 158 (HTML Standard behaviour) | standards gap (by design) | any text with line breaks |
| 3 | `Intl.Segmenter` (ICU 78) and UAX #29 agree | Node 22 | agreement | 0 of 615,000 strings differ |
| 4 | twitter-text's weighted length and textmeasure's `x` agree, and a longer prefix of a post can weigh less | twitter-text 3.1.0 | agreement; consequence for cutting | 0 of 44 conformance cases and 48,000 strings differ |
| 5 | SMS part counts depend on whether parts may end inside a grapheme cluster | sms-segments-calculator 1.3.1, split-sms 0.1.7 | method difference | Twilio: 0 of 48,000 differ; split-sms: 262 of 48,000 |
| 6 | Python's `euc_kr` writes 8,822 Hangul syllables as 8-byte sequences that other EUC-KR readers show as four jamo | CPython 3.13, glibc 2.39 iconv, WHATWG decoder | interoperability | every text with one of those syllables |
| 7 | A form on an EUC-KR page sends `&#N;` for characters CP949 lacks (9 bytes for most emoji) | Chromium 158 (HTML Standard behaviour) | standards behaviour | emoji, most symbols, accented Latin |
| 8 | `VARCHAR(n)` counts four different units, and three servers drop trailing blanks past `n` instead of failing | MySQL 8.4, PostgreSQL 17, SQL Server 2022, Oracle 26ai | measured server behaviour | 6,592 inserts; model differences: 0 |

`textmeasure::width` and Python `wcwidth` 0.8.3's `wcswidth` give different
results on 1,627 of the 15,000 recorded strings, every one of them containing a
ZWJ outside an emoji sequence or a repeated VS15 (README, "The width model");
`compat::wcswidth` matches the library on all of them.

## 1. glibc wcwidth(3) against Unicode 17.0

`make survey` runs `research/textmeasure/oracle/glibc_wcwidth.c` over every
scalar value in the `C.UTF-8` locale and compares with wcwidth 0.8.3 (which
`char_width` equals exactly):

```
code points where glibc wcwidth(3) and wcwidth 0.8.3 differ: 825332
  of them assigned in Unicode 17.0: 10602 (9990 that glibc calls unprintable, -1)
  glibc -1  wcwidth  2  Lo    4462  e.g. U+187F8 U+187F9 U+187FA U+187FB
  glibc -1  wcwidth  1  Lo    4365  e.g. U+088F U+0C5C U+0CDC U+105C0
  glibc -1  wcwidth  1  So     813  e.g. U+2427 U+2428 U+2429 U+2B96
  glibc  1  wcwidth  0  Mc     448  e.g. U+0903 U+093B U+093E U+093F
  glibc  1  wcwidth  2  So     127  e.g. U+2630 U+2631 U+2632 U+2633
  glibc  1  wcwidth  2  No      23  e.g. U+1D360 U+1D361 U+1D362 U+1D363
  glibc  2  wcwidth  1  No       8  e.g. U+3248 U+3249 U+324A U+324B
  glibc  2  wcwidth  0  Lo       1  e.g. U+3164
  ...
```

(The 814,730 unassigned code points are -1 in glibc and 1 or 2 in wcwidth by
design.) The 9,990 are characters newer than glibc 2.39's tables; C programs
that use `wcwidth` (column alignment in `ls`, `less`, many TUIs) treat them as
unprintable. Of the 127 symbols glibc sizes 1 and wcwidth 2, 101 became East
Asian Wide in Unicode 16 (Yijing trigrams U+2630..U+2637 and digrams
U+268A..U+268F, Tai Xuan Jing U+1D300..U+1D356; Neutral in 15.1) and 26 are the
regional indicators, which wcwidth sizes 2 because terminals draw them wide.
Spacing marks (Mc) are 1 cell in glibc and 0 alone in wcwidth. U+3164 HANGUL
FILLER, the invisible "blank" Hangul letter used for empty-looking user names,
is 2 cells in glibc and 0 in wcwidth.

## 2. maxlength counts LF, the form sends CRLF

`research/textmeasure/probes/form_crlf.js` types `a`, Enter, `bcd` into a
`<textarea maxlength=3>` and then submits `a\nb`:

```
typed with maxlength=3 -> ["a\nb",3,3,false]
submitted "a\nb" -> got:t=a%0D%0Ab
```

The field stops at 3 UTF-16 units with the line break counted once (`value` is
`"a\nb"`), and the server receives `a\r\nb`, 4 characters. A server that checks
the same limit rejects text the browser allowed, once per line break.
`textmeasure` reports `line_breaks` for this reason.

## 3. Intl.Segmenter agrees with UAX #29

Node 22's `Intl.Segmenter` (ICU 78.3) splits all 15,000 recorded strings and
600,000 fresh ones (`make verify-full`, seeds 101, 202, 303) exactly as
`textmeasure::graphemes`, which also passes all 766 cases of
`GraphemeBreakTest.txt`. ICU applies no tailoring to the default grapheme
rules here, including GB9c (Indic conjuncts, Unicode 15.1+).

## 4. X weighted length

`make oracle-drift.textmeasure` re-derives `tests/data/x_conformance.txt` from
twitter-text's `conformance/validate.yml` at the v3.1.0 tag (the 44 cases of
the three weighted-length sections) and `tests/data/x_twitter_text.txt` from
`parseTweet` on the 8,000 strings of `platform_corpus.jsonl`;
`make platforms-live` adds 2 x 20,000 fresh strings (seeds 131, 232). On all
of them `x::Counter::parse` gives the same `weightedLength`, `valid`,
`permillage` and `validRangeEnd`.

Because a URL weighs 23 once it is complete, weight does not grow with the
text: `Read this: https://example.co` (11 + 23) weighs 34 and
`Read this: https://example.c` weighs 28. A tool that cuts a post by adding
characters until the limit, or by binary search on the weight, can stop
inside a URL and post a broken link that still fits. `fit` with `Unit::X`
searches the prefixes themselves and never ends inside a URL of the whole
text (README, "Platform lengths"); `tests/platforms.rs` compares it with
weighing every cluster boundary of 600 corpus strings at 11 limits.

## 5. SMS parts: grapheme clusters or code points

```
sms: 8000 texts; encoding and units equal for both; segments differ from twilio on 0 (same clusters) + 0 (its older grapheme rules cut elsewhere), from split-sms on 47
sms: 20000 texts; ... from split-sms on 102     (make platforms-live, seed 131)
sms: 20000 texts; ... from split-sms on 113     (seed 232)
```

Both calculators and textmeasure agree on the encoding (GSM-7 or UCS-2) and
the length in septets or UTF-16 units of every string. Twilio's calculator
and textmeasure end parts between grapheme clusters, so an emoji sequence or
an accented letter is never split across two messages; split-sms ends parts
between code points. For a UCS-2 text of 131 units made of emoji sequences,
split-sms counts 2 parts (67 + 64) and the other two 3, because the second
cut must move back to the start of a cluster. Twilio's calculator uses an
older grapheme segmentation (grapheme-splitter) that cuts 320 of the 8,000
recorded texts differently from Unicode 17.0, but on none of them does the
part count change.

## 6. Python's euc_kr and the 8,822 missing syllables

KS X 1001 has 2,350 of the 11,172 Hangul syllables. CPython's `euc_kr` codec
writes each of the other 8,822 as the 8-byte KS X 1001 composition sequence
(a filler and three jamo):

```
>>> '똠'.encode('euc_kr')
b'\xa4\xd4\xa4\xa8\xa4\xc7\xa4\xb1'
>>> '똠'.encode('euc_kr').decode('cp949')
'ㅤㄸㅗㅁ'
$ printf '똠' | iconv -f UTF-8 -t EUC-KR       # glibc 2.39: refuses (exit 1)
$ iconv -f EUC-KR -t UTF-8 < bytes-from-python # ㅤㄸㅗㅁ
```

`new TextDecoder('euc-kr')` (Node 22, the WHATWG decoder browsers use) also
reads `ㅤㄸㅗㅁ`. A text that Python stored as "EUC-KR" therefore shows as
loose jamo everywhere else, and takes 8 bytes per syllable instead of 2.
textmeasure's `euc_kr` treats these syllables as missing (strict KS X 1001)
and `cp949` counts them as 2 bytes; `tests/platforms.rs` checks both against
CPython on every corpus string, with the 8-byte sequences accounted for.

## 7. EUC-KR forms send character references

`research/textmeasure/probes/form_euckr.js` submits a `<textarea>` from a page
labelled `EUC-KR` in Chromium and percent-decodes what the server receives:

```
AC00            2   "°¡"            가
1F600           9   "&#128512;"     😀
00E9            6   "&#233;"        é (CP949 has no é)
0065 0301       7   "e&#769;"
1F44D 1F3FD    18   "&#128077;&#127997;"
0061 000A 0062  4   "a\r\nb"
```

Characters outside CP949 (the WHATWG `euc-kr` encoding) become decimal
character references, so a field limited to N bytes on the server receives up
to 10 bytes per such character, and the text arrives as `&#128512;` unless the
server decodes references. `legacy::form_bytes` matches Chromium on these 18
texts and on 400 corpus strings (`tests/data/form_chromium.txt`).

## 8. VARCHAR(n) in four databases

`make db-oracle` starts the four servers pinned in
`research/textmeasure/platforms/db/images.txt`, inserts 824 cases
(`cases.py`: lengths 1 to 10 and 2,000, around each unit's limit, with
spaces, tabs, line breaks, NUL, emoji, astral characters, noncharacters and
combining sequences) into eight column types, and records what each stored:

```
stored 1423   kept (trailing blanks dropped) 606   null 18
errors: ORA-12899 1953, SQL Server 2628 1265, MySQL 1406 526, MySQL 1366 319,
        PostgreSQL 22001 417, PostgreSQL 22021 65
```

`column::insert` reproduces all 6,592 results. The same two emoji, `😀😀`, fit
`VARCHAR(2)` in MySQL utf8mb4, PostgreSQL and Oracle `VARCHAR2(2 CHAR)`, and
fail in SQL Server `nvarchar(2)` (4 UTF-16 units), Oracle `VARCHAR2(2 BYTE)`
and `NVARCHAR2(2)`, and in MySQL utf8mb3 (no 4-byte characters). For text
past `n`, MySQL drops trailing space, tab, LF, VT, FF and CR (with Note 1265),
PostgreSQL and SQL Server only U+0020, Oracle nothing: `abc` followed by a
tab and a line break goes into a MySQL `VARCHAR(3)` as `abc` and fails in the
other three. Oracle `VARCHAR2(2000 CHAR)` stores 1,333 three-byte characters
(3,999 bytes) and rejects 1,334 (4,002 bytes): character semantics still stop
at 4,000 bytes. Oracle stores the empty string as NULL.
