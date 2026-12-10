# Findings

What the differential runs found, with the commands that reproduce each number.
Machine: Python 3.13.18 (`unicodedata` 15.1.0), `idna` package 3.20 (Unicode
18.0.0 tables), `idna` crate 1.1.0 (servo/rust-url, ICU4X normalizer), Unicode
18.0.0 data pinned in `research/idnaguard/SOURCES.sha256`.

| # | Finding | Where | Kind | Inputs affected |
|---|---------|-------|------|-----------------|
| 1 | Python's built-in codec and the browser resolve the same name to different ASCII domains | `str.encode("idna")` vs URL Standard | standards gap (by design) | 145 of 6,394 IdnaTestV2 sources; 1,567 single code points |
| 2 | `unicodedata.ucd_3_2_0` reorders with *current* combining classes | CPython `unicodedata` | inconsistency (bug) | 935 of 1.35M inputs |
| 3 | The `idna` package rejects every code point newer than the interpreter's `unicodedata` | `idna` 3.20 on Python 3.13 | version skew | 21,510 code points |
| 4 | The `idna` crate accepts labels that decode to `xn--...` | `idna` 1.1.0 | missed UTS #46 rule (V4) | 2 IdnaTestV2 lines |
| 5 | The `idna` crate's `domain_to_ascii` is not the URL Standard's domain parser for ASCII input | `idna` 1.1.0 vs URL Standard | spec drift | 2,326 of 1.18M inputs |
| 6 | IDNA2003 turns 28 code points into dots and splits the label | RFC 3490/3491 | standards gap | 28 code points |

Everything else agreed: 1,351,272 of 1,352,208 inputs give identical results
against Python's codec, every other difference against Python's `idna`
package is finding 3, and the strict UTS #46 profile agrees with the `idna`
crate on all 1,181,678 inputs.

## 1. Browser vs Python on the Unicode test file (the CANDIDATES-10 PoC, corrected)

`python3 research/idnaguard/parity_python.py target/release/idnaguard crates/idnaguard/tests/data/IdnaTestV2.txt`

6,394 distinct sources of `IdnaTestV2.txt` 18.0.0 (two with lone surrogates
skipped). "browser" is the URL Standard domain parser; "UTS #46" is plain
ToASCII with the URL flags.

| | accepts | vs `s.encode("idna")`: same input, both accept, **different domain** | browser accepts, Python rejects | browser rejects, Python accepts |
|---|---|---|---|---|
| browser (URL Standard) | 2,890 | **145** | 262 | 2,462 |
| UTS #46, URL flags | 846 | **170** | 145 | 4,389 |

| | vs `idna.encode(s, uts46=True)`: different domain | browser accepts, `idna` rejects | browser rejects, `idna` accepts |
|---|---|---|---|
| browser (URL Standard) | 0 | 2,453 | 21 |
| UTS #46, URL flags | 0 | 415 | 27 |

The silent ones are the dangerous ones: a backend that checks
`domain.encode("idna")` against an allowlist sees another registrable domain
than the browser that follows the link.

```text
faß.de        browser xn--fa-hia.de       Python fass.de
FAẞ.de        browser xn--fa-hia.de       Python xn--fa-64s.de    (U+1E9E is newer than Unicode 3.2)
βόλος.com     browser xn--nxasmm1c.com    Python xn--nxasmq6b.com (final sigma)
a्‌b          browser xn--ab-fsf604u      Python xn--ab-fsf       (ZWNJ after a virama)
a्‍b          browser xn--ab-fsf014u      Python xn--ab-fsf       (ZWJ after a virama)
```

The 25 silent cases that only the UTS #46 row has are inputs with `?` or
another forbidden domain code point: UTS #46 with the URL flags accepts them,
the URL Standard then rejects them. The 21/27 "browser rejects, `idna`
accepts" cases are the Bidi rule's scope: UTS #46 applies RFC 5893 to every
label once any label is right-to-left (`0à.א` fails), IDNA2008 only to the
right-to-left labels.

The round-10 probe reported 2,812 differences and 1,619 silent ones (and
ZWNJ/ZWJ examples without a virama). It read the toASCII column without its
status column, so it counted UTS #46 *error* outputs as browser results. The
browser rejects `a‌b` (`[C1]`); see `candidates/CANDIDATES-10.md`, erratum.

## 2. CPython: `unicodedata.ucd_3_2_0` reorders with current combining classes

RFC 3491 nameprep normalizes with Unicode 3.2. Python's codec uses
`unicodedata.ucd_3_2_0.normalize("NFKC", ...)`, and that function gives code
points that were *unassigned* in 3.2 their *current* canonical combining
class, while `ucd_3_2_0.combining()` reports 0 for them:

```python
>>> import unicodedata as u
>>> u.ucd_3_2_0.category("᷀"), u.ucd_3_2_0.combining("᷀"), u.combining("᷀"), u.combining("᷊")
('Cn', 0, 230, 220)
>>> [hex(ord(c)) for c in u.ucd_3_2_0.normalize("NFKC", "a᷊᷀")]
['0x61', '0x1dca', '0x1dc0']          # reordered; under Unicode 3.2 both are ccc 0
>>> "a᷊᷀z.com".encode("idna")
b'xn--az-4lsvb.com'                   # RFC 3490/3491: xn--az-4lswb.com
```

`idnaguard to-ascii --profile idna2003 $'a᷊᷀z.com'` gives the RFC
result. Java's `IDN` and libidn 1.x carry their own 3.2 tables, so the same
name has two IDNA2003 encodings depending on the library.
`oracle_python.py` proves the cause for all 935 cases by counterfactual: it
replaces the code points that are unassigned in 3.2 and have a current
ccc ≠ 0 with `x`, and the two implementations then agree. The other
difference is `"".encode("idna") == b""`, where RFC 3490 makes an empty
label an error.

