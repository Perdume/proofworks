# checkdigit

Check digits, and exactly which typing errors each one misses. Zero
dependencies, `#![no_std]` (the profiler uses `alloc`), no `unsafe`, builds for
`wasm32-unknown-unknown`.

- **28 schemes**: Luhn, Verhoeff, Damm, GS1 (EAN-8/13, UPC-A, GTIN-14, SSCC),
  ISBN-10/13, ISSN, every ISO/IEC 7064 system (MOD 11-2, 11,10, 27,26, 37-2,
  37,36, 97-10, 661-26, 1271-36), IBAN, ISO 6346 containers, CAS, ABA routing,
  VIN, Korean 사업자등록번호 / 법인등록번호 / 주민등록번호 / 외국인등록번호, and
  four schemes that come out of this repository's research (below).
- **Exact error profiles**: for any scheme and length, how many single errors,
  adjacent transpositions (12→21), twin errors (11→22), jump transpositions
  (123→321), jump twins (121→323) and phonetic errors (50↔15) turn a valid
  number into another valid one, counted over *every* valid number. A pair-state
  dynamic program makes this exact at any length (a 17-character VIN has 2·10²⁴
  valid strings; its profile takes milliseconds).

```console
$ checkdigit check -s brn 124-81-00998
1248100998	valid
$ checkdigit gen -s isbn10 080442957
080442957X
$ checkdigit profile -s kr-brn -c transposition,twin
kr-brn, length 10 (1,000,000,000 valid strings)
  class                                          missed / total       missed
  transposition                     880,000,000 / 8,100,000,000     10.8642%
  twin                            2,380,000,000 / 8,100,000,000     29.3827%
```

## What the profiles show

Missed share of each error class (`research/checkdigit/PROFILES.md` has every
length from 4 to 12 and more schemes; **0** = always caught):

| scheme | length | single | transposition | twin | jump transp. | jump twin |
|---|---|---|---|---|---|---|
| Luhn (cards, IMEI) | 12 | 0 | 2.22% | 6.67% | **100%** | 11.1% |
| GS1 / EAN-13 | 13 | 0 | 11.1% | 11.1% | **100%** | 11.1% |
| Verhoeff | 12 | 0 | 0 | 4.44% | 5.78% | 5.78% |
| Damm | 12 | 0 | 0 | 8.93% | 10.2% | 11.7% |
| ISBN-10 | 10 | 0 | 0 | 11.2% | 0 | 0 |
| 사업자등록번호 (kr-brn) | 10 | 0 | **10.9%** | **29.4%** | 10.0% | 32.8% |
| 법인등록번호 (kr-crn) | 13 | **5.13%** | 0 | 0 | 100% | 11.1% |
| 주민등록번호 (kr-rrn) | 13 | **1.68%** | 2.00% | 18.2% | 2.02% | 2.02% |
| VIN | 17 | **7.80%** | 9.40% | 20.3% | 7.67% | 7.67% |
| IBAN DE (MOD 97-10) | 22 | 0 | 0 | 0 | 0 | 0 |
| **q10-l4** (this crate) | 4 | 0 | 0 | 0 | 9.0% | 12.0% |
| **cd36** (this crate) | any | 0 | 0 | 0 | 0 | 0 |

Things worth knowing that the table makes concrete: a Luhn or EAN number never
notices `123 → 321`; the Korean corporate number misses one single-digit error
in twenty (weight 2 makes `a → a ± 5` invisible); the resident number misses
single errors because `(11 − S mod 11) mod 10` sends both remainders 0 and 10
to the same digit. (Resident and alien numbers issued since October 2020 have
no check digit at all.)

## The research schemes

- **`q10-l4`** — 3 data digits + 1 check digit that catches *every* single
  error, adjacent transposition and twin error. Verhoeff (1969, *Error detecting
  decimal codes*, §1.5) knew such a code for 3 digits and asked about 4 and
  more; Dunning (arXiv 2501.06641, 2504.05326, 2025) still cites it as open and
  had found 3 of the 10 pairwise-disjoint 3-digit codes a 4-digit code needs.
  This code was found by SAT under the symbol symmetry `x → x+1 (mod 9)`,
  `9` fixed (`research/checkdigit/RESULTS.md`); `checkdigit code` and an
  independent Python checker re-verify it in `make verify`.
