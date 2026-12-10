---
name: text-length-limits
description: Counts and cuts text with proofkit textmeasure instead of estimating, and names the unit of every number - UTF-8 bytes, UTF-16 code units (JavaScript .length, HTML maxlength, Java, C#, SQL Server nvarchar), code points (Python len, PostgreSQL and MySQL VARCHAR), grapheme clusters (what a reader sees), terminal width, X weighted length, SMS parts, Korean SMS and CP949/EUC-KR bytes, and what each database column accepts. Use when writing or reviewing input length validation (maxlength, .length, len, max_length, VARCHAR(n), byte limits), truncating or previewing text that can hold emoji, Hangul, accents or combining marks, changing a text column's database or type, or when the user asks how many characters or bytes a text is, why the browser and the server disagree about a length, or whether a message fits a post or an SMS. Also for Korean requests such as 글자 수 세 줘, 몇 바이트야, 문자 90바이트, 단문 장문, 바이트 제한, 글자수 자르기, 생기부 바이트.
---

# Text length limits

A language model reads tokens, not characters. It cannot count the characters of a text
reliably, and a confident guess is often off by several. So:

- **Never state a length you did not measure with a tool.** Not for a short text, not "about".
- **Never state a length without its unit.** One text has several lengths, and every program
  picks one of them:

```console
$ proofkit textmeasure '👨‍👩‍👧 가족'
text         "👨‍👩‍👧 가족"
utf8         25    bytes (Rust/Go len, MySQL LENGTH, Content-Length)
utf16        11    code units (JavaScript .length, HTML maxlength, Java, C#)
code_points  8     (Python len, PostgreSQL char_length, MySQL CHAR_LENGTH)
graphemes    4     characters as a reader sees them
width        7     terminal cells
```

A reader sees 4 characters, JavaScript says 11, Python 8, a UTF-8 byte limit sees 25.

- **Never cut with `[:n]`, `slice`, `substring`, `substr` or `&s[..n]`.** They cut inside an
  emoji, an accent or a Hangul syllable written as jamo, and some leave invalid text. Cut
  between grapheme clusters ([step 4](#4-cut-between-grapheme-clusters)).

## Tools, in order of preference

1. **MCP tool `text_measure`** of the proofkit server (`proofkit mcp`; the plugin registers
   it), if it is connected: arguments `text`, `targets` (unit, platform or column names such
   as `utf16`, `code_points`, `graphemes`, `x`, `sms`, `cp949`, `mysql_utf8mb4`,
   `sqlserver_nvarchar`, or `{"target": ..., "limit": n}`), `limit` (for every target without
   its own; an `sms` limit counts messages). It returns every unit, per target the length,
   whether it fits and what the platform does when not (database error, refused character,
   dropped trailing blanks), the cut as a byte, JavaScript and Python index, and the hidden
   characters. Names that do not say a unit (`characters`, `varchar`) are refused with the
   units they could mean: pick one, do not retry with a guess. Same engine as the CLI.
2. **`proofkit textmeasure`.** One binary, no dependencies, Unicode 17.0 tables built in,
   checked against `Intl.Segmenter` (ICU 78), Python `wcwidth`, twitter-text, two SMS
   calculators, CPython's codecs, and inserts into MySQL, PostgreSQL, SQL Server and Oracle
   ([README](https://github.com/Perdume/proofworks/blob/main/crates/textmeasure/README.md)).
   Two companions: `proofkit unorm` for Unicode normalization, and the separate `neiscount`
   for 나이스 생활기록부 bytes.

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   cargo install --git https://github.com/Perdume/proofworks neiscount   # 생기부 (한글 3바이트)
   ```

   `proofkit textmeasure [count] TEXT...` gives every unit; `--unit U --max N` checks a
   limit (exit 1 when over); `platforms` gives X, SMS, CP949, EUC-KR and every database
   column; `fit --unit U --max N` prints the longest start that fits; `scan` lists invisible
   characters; `--json` writes one JSON object per text. Each argument is one text, exactly
   as given. For a file use `-f FILE` (the whole file, line breaks included) or `--lines`
   (one text per line). A standalone `textmeasure` binary from an earlier install behaves
   the same.
3. **The program that enforces the limit**, when it is at hand: an `INSERT` into the real
   database, the real form in a browser. It has the last word.
4. **The language's own calls, for the unit they count and nothing else**
   ([reference/languages.md](reference/languages.md)): `len` in Python is code points,
   `.length` in JavaScript and Java is UTF-16 units, `len` in Go and Rust is bytes. None of
   them counts what a reader sees. Do not write a one-off script to count when proofkit
   is installed.

## Procedure

### 1. Name the unit of every limit involved

Find every place that limits the same text (form, client code, API, server validation,
database column, downstream system) and write down what each one counts:

| Who limits | Counts | `--unit` |
|---|---|---|
| HTML `maxlength`/`minlength`, JavaScript `.length`, Java/Kotlin `length()`, C# `.Length` | UTF-16 code units: most emoji 2, a three-person ZWJ family 8 | `utf16` |
| Python `len`, Django `max_length`, Ruby `length`, PHP `mb_strlen` | code points | `code_points` |
| Go `len`, Rust `len`, PHP `strlen`, `Buffer.byteLength`, HTTP `Content-Length`, a "bytes" limit in UTF-8 | UTF-8 bytes: Hangul 3, most emoji 4 per code point | `utf8` |
| MySQL `VARCHAR(n)`, PostgreSQL `varchar(n)`, Oracle `VARCHAR2(n CHAR)` | code points (and MySQL `utf8mb3` stores no emoji) | `mysql_utf8mb4`, `mysql_utf8mb3`, `postgres`, `oracle_char` |
| SQL Server `nvarchar(n)`, Oracle `NVARCHAR2(n)` | UTF-16 code units | `sqlserver_nvarchar`, `oracle_nvarchar2` |
| Oracle `VARCHAR2(n)`: BYTE unless the column or `NLS_LENGTH_SEMANTICS` says CHAR | UTF-8 bytes | `oracle_byte` |
| What a person calls a character; Swift `count`; .NET `StringInfo` | grapheme clusters | `graphemes` |
| Terminal columns, fixed-width layout | cells | `width` |
| An X (Twitter) post | weighted: Latin 1, Hangul/CJK 2, emoji 2, a URL 23; at most 280 | `x` |
| SMS outside Korea | GSM 7-bit (160, 153 per part) or UCS-2 (70, 67 per part) | `sms` |
| 한국 문자(SMS/LMS), 레거시 EUC-KR 시스템 | bytes: 한글 2, ASCII 1 ([below](#korean-limits)) | `cp949`, `euc_kr` |

The database rows were checked by inserting into each server, with what happens past the
limit (error, silent drop of trailing spaces, `''` stored as NULL); the full table is in
the [textmeasure README](https://github.com/Perdume/proofworks/blob/main/crates/textmeasure/README.md#platform-lengths).
If the user cannot say which unit a limit counts ("max 100 characters" in an API doc), give
every candidate count and say which one is unconfirmed.

### 2. Measure

`names.txt` holds four display names: `김민준`, `Zoë 🏳️‍🌈`, `이서연👩‍👩‍👧‍👦` and `Zoë Müller`.

```console
$ proofkit textmeasure --lines -f names.txt --unit sqlserver_nvarchar --max 10 | grep '^limit'
limit        ok    sqlserver_nvarchar 3 <= 10
limit        ok    sqlserver_nvarchar 10 <= 10
limit        OVER  sqlserver_nvarchar 14 is over 10 by 4: SQL Server nvarchar(10) fails with Msg 2628: String or binary data would be truncated
limit        OVER  sqlserver_nvarchar 12 is over 10 by 2: SQL Server nvarchar(10) fails with Msg 2628: String or binary data would be truncated
$ proofkit textmeasure --lines -f names.txt --unit oracle_byte --max 10 | grep '^limit'
limit        ok    oracle_byte 9 <= 10
limit        OVER  oracle_byte 19 is over 10 by 9: Oracle VARCHAR2(10 BYTE) fails with ORA-12899: value too large for column
limit        OVER  oracle_byte 34 is over 10 by 24: Oracle VARCHAR2(10 BYTE) fails with ORA-12899: value too large for column
limit        OVER  oracle_byte 14 is over 10 by 4: Oracle VARCHAR2(10 BYTE) fails with ORA-12899: value too large for column
$ proofkit textmeasure --lines -f names.txt --unit graphemes --max 10 | grep '^limit'
limit        ok    graphemes 3 <= 10
limit        ok    graphemes 5 <= 10
limit        ok    graphemes 4 <= 10
limit        ok    graphemes 10 <= 10
```

The same four names and the same "10": no name is longer than 10 for a reader, SQL Server
`nvarchar(10)` rejects 2 of them and Oracle `VARCHAR2(10)` with byte semantics 3. The last
name is decomposed (NFD, as macOS writes it), so it is 12 code points and also too long for
MySQL and PostgreSQL ([step 5](#5-when-a-count-surprises-you)). Run the check for each
column type involved, and for a migration over the real values of the column
(`--lines -f export.txt --json` and count the lines with `"ok":false`).

### 3. Make every check count the same thing

The browser and the server disagree in two common ways:

- **Different units.** `<textarea maxlength="100">` counts UTF-16 units (each emoji 2), a
  Python server counts code points (each emoji 1), a byte-limited column counts UTF-8.
- **Line breaks.** `maxlength` counts a line break as 1, but the form submits every line
  break as CRLF ([textmeasure finding 2](https://github.com/Perdume/proofworks/blob/main/crates/textmeasure/FINDINGS.md#2-maxlength-counts-lf-the-form-sends-crlf)),
  so the server sees 1 more per line:

```console
$ proofkit textmeasure --unit utf16 --max 15 -f bio.txt | tail -2
line_breaks  1     (a browser form submits each as CRLF)
limit        ok    utf16 15 <= 15
$ proofkit textmeasure --unit utf16 --max 15 "$(printf '안녕하세요!\r\n반갑습니다 👋')" | tail -1
limit        OVER  utf16 16 is over 15 by 1
```

`bio.txt` is `안녕하세요!`, a line break and `반갑습니다 👋`. The browser accepts it; a
Node.js server checking `.length <= 15` on what it receives (with CRLF) rejects it. Fix by choosing one unit for the limit, enforcing it on the server (the browser
check is a convenience), normalizing `\r\n` to `\n` on the server before counting, and
making the column wide enough in its own unit: `proofkit textmeasure platforms` shows what
every column type counts for the longest allowed text.

### 4. Cut between grapheme clusters

```console
$ proofkit textmeasure fit --unit utf16 --max 5 '가나다👍🏽라'; echo "exit=$?"
가나다
exit=1
$ proofkit textmeasure fit --unit cp949 --max 90 -f sms.txt
[예약확정] 홍길동님, 12월 24일(목) 오후 3시 예약이 확정되었습니다. 변경은 02-123-4567로 연
```

`fit` keeps the longest start that fits, never ends inside a cluster, and exits 1 when it
had to cut. In code, use a grapheme iterator and add up the unit per cluster: tested
functions for JavaScript (`Intl.Segmenter`), Python (`regex` `\X`), Java (`BreakIterator`),
Go (`rivo/uniseg`), PHP (`grapheme_extract`) and Rust (`textmeasure::fit`) are in
[reference/languages.md](reference/languages.md#cut-between-grapheme-clusters).

- An ellipsis takes room too: cut to `max - length("…")` in the same unit (`…` is 1 UTF-16
  unit, 3 UTF-8 bytes, 2 CP949 bytes; measure it like any text).
- **X is not additive.** A URL weighs 23 once it is complete, so a longer start can weigh
  less. Use `proofkit textmeasure fit --unit x --max 280`, which searches the cuts and never ends
  inside a URL; do not add up per character.
- Cutting in the middle of a word is still a cut: for prose, prefer to step back to a space
  or sentence end that fits (`neiscount trim` does sentence > word > character for 생기부).

### 5. When a count surprises you

Invisible characters and decomposed text make a length larger than what is on screen:

```console
$ proofkit textmeasure scan "$(printf '\ufeff주문번호\u00a012345\u200b')"; echo "exit=$?"
invisible          U+FEFF ZERO WIDTH NO-BREAK SPACE: invisible character (index 0, utf16 0, byte 0)
space              U+00A0 NO-BREAK SPACE: space other than U+0020 (index 5, utf16 5, byte 15)
invisible          U+200B ZERO WIDTH SPACE: invisible character (index 11, utf16 11, byte 22)
exit=1
$ proofkit textmeasure "$(proofkit unorm nfd 한글.txt)" | sed -n '2,5p'
utf8         22    bytes (Rust/Go len, MySQL LENGTH, Content-Length)
utf16        10    code units (JavaScript .length, HTML maxlength, Java, C#)
code_points  10    (Python len, PostgreSQL char_length, MySQL CHAR_LENGTH)
graphemes    6     characters as a reader sees them
$ proofkit unorm nfd -u 한글.txt
U+1112 U+1161 U+11AB U+1100 U+1173 U+11AF U+002E U+0074 U+0078 U+0074
```

A Hangul syllable written as jamo (NFD, as macOS writes file names) is 3 code points and
9 UTF-8 bytes instead of 1 and 3 (`proofkit unorm check TEXT` says which form a text is in). Pasted
text can carry a BOM, zero width spaces or no-break spaces. Decide whether to strip or
normalize (`proofkit unorm nfc`) before counting, and do the same on every side.

### 6. Report

Give each number with its unit and who counts that way ("69 UTF-16 code units, what
`maxlength` and `.length` see"), the limit and whether it passes, and the command you ran.
For a cut, give the kept text and the unit it was cut in. Say when a unit is a guess (an
undocumented "characters" limit), and when grapheme counts could depend on the Unicode
version (Indic conjuncts, [below](#grapheme-counts-depend-on-the-unicode-version)).

## Korean limits

**문자 메시지(SMS/LMS).** Korean SMS gateways count bytes of the EUC-KR encoding, not
characters: SMS 90 bytes, LMS and MMS 2,000 bytes, a title 40 bytes; 한글 is 2 bytes and
ASCII 1 ([NAVER Cloud SENS](https://api.ncloud-docs.com/docs/sens-sms-send), [NHN Cloud
SMS](https://docs.nhncloud.com/en/Notification/SMS/en/api-guide/)). Both send in EUC-KR and
fail a message with an emoji they do not support; SENS cuts a message past the limit and
sends the rest. Check both with `cp949`:

```console
$ proofkit textmeasure --unit cp949 --max 90 -f sms.txt | tail -1; echo "exit=${PIPESTATUS[0]}"
limit        FAIL  U+1F600: not in CP949
exit=1
$ proofkit textmeasure --unit cp949 --max 90 "$(sed 's/ 😀$//' sms.txt)" | tail -1
limit        OVER  cp949 99 bytes is over 90 by 9
$ proofkit textmeasure platforms '똠양꿍 할인 쿠폰 도착' | sed -n '4,5p'
cp949                  21 bytes
euc_kr                 - lacks U+B620
```

Without the emoji the message is 99 bytes: send it as LMS or shorten it by 9 bytes
(`fit` above). CP949 is what browsers and most Korean systems call EUC-KR; strict EUC-KR
(KS X 1001) lacks 8,822 Hangul syllables such as 똠, 햏 and 뷁. The vendors' pages do not
say which of the two their gateway uses, so when `euc_kr` reports a missing syllable, say
that the result depends on the gateway and test-send once.

**나이스 생활기록부.** The 기재요령 counts 한글 3 bytes, 영문·숫자 1, 엔터 1. Use `neiscount`
(`--area` for a section's limit, `trim` to cut at a sentence end):

```console
$ printf '%s' '토익 900점을 받았으며 서울대 진학을 희망함.' | neiscount count
60 바이트, 26 글자, 1 줄
```

**"바이트 제한" in other systems.** Ask or look up which encoding: UTF-8 (한글 3) and CP949
(한글 2) differ by half. Report both until it is known, and Oracle `VARCHAR2(n)` counts
UTF-8 bytes by default.

## Traps

### `echo` and here-strings add a line break

`echo "$x" | textmeasure` and `<<<` add a final LF, which `textmeasure` counts (it is part
of the text). Pass the text as an argument or with `printf '%s'`. Files usually end with a
line break too: `-f` counts it, `--lines` does not.

### Grapheme counts depend on the Unicode version

Every grapheme API tested agrees on accents, skin tones, ZWJ families, flags, keycaps,
Hangul and CRLF. They differ on Indic conjuncts: `क्षि` is 1 cluster since Unicode 15.1 and 2
in Java 21, Ruby 3.3, Perl 5.38 and Go `uniseg` 0.4.7 (Unicode 15.0), and Unicode 18.0
joins a virama to the next consonant in a few more cases. textmeasure, Node 22 and ICU 78
implement Unicode 17.0; Python `regex` 2026.12.8 and Rust `unicode-segmentation` 1.14.0
implement 18.0 ([measurements](https://github.com/Perdume/proofworks/blob/main/research/text-length-limits/README.md)).
For Hindi, Bengali, Tamil and similar text, name the version with the count.

### Terminal width is a model, not a rendering

`width` is what `wcwidth`-based programs assume. East Asian Ambiguous characters (`①`, `★`,
`°`, Greek, Cyrillic, box drawing) are 1 cell unless `--ambiguous-wide`, as CJK terminals
draw them; emoji sequences differ between terminals.

### The limit was enforced, then the text changed

Validation that runs before trimming, NFC normalization, HTML escaping (`&amp;` is 5) or
re-encoding measures a different text from the one stored. Measure what is stored, after
the last transformation.