## 3. `idna` package: Unicode 18 tables, Unicode 15.1 `unicodedata`

`idna` 3.20 ships IDNA2008 tables for Unicode 18.0.0 but takes Bidi classes
and normalization from the interpreter's `unicodedata` (15.1.0 on Python
3.13). Its Bidi check rejects any label with a code point whose
`unicodedata.bidirectional()` is `""`, before it looks at whether the label
is right-to-left. So 21,510 code points that its own tables call PVALID are
rejected everywhere (`a<c>z` fails for all 21,510), and so is every name
that contains one:

```python
>>> idna.encode("a\u05c8z.com")
idna.core.IDNABidiError: Unknown directionality in label 'a\u05c8z' at position 2
```

The browser (and `idnaguard`) give `xn--az-6kd.com`. It fails closed, but a
Python service on 3.13 rejects valid names that use any code point added
after Unicode 15.1.

`python3 research/idnaguard/codepoint_survey.py target/release/idnaguard`
counts them; `oracle_python.py` classifies the 21,495 (mapped) / 21,434
(strict) differing inputs of the full corpus as exactly this.

## 4. `idna` crate 1.1.0: validity criterion V4

UTS #46 validity criterion 4: if CheckHyphens is off, a label must not begin
with `xn--` after decoding. `IdnaTestV2.txt` 18.0.0 has two lines for it:

```text
xn--xn--a--gua.pt; xn--a-ä.pt; [V2, V4]; ...
xn--xn---epa; xn--é; [V2, V4]; ...
```

With the URL flags (CheckHyphens off) the `idna` crate accepts both. A
browser using the current URL Standard passes these two ASCII inputs through
unchanged anyway (finding 5), but a non-ASCII name containing such a label
must fail:

```text
idna::domain_to_ascii("é.xn--xn--a--gua.pt")   Ok("xn--9ca.xn--xn--a--gua.pt")
idnaguard (URL Standard)                       error [V4]
```

The crate's conformance test (`tests/uts46.rs`, IdnaTestV2 16.0.0) runs the
file only with CheckHyphens on, where V2 rejects these lines too, so the
CheckHyphens-off path of V4 is never exercised. With the strict flags the
crate agrees with us on all 1,181,678 inputs.

## 5. URL Standard: ASCII domains pass through

The current URL Standard domain parser (`beStrict = false`) returns an ASCII
domain lowercased "regardless of Unicode ToASCII's outcome, due to web
compatibility". `XN--ZZ.example`, `a..b` and `xn--8i7caa` (decodes to
full-width `ｗｗｗ`) are hosts, not failures. `idna::domain_to_ascii` runs
UTS #46 on them and fails 2,326 inputs of the oracle corpus that the URL
Standard accepts. `whatwg::domain_to_ascii` implements the current text,
`whatwg::domain_parser_to_ascii` the ToASCII step alone (comparable to the
`idna` crate), and `whatwg::has_validation_error` the strict pass the
Standard runs only to report a validation error. All 2,673 testable cases of
WPT `url/resources/IdnaTestV2.json` pass (the `""` case fails as the
Standard requires; the WPT harness cannot express it).

## 6. Per code point: where the standards split

`a<c>z.com` for all 1,111,933 code points outside ASCII, surrogates and
newlines (`codepoint_survey.py`):

| pair | both accept, different ASCII |
|------|------------------------------|
| browser vs IDNA2003 | 1,567 code points (ß, Ⱥ U+023A, ...) |
| IDNA2003 vs IDNA2008 | 1,506 |
| browser vs UTS #46 transitional | 3 (U+00DF ß, U+03C2 ς, U+1E9E ẞ) |
| browser vs IDNA2008 (mapped) | 0 |

Accepted: browser 169,297; transitional 169,397; IDNA2008 mapped 159,114,
strict 153,968; IDNA2003 (AllowUnassigned) 973,194. Python's codec gives
the RFC IDNA2003 result on all of these single code points (the reorder bug
needs two marks).

Besides the three separator dots every standard splits on (U+3002, U+FF0E,
U+FF61), IDNA2003 maps 28 code points to strings containing a dot, so one
label becomes several: U+2024 ONE DOT LEADER → `.`, U+2025 → `..`, U+2026
HORIZONTAL ELLIPSIS → `...`, U+2488 DIGIT ONE FULL STOP → `1.` through
U+249B NUMBER TWENTY FULL STOP → `20.`, U+33C2 SQUARE AM → `a.m.`, U+33C7
SQUARE CO → `co.`, U+33D8 SQUARE PM → `p.m.`, U+FE30 → `..`, U+FE52 SMALL
FULL STOP → `.`. In IDNA2003 `a⒈com` is `a1.com`; browsers and IDNA2008
reject it (`[V7]`). A validator that normalizes with Python's codec therefore
accepts a host string that names `a1.com` for IDNA2003 software and nothing
for a browser. `compare` reports them as
`IDNA2003 maps it to "1.", which splits the label`.

## What is not a finding

- Whole-script confusables (`аpple.com` with Cyrillic `а`) convert the same in
  every standard, so `compare` calls them `Consistent`. UTS #39 covers them.
- The `idna` crate is faster on non-ASCII input (257 ns vs 296 ns per IDN);
  idnaguard is faster on ASCII (40 ns vs 45 ns). `make oracle` reproduces it.
