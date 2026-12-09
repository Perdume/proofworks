# Findings

What the oracle runs found, with the commands that reproduce each number.
Machine: Node 22.23.5 (ICU 78.3, Unicode 17.0), Python 3.13.18 with
`wcwidth` 0.8.3 (the last release on Unicode 17.0; PyPI), glibc 2.39 (Ubuntu),
Chromium 158.0.8127.88 (Playwright), Unicode 17.0.0 data pinned in
`research/textmeasure/SOURCES.sha256`.

| # | Finding | Where | Kind | Inputs affected |
|---|---------|-------|------|-----------------|
| 1 | A ZWJ after a letter or ideograph swallows the next character's width | Python `wcwidth` 0.8.3 `wcswidth`/`width`, still in 0.9.6 | bug (contradicts its own specification) | every ZWJ not inside an emoji ZWJ sequence |
| 2 | Repeated VS15 drives the width to 0, then -1 (the "control character" value), then lower | Python `wcwidth` 0.8.3 `wcswidth`/`width` (fixed by 0.9.6) | bug | a wide emoji followed by 2 or more VS15 |
| 3 | glibc `wcwidth(3)` calls 9,990 assigned characters unprintable and sizes 612 more differently | glibc 2.39 against Unicode 17.0 / `wcwidth` 0.8.3 | version skew and rule differences | 10,602 assigned code points |
| 4 | A `<textarea maxlength=N>` accepts N UTF-16 units counting each line break as 1, and the form submits each line break as CRLF | Chromium 158 (HTML Standard behaviour) | standards gap (by design) | any text with line breaks |
| 5 | `Intl.Segmenter` (ICU 78) and UAX #29 agree | Node 22 | agreement | 0 of 615,000 strings differ |

## 1. ZWJ swallows the next character (wcwidth 0.8.3, 0.9.6)

The wcwidth specification (`docs/specs.rst`, tag 0.8.3) says: "When ZWJ follows
a non-emoji character (including CJK), only the ZWJ itself is zero-width; the
following character is measured normally." The code
(`wcwidth/_wcswidth.py`, `wcswidth`) skips the character after every ZWJ that is
not at the end of the string or after a virama:

```python
>>> import wcwidth                       # 0.8.3 and 0.9.6
>>> wcwidth.wcswidth("a‍b")         # a, ZWJ, b: two visible letters
1
>>> wcwidth.wcswidth("一‍一")       # two ideographs, four cells
2
>>> wcwidth.wcswidth("\U0001F1F0‍\U0001F1F7\U0001F1F0")   # 0.8.3; 0.9.6 says 4
2
```

ZWJ appears outside emoji sequences in real text: Indic half forms (handled by
wcwidth's virama rule), Arabic and Persian joining requests, and pasted text.
`textmeasure::width` swallows the next character only in an emoji ZWJ sequence
(the last measured character is an emoji or regional indicator and the next one
is Extended_Pictographic, which is UAX #29 rule GB11), giving 2, 4 and 4 above.
`textmeasure::compat::wcswidth` keeps the 0.8.3 behaviour and matches the
library on every recorded and fresh string.

## 2. Repeated VS15 makes the width negative (wcwidth 0.8.3)

VS15 (U+FE0E) after a wide character with a text-style variation sequence
subtracts one cell. 0.8.3 does not remember that it already did:

```python
>>> [wcwidth.wcswidth("⌚" + "︎" * k) for k in range(1, 5)]   # 0.8.3
[1, 0, -1, -2]
>>> wcwidth.width("⌚︎︎︎")   # documented as "never returns -1"
-1
```

-1 is the value `wcswidth` uses for "contains a control character", so a caller
cannot tell the two apart. 0.9.6 returns 1 for all four. `textmeasure::width`
narrows once (1, 1, 1, 1).

Both corrections together change the result for 1,627 of the 15,000 recorded
strings and about 21,600 of every 200,000 fresh ones (the corpus puts ZWJ and
VS15 in unusual places on purpose); `cargo test` checks that every difference
between `width` and `compat::wcswidth` involves a ZWJ or a VS15.

## 3. glibc wcwidth(3) against Unicode 17.0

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

## 4. maxlength counts LF, the form sends CRLF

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

## 5. Intl.Segmenter agrees with UAX #29

Node 22's `Intl.Segmenter` (ICU 78.3) splits all 15,000 recorded strings and
600,000 fresh ones (`make verify-full`, seeds 101, 202, 303) exactly as
`textmeasure::graphemes`, which also passes all 766 cases of
`GraphemeBreakTest.txt`. ICU applies no tailoring to the default grapheme
rules here, including GB9c (Indic conjuncts, Unicode 15.1+).
