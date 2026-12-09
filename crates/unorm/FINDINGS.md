# unorm findings

What building and checking `unorm` against the official test file and three
other implementations turned up. None of these is a security defect; they are
the facts a program that compares or stores normalized text needs to know.
Every number here is reproduced by the commands in the README's
"Verification" section.

## F1. Since Unicode 16.0 a precomposed character can still combine with the one before it

Twelve characters are canonical composites **and** have `NFC_Quick_Check =
Maybe` (and `NFKC_Quick_Check = Maybe`): U+113C5, U+113C7 and U+113C8
(Tulu-Tigalari), U+16121 to U+16128 (Gurung Khema) and U+16D68 (Kirat Rai).
Their canonical decomposition starts with a character that is itself the
second half of a primary composite, so the character can absorb what precedes
it:

```text
U+1611E U+16123   GURUNG KHEMA VOWEL SIGN AA, VOWEL SIGN E
  NFD             U+1611E U+1611E U+1611F
  NFC             U+16126 (VOWEL SIGN O)          two characters become one
U+113C2 U+113C5   NFC  U+113C5 U+113C2            the composite moves left
```

The usual way to derive the quick check ("Maybe = second half of some
primary composite, plus Hangul V and T") gives `Yes` for these twelve, and an
`is_nfc` built on it accepts `U+1611E U+16123`, which is not NFC.
`research/unorm/gen_tables.py` therefore marks a composite `Maybe` when its
decomposition starts with such a character, and refuses to write the tables
unless all four derived quick check properties equal
`DerivedNormalizationProps.txt` for every code point. Removing that rule makes
the conformance gate fail on Part 4 and Part 5 lines of `NormalizationTest.txt`
(checked by mutation). `unicode-normalization` 0.1.26 and ICU4X
`icu_normalizer` 2.4.0 both get these cases right (`make ecosystem`, command
`qc`).

## F2. Python 3.13 and Node 22 disagree on NFC for text with newer characters

CPython 3.13's `unicodedata` is Unicode 15.1 and Node 22's ICU 78 is Unicode
17.0. A code point a runtime does not know is treated as unassigned: no
decomposition, combining class 0. So the same string normalizes differently:

```text
"\U0001611E\U00016123"          Python 3.13 NFC: unchanged; is_normalized('NFC', s) is True
"\u{1611E}\u{16123}"            Node 22 NFC:     U+16126
```

A service that deduplicates user names, tags or file names with NFC in
Python, next to one that does it in JavaScript, Rust or Java, can disagree on
whether two names are equal once text contains Unicode 16.0+ characters.
`unorm::is_stable` flags such strings for the 18.0.0 tables; compare with the
other runtime's Unicode version before trusting an equality across systems.

Measured (`make live`, every code point plus 200,000 random strings, all four
forms):

| Oracle | Inputs whose code points it knows | Identical to unorm | Other inputs that differ |
|---|---|---|---|
| Node 22.23.5, ICU 78.3 (Unicode 17.0) | 497,334 | 497,334 | 68 |
| CPython 3.13.18 `unicodedata` (Unicode 15.1) | 447,152 | 447,152 | 24,243 |

On the 24,592 recorded inputs (`tests/data/oracle-*.txt`) the differences are
120 for Node and 238 for Python, every one containing a code point the oracle
does not know (for Node: Unicode 18.0 additions such as U+0558 MODIFIER
LETTER ARMENIAN SMALL EH, `<super>` U+0567). Where the oracle knows every code
point, all four forms are identical: the normalization stability policy holds
across 15.1, 17.0 and 18.0 on this data.

## F3. NormalizationTest 17.0.0 is a subset of 18.0.0

Every test line of `NormalizationTest-17.0.0.txt` (20,021 distinct lines)
appears in the 18.0.0 file, which adds 137 lines. So one committed file covers
both versions; `research/unorm/make_test_data.py` checks the subset relation
each time the test data is generated, and `make official-17` also runs the
original 17.0.0 file.

## F4. Two Korean traps that are correct behavior

- **NFKC turns compatibility jamo into conjoining jamo, which then compose.**
  `NFKC("ㅎㅏㄴ")` (U+314E U+314F U+3134) is `하ᄂ` (U+D558 U+1102): a syllable and
  a leading consonant, not `한`, because U+3134 maps to the choseong U+1102,
  not the jongseong U+11AB. Python identifiers and many search analyzers apply
  NFKC.
- **NFC changes all 268 KS X 1001 compatibility Hanja** (U+F900 to U+FA0B).
  Each is a canonical singleton, so `樂` U+F914 (read 락) becomes U+6A02. Text
  that relies on those code points to keep readings apart loses them under NFC.

## Not verified here

- Apple's HFS+ file name decomposition (Unicode 3.2 data, with U+2000 to
  U+2FFF, U+F900 to U+FAFF and U+2F800 to U+2FAFF left alone) differs from NFD
  in those ranges. This comes from Apple's documentation; there is no macOS
  in this environment to record it.
