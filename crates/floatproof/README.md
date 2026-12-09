# floatproof

Shortest round-trip printing for low-precision floats, proved over every bit
pattern, and a checked certificate that the f64/f32 printer inside serde_json
(`zmij` 1.0.23) prints the shortest round-trip decimal for every finite input.
No dependencies, `no_std` + `alloc`, `#![forbid(unsafe_code)]`, builds for
wasm32.

## 1. f16, bf16 and FP8 that print like std

```rust
use floatproof::types::{F16, BF16, E4M3, E5M2};

assert_eq!(format!("{}", F16(0x0001)), "0.00000006");   // half 2.7.1: 0.000000059604645
assert_eq!(format!("{:?}", F16(0x0001)), "6e-8");
assert_eq!(format!("{}", F16::from_f32(0.1)), "0.1");
assert_eq!(format!("{:e}", F16(0x7bff)), "6.55e4");
assert_eq!(format!("{:?}", BF16(0x5a0e)), "1e16");
assert_eq!(format!("{}", E4M3(0x7e)), "450");             // OCP FP8 E4M3FN: no inf, one NaN
assert_eq!(format!("{}", E5M2(0x7b)), "60000");
```

`Display`, `Debug`, `LowerExp` and `UpperExp` follow the rules of std's
`f32`/`f64` (shortest digits that read back to the same value, std's tie rule,
scientific `Debug` below 1e-4 and from 1e16, `{:+08}`, `{:>6}` and `{:.3}`
padding and precision). For f16 the output is identical to nightly std's own
`f16` in 11 styles over all 65,536 bit patterns.

Why it matters: the `half` crate (used by candle, burn, image and Arrow's
f16 arrays) prints f16 and bf16 by widening to f32 and printing that, so the
digits are the f32's, not the f16's. 51,340 of 63,486 nonzero finite f16
values (80.9%) and 63,696 of 65,278 nonzero finite bf16 values (97.6%) come
out longer than the shortest round-trip form. floatproof prints the shortest
form and is faster (one run, 4 vCPU, release, `make bench`):

| ns per value | floatproof | half 2.7.1 |
|---|---:|---:|
| f16 `Display` to `String` | 42 | 68 |
| bf16 `Display` to `String` | 64 | 85 |
| f16 digits only (`small::f16`) | 8.4 | n/a |