- **`q10-l3`** — 2 data digits + 1 check digit catching all five classes
  (single, transposition, twin, jump transposition, jump twin), Verhoeff's
  length-3 result re-found by SAT.
- **`cd32`** — Crockford Base32 with one check symbol `c` such that
  `Σ αʲ·v(xⱼ) = 0` in GF(32) (`j` counted from the right, `α` a root of
  `x⁵+x²+1`). Because the weights `αʲ` are distinct for distances below 31,
  it catches every single error and every transposition and twin error at any
  distance up to 30, at every length, with no extra symbols (Crockford's own
  check symbol needs five extra characters and mod 37).
- **`cd36`** — `0-9A-Z` with one check symbol, reading each symbol as an
  element of GF(4) × GF(9) and weighting position `j` by `(ωʲ, (1+i)ʲ)`. It
  catches all five classes at every length (adjacent and jump distances need
  `ωᵈ ≠ 1`, `(1+i)ᵈ ≠ ±1` for `d = 1, 2`). ISO 7064 MOD 37-2 needs a 37th
  symbol `*`; the hybrid MOD 37,36 stays in 36 symbols but misses 1.9% of twin
  errors. Decimal and letter-only alphabets (10, 26 ≡ 2 mod 4) cannot use this
  construction: the GF(2) component has only one non-zero weight.

## Library

```rust
use checkdigit::Scheme;
use checkdigit::profile::{ErrorClass, Layout};

assert!(Scheme::Iban.validate("GB82 WEST 1234 5698 7654 32").is_ok());
assert_eq!(Scheme::Mod97_10.compute("794").unwrap().as_str(), "44");
let full = Scheme::Q10L4.complete("123").unwrap();      // "1237"

let p = Layout::new(Scheme::Verhoeff, 8).unwrap().profile(&ErrorClass::ALL).unwrap();
assert_eq!(p.classes[1].undetected, 0);                  // no transposition missed
```

Every scheme is one finite automaton over the full string (`Scheme::start`,
`step`, `accept`); validation, check computation (search over the check
positions, canonical choice where two check characters encode more values than
the modulus) and profiles all use it, so they cannot disagree. `Layout::iban`
builds the automaton of one country's IBANs from the SWIFT BBAN format
(`DE:18n`, `GB:4a14n`).

## Command line

```
checkdigit check -s SCHEME [--json] [NUMBER...]
checkdigit gen -s SCHEME [--json] [PAYLOAD...]
checkdigit profile -s SCHEME -n LENGTH[..LENGTH] [-c CLASSES] [--json]
checkdigit profile --iban CC:FORMAT [-c CLASSES] [--json]
checkdigit code [-q Q] [-c CLASSES] [--json] FILE
checkdigit list [--json]
```

`check` exits 1 if any number is invalid; `profile` exits 1 if any requested
class is not fully caught; `code` checks a code file (one codeword per line)
like the ones in `research/checkdigit/codes/`. `--json` follows
[CLI.md](../../CLI.md): `{"input","ok","findings",...}` per line, counts as
decimal strings.

## Profile semantics

The universe for a scheme at length `n` is every valid string together with
every error of a class that leaves a *well-formed* string (each character still
allowed at its position: an `X` moved into the digits of an ISBN is caught by
any format check and is not counted). Twin and jump-twin replacements range
over the characters allowed at both positions. Phonetic errors are `1a ↔ a0`,
`a = 2..9`. The counts are `u128`; lengths whose counts would not fit are
refused.

## Verification (`make verify.checkdigit`)

- **oracle**: 6,420 strings validated and 1,284 check computations equal
  python-stdnum 2.2 (or, for the schemes it lacks, formulas written separately
  in `research/checkdigit/oracle/gen.py`); 708 profile counts equal a Python
  brute force over those validators and a separate Python pair-state program.
- **robustness**: the pair-state program, the convolution program (weighted-sum
  schemes) and brute-force enumeration agree on every scheme at small lengths.
- **codes**: every file in `research/checkdigit/codes/` holds the classes its
  name claims, by `checkdigit code` and by the independent `verify_code.py`.
- **cert**: the q = 6 length-4 impossibility (DRAT) is re-derived when kissat
  and drat-trim are built.
