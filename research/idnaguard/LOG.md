# idnaguard measurement log

2026-12-09. Branch `claude/idnaguard-core`. Python 3.13.18 (`unicodedata`
15.1.0), `idna` 3.20, `idna` crate 1.1.0, rustc stable, 4 vCPU container.

## Data

`fetch.sh` downloads the 15 files of `SOURCES.sha256` (Unicode 18.0.0 IDNA and
UCD files, Unicode 3.2.0 UnicodeData and CompositionExclusions, RFC 3454, WPT
`IdnaTestV2.json`) and checks every hash. `gen_tables.py` writes
`src/tables/*.rs`; `make_test_data.py` writes `tests/data/*`. `make tables-check`
regenerates both from a fresh download and diffs: byte-identical.

## Conformance

| check | result |
|-------|--------|
| `IdnaTestV2.txt` 18.0.0 (toUnicode, toAsciiN, toAsciiT) | 6,394 cases (2 lone-surrogate lines skipped), 19,182 checks, 0 failures; exact status codes 19,182/19,182 |
| same file, URL flags (CheckHyphens/STD3/DnsLength off) | 0 failures |
| WPT `url/resources/IdnaTestV2.json` | 2,673/2,673 testable cases (`""` fails as the URL Standard requires) |
| `IdnaMappingTable.txt`, every scalar value | 1,112,064/1,112,064 statuses and mappings |
| `Idna2008.txt`, every scalar value | 1,112,064/1,112,064 categories |
| `NormalizationTest.txt` NFC columns + every unlisted code point | pass |
| RFC 3492 samples A–S, exhaustive 1–4 digit error sweep, 200k random round trips | pass |
| ToASCII(ToUnicode(x)) == ToASCII(x), 300k inputs | pass |

The first exact-code run gave 14,476/19,182: when B1 fails, the test file
lists no other B code for that label. Fixed in `rules::bidi_rule`.

## Differential oracles

| oracle | inputs | identical | differences | classes |
|--------|--------|-----------|-------------|---------|
| Python `s.encode("idna")` vs `idna2003` | 1,352,208 | 1,351,272 | 936 | 935 ucd_3_2_0 current-ccc reordering (counterfactual proof), 1 empty domain |
| `idna.encode(uts46=True)` vs `idna2008` mapped | 1,352,208 | 1,330,713 | 21,495 | all `unicodedata` 15.1 vs tables 18.0 skew |
| `idna.encode()` vs `idna2008` strict | 1,352,208 | 1,330,774 | 21,434 | same |
| `idna` crate `domain_to_ascii` vs `domain_parser_to_ascii` | 1,181,678 | | 2 | V4 (`xn--xn--a--gua.pt`, `xn--xn---epa`) |
| `idna` crate strict (STD3, hyphens, DNS length) | 1,181,678 | all | 0 | |
| `idna` crate vs current URL Standard parser | 1,181,678 | | 2,326 | ASCII pass-through |

First hypothesis for the 935 Python differences was a lowercase leak; wrong.
Removing suspects failed on all-suspect inputs; replacing them with `x` proves
every case (`oracle_python.py`, `prepare_counterfactuals`).

## Browser vs Python on IdnaTestV2 (`make survey`)

| | accepts | stdlib silent different | browser ok / py err | browser err / py ok |
|---|---|---|---|---|
| URL Standard | 2,890 | 145 | 262 | 2,462 |
| UTS #46, URL flags | 846 | 170 | 145 | 4,389 |

`idna.encode(uts46=True)`: 0 silent; 2,453 / 21 (URL Standard), 415 / 27
(UTS #46). The round-10 probe's 2,812 / 1,619 / 5,478 used toAsciiN outputs
without their status column (error rows counted as browser results).

## Per code point (`a<c>z.com`, 1,111,933 code points)

browser vs IDNA2003 different ASCII 1,567; IDNA2003 vs IDNA2008 1,506; browser
vs transitional 3; browser vs IDNA2008 0. Accepted: browser 169,297,
transitional 169,397, IDNA2008 159,114 / strict 153,968, IDNA2003 973,194.
IDNA2003 splits the label on 28 code points (separators excluded).
`idna` package: 21,510 PVALID code points unknown to `unicodedata` 15.1, all
21,510 rejected.

## Speed (`make oracle`, `idnaguard bench`)

| input | idnaguard | `idna` 1.1.0 |
|-------|-----------|--------------|
| IDN | 296 ns | 257 ns |
| mixed | 246 ns | 216 ns |
| ASCII | 40.5 ns | 45.4 ns |

`idnaguard bench`: browser ≈ 3.7M domains/s, `compare` ≈ 470k/s.

## Gates

`make verify` PASS (≈ 8 s warm). `make verify-full` PASS (82 s: verify,
Python differential, tables-check, 5M-input stress: 2,025,625 accepted
conversions, fixed point holds, 107,407 divergent).
