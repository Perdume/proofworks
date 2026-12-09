# floatproof

Shortest round-trip printing for low-precision floats, proved over every bit
pattern, and checked certificates that two widely used f64/f32 printers print
the shortest round-trip decimal for every finite input: the one inside
serde_json (`zmij` 1.0.23) and the one inside the C JSON library yyjson
(the `yy` algorithm, yyjson 0.13.0).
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

## 2. Certificates for zmij and yy (serde_json's and yyjson's float printers)

### zmij 1.0.23 (serde_json)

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

**From bits to text.** For every finite f64 and f32, the text serde_json
1.0.157 writes (zmij 1.0.23's `format_finite`) is the shortest, closest,
ties-to-even decimal, laid out by four written rules (positional for `E` in
`-5..=15`, f32 `-6..=12`, else `d.ddde±E`; [PROOF.md §7.2](PROOF.md)). Three
pieces make that one statement:

| step | what | how |
|---|---|---|
| bits to decimal | `to_decimal` = specification | the two certificates above, about the model `src/zmij.rs` |
| model to real code | the model is zmij's code | token alignment of all 1,185 tokens of the real `to_decimal` and its helpers, and the real crate, compiled from the pinned tarball, run at every certificate decision point (61,921 f64, 10,453 f32 significands, 0 missing) with every per-binade constant compared |
| decimal to text | `write` = the rules | `proofs/zmij_render.cert`: one template per class of `to_decimal` result (22,905), derived from the rules, again in Python, and byte for byte from zmij's own writer; digit extraction run on every input it can get; subnormal normalisation run per class |

Zero (`0.0`) has its own branch and is run; NaN and infinities never reach
zmij (serde_json writes `null`). The real code is run in six build
configurations: x86_64 SSE2 (default), SSE4.1, the portable code that wasm32
and other targets compile, and each of those at `opt-level = "s"`. Not run:
aarch64 NEON, Apple targets (two integer formulas differ; both are checked
over their full input range in unit tests), big-endian and 32-bit targets;
there the claim rests on the source being the same. Details, and what the
link does not give, are in [PROOF.md §7 and §8](PROOF.md).

The real crate also agrees with the model on all 2^32 f32 bit patterns and
1,000,000 random f64 (`make verify-full`). Upstream's C++ zmij gained a Lean
proof of its regular binary64 path in August 2026 (with `extra_shift = 9`);
the Rust port keeps `extra_shift = 6` and also has f32, subnormal and
power-of-two paths, which these certificates cover.

### yyjson 0.13.0 and yy_double.c (the yy algorithm)

yy is ibireme's double-to-decimal algorithm, used by yyjson and described in
"The fastest double-to-string algorithm you've never heard of" (2026-08). It
has no paper and, before this, no proof. Three certificates cover it:
`proofs/yyjson_f64.cert` and `proofs/yyjson_f32.cert` for yyjson 0.13.0's
`f64_bin_to_dec` and `f32_bin_to_dec` (the yy fast path with a Schubfach
fallback), and `proofs/yy_f64.cert` for `yy_double.c` from the author's
benchmark repository (the same fast path with yy's own fallback, the version
the blog post discusses). `floatproof yy-cert check` re-derives all three in
about 4 s; [`tools/check_cert_yy.py`](tools/check_cert_yy.py) re-derives them
independently in about 9 s.

| | yyjson f64 | yyjson f32 | yy_double.c f64 |
|---|---:|---:|---:|
| sections (binades + subnormals) | 2,047 | 255 | 2,047 |
| gap evaluations (x 2 parities) | 45,024 | 5,600 | 45,024 |
| boundary significands checked one by one | 10,582 | 5,966 | 10,582 |
| residue classes settled together | 659 (39,283,582,901,543,433 significands) | 215 (73,165,400) | 659 |
| powers of two | 2,046 | 254 | 2,046 |
| failures | 0 | 0 | 0 |

Result: both yyjson paths and yy_double.c print the shortest round-trip
decimal (closest, ties to even) for every finite f64 and f32. The method is
the zmij one with the unit changed to yy's "last digit plus fraction" and the
fallback regions windowed; [PROOF.md section 10](PROOF.md#10-the-yy-certificates-yyjson-0130-and-yy_doublec)
has the details, including how Schubfach is settled for whole residue classes.

Eight injected defects are each rejected (`floatproof yy-cert mutate`).
yy's one-unit bias (the fast path gives up when `t0 - t1 <= 1`, not only at
`t0 == t1`) is what keeps `2e2` from becoming `19e1` in the blog's 8-bit
example. Without it, 258 f32 and 563 f64 significands the certificates check
one by one come out one digit too long, for example f32 `0x55015792`
(`8.888832e12` becomes `8.888319e12`) and f64 `0x46f0069efb362cda`
(`5.20068999938048e33` becomes `5.200689999380479e33`). Three changes that
look like defects turn out harmless, and the certificate proves it (`yy-cert
variants`): a rounded-up power-of-ten table in the fast path, zmij's constant
for the irregular exponent, and a looser Schubfach sticky bit.

The models in [`src/yy.rs`](src/yy.rs) are tied to the real C code by
[`research/floatproof/harness-c`](../../research/floatproof/harness-c), which
compiles the pinned, SHA-256-checked sources unmodified: the power-of-ten
tables match, every value the certificates name gives the same result in C
and in the model (and the JSON writer's text parses back), as do 1,000,000
random f64 and all 2,139,095,039 positive finite f32 (`make harness-yy`).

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
floatproof zmij-render gen|check|mutate [DIR] rendering certificate: derive, re-check, mutation test
floatproof yy-cert gen|check [DIR]           the three yy certificates
floatproof yy-cert mutate|variants|explain N mutation test, harmless variants, one defect's failures
floatproof yy-dec yyjson_f64 3ff0000000000000 one value through a yy model
floatproof corpus [DIR] [f32|f64]            rebuild the boundary-hard corpus
```

## Gates

`make verify` (about 45 s on 4 vCPU, build included): build, `no_std` +
`forbid(unsafe_code)`, wasm32 build, unit tests, exhaustive small formats,
both zmij certificates re-derived byte for byte, 6/6 mutations rejected, the
Python checker, the f32 corpus rebuilt, the rendering certificate re-derived
(Rust and Python) with 3/3 rendering mutations rejected, the token alignment,
the real zmij 1.0.23 source linked in the default configuration (needs the
cargo cache or static.crates.io; without them it fails as UNVERIFIED), and
`make cert-yy`: the three yy certificates re-derived, 8/8 yy mutations
rejected, the Python yy checker.
`make verify-full` adds the real-crate harness (zmij, half), nightly std
`f16`, numpy/ml_dtypes, the f64 corpus rebuild, the printer differential, the
link in the other five build configurations, other languages' printers on the
corpus (research/floatproof/oracles/langs), the harmless yy variants and the
real yyjson / yy_double.c C code (`make harness-yy`, needs git access to
github.com and a C compiler).