The low-level API returns digits and a decimal exponent without allocating:
`small::f16(bits)` (ties to even, as ECMAScript and Python), `small::f16_std`
(std's tie rule), and the same pairs for `bf16`, `e4m3`, `e5m2`.

How it is checked: `floatproof exhaustive` runs every bit pattern of the four
formats under both tie rules against [`reference`](src/reference.rs), a
big-integer implementation of the definition (fewest significant digits, then
closest, then the tie rule), 0 mismatches. Outside the crate the same values
are compared with nightly std `f16` and with numpy/ml_dtypes
([`research/floatproof/oracles`](../../research/floatproof/oracles)).

Note on the definition: Ryu, Schubfach and zmij pick the coarsest decimal grid
that meets the rounding interval. For f64 and f32 that is the same as "fewest
digits" (tested), but not for bf16: bf16 `0x0001` (about 9.18e-41) gives `1e-40`
by the coarsest grid and `9e-41` by fewest digits then closest. floatproof uses
the definition.

## 2. A certificate for zmij 1.0.23 (serde_json's float printer)

`proofs/zmij_f64.cert` and `proofs/zmij_f32.cert` record, for every binary
exponent, why zmij's 128-bit truncated arithmetic decides exactly as the exact
specification does. `floatproof zmij-cert check` re-derives them byte for
byte in about 1 s, and [`tools/check_cert.py`](tools/check_cert.py) re-derives
them independently in Python in about 3 s.

| | f64 | f32 |
|---|---:|---:|
| sections (binades + subnormals) | 2,047 | 255 |
| gap evaluations (x 2 parities) | 26,607 | 3,311 |
| boundary significands checked one by one | 5,439 | 3,327 |
| residue classes settled together | 357 (20,045,079,245,699,048 significands) | 114 (37,333,537) |
| powers of two (irregular path) | 2,046 | 254 |
| failures | 0 | 0 |

The method, the lemma it relies on and the file format are in
[PROOF.md](PROOF.md). Six injected defects (dropping zmij's `+6` rounding
bias, its `2^62` special case or its `+even` term, and three more) are each
rejected (`floatproof zmij-cert mutate`). Dropping the `+6` alone fails at
exactly two f64 inputs (`raw 209 sig 0x17c0747bd76fa1` and `raw 1239 sig
0x13de005bd620df`), which random testing would not find.

The certificate is about [`src/zmij.rs`](src/zmij.rs), a line-by-line integer
transcription of zmij's `to_decimal`. That transcription is tied to the real
crate by running zmij 1.0.23 itself: all 2^32 f32 bit patterns give the same
output, as do every f64 the certificate names and 1,000,000 random f64
(`make verify-full`). Upstream's C++ zmij gained a Lean proof of its regular
binary64 path in August 2026 (with `extra_shift = 9`); the Rust port keeps
`extra_shift = 6` and also has f32, subnormal and power-of-two paths, which
this certificate covers.

The same result is a Lean 4 theorem: `zmij_f64_correct` and `zmij_f32_correct`
in [`lean/Floatproof.lean`](../../lean/Floatproof.lean) state that for every
positive finite bit pattern the decimal zmij prints is the shortest one that
round-trips and the correctly rounded one among those, checked by the Lean
kernel alone (no Mathlib, no `native_decide`; `make lean`, about 95 s on 4
cores). [PROOF.md](PROOF.md) §7 explains it.

## 3. A corpus for anyone who writes a float printer

`corpus/f64_hard.tsv.gz` (48,587 values) and `corpus/f32_hard.tsv` (5,837)
hold, for every binade, the significands whose exact decimal expansion sits
closest to each decision point (the coarse candidates and the digit
midpoints), with the expected shortest output under both tie rules. Plain
random testing almost never lands there. Run against nine Rust float printers
(research/floatproof/harness):

| printer | result on the corpus |
|---|---|
| zmij 1.0.23, ryu 1.0.23, ryu-js, dragonbox 0.1.12, dragonbox_ecma | all shortest, closest, ties to even |
| std `{}`/`{:e}` | shortest and closest; 51 f64 exact ties go up instead of to even (by design) |
| lexical-core 1.0.6 | 30 f64 and 17 f32 longer than shortest (2,313,637 over all f32) |
| dtoa 1.0.11 (Grisu2) | 17,946 f64 not the closest, 4,001 longer |
| teju 0.1.1 | f32 values from 1e14 to 2^53 come back with one byte it never wrote (uninitialized, sometimes invalid UTF-8 inside a `&str`) |

The third-party findings, with exact counts over all f32 values and their
causes, are in
[research/floatproof/REPORT.md](../../research/floatproof/REPORT.md); a
two-line fix for lexical is in
[research/floatproof/findings](../../research/floatproof/findings).

## Commands

```text
floatproof exhaustive [f16|bf16|e4m3|e5m2]   every bit pattern vs the reference
floatproof show f16 3c00 0001                one value: digits, std style, both tie rules
floatproof zmij-cert gen|check|mutate [DIR]  derive, re-check, mutation test
floatproof corpus [DIR] [f32|f64]            rebuild the boundary-hard corpus
```

## Gates

`make verify` (about 25 s): build, `no_std` + `forbid(unsafe_code)`, wasm32
build, unit tests, exhaustive small formats, both certificates re-derived byte
for byte, 6/6 mutations rejected, the Python checker, the f32 corpus rebuilt.
`make verify-full` adds the real-crate harness (zmij, half), nightly std
`f16`, numpy/ml_dtypes, the f64 corpus rebuild and the printer differential.
