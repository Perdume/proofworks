# floatproof

Shortest round-trip printing for low-precision floats, proved over every bit
pattern, checked certificates that three production f64/f32 printers, the
one inside serde_json (`zmij` 1.0.23), the one inside ssrJSON (`xjb`) and the
one inside the C JSON library yyjson (the `yy` algorithm, yyjson 0.13.0, and
its reference form yy_double.c), print the shortest round-trip decimal for
every finite input, and certificates that Go 1.27's float printing and parsing
(`strconv`, fast unrounded scaling) are exact, a certificate that SQLite
3.55's `CAST(CAST(x AS TEXT) AS REAL)` returns every finite double, and a
proof that all 36 integer <-> float conversions of Rust's `compiler_builtins`
(what `u128 as f64`, `f64 as i128` and every `f128` cast call) are correct
for every argument, and certificates that Swift's `Double` and `Float80`
printer (SwiftDtoa v2) prints a shortest round-trip decimal for every finite
input.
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

The bits-to-decimal step is also a Lean 4 theorem: `zmij_f64_correct` and
`zmij_f32_correct` in [`lean/Floatproof.lean`](../../lean/Floatproof.lean)
state that for every positive finite bit pattern the decimal the model returns
is the shortest one that round-trips and the correctly rounded one among
those, checked by the Lean kernel alone (no Mathlib, no `native_decide`;
`make lean`, about 95 s on 4 cores). [PROOF.md §14](PROOF.md) explains it.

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
fallback regions windowed; [PROOF.md section 13](PROOF.md#13-the-yy-certificates-yyjson-0130-and-yy_doublec)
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

## 3. A certificate for xjb (ssrJSON's float printer)

[xjb](https://github.com/xjb714/xjb) is a Schubfach-derived C++ printer with
SIMD digit output; ssrJSON 0.0.26 ships it, and its README points to
`make check` (a test run) as its correctness proof. `proofs/xjb_f64.cert`,
`proofs/xjb_f32_x64.cert` and `proofs/xjb_f32_aarch64.cert` cover its
decision code at commit `455270a` for every finite f64 and f32: both source
files (`ftoa.cpp`, and `ftoa_json.cpp` for JSON), both CPU code paths (the
f32 last-digit formula differs between x86-64 and aarch64), the subnormals
and all powers of two. `floatproof xjb-cert check` re-derives them byte for
byte in about 1.5 s, [`tools/check_xjb_cert.py`](tools/check_xjb_cert.py)
independently in about 3 s, and 8 injected defects are each rejected. Method
and numbers: [PROOF.md](PROOF.md) section 9.

The model ([`src/xjb.rs`](src/xjb.rs)) is tied to the real C++ by
[research/floatproof/xjb](../../research/floatproof/xjb), which links 14 builds
(SSE2 through AVX-512, scalar, aarch64 paths, ftoa_json.cpp, ssrJSON's copy)
and finds them printing exactly the certified decimal on all 2^32 f32 bit
patterns, every value the certificates name and 1.25 million random inputs.
Two layout facts came out of it: `ftoa.cpp` prints exactly what Python's
`repr()` prints (1,112,793 values, 0 differences), and `ftoa_json.cpp`
prints exactly ECMAScript's `Number::toString` except that integer values
below 1e21 get a trailing `.0` (`123.0` where ECMAScript writes `123`) and
zero is `0.0` or `-0.0` (ECMAScript: `0`).
`xjb::render` restates both layouts.

## 4. Go's float printing and parsing (uscale)

Go 1.27 prints and parses floats with Russ Cox's "fast unrounded scaling"
(`internal/strconv/uscale.go`). [GOUSCALE.md](GOUSCALE.md) checks the shipped
code, not just the published algorithm: a lemma about Go's own `uscale`
(the `hi<<64 - lo` table form, the fast path and the `mid-mid2 > 1` sticky
bit) says it is exact unless the scaled fraction lies within `2^-64` of an
integer, and four certificates count and list every call that lands there.

| | f64 printing | f32 printing | f64 parsing | f32 parsing |
|---|---:|---:|---:|---:|
| sections | 2,098 | 277 | 2,453 | 1,576 |
| calls in a window / wrong | 0 / 0 | 0 / 0 | 932 / 0 | 111 / 0 |
| result | every finite value certified | every finite value certified | every `d < 2^64`, `p` in -345..310 | every `d < 2^64`, `p` in -70..40 |

`floatproof gouscale-cert check` re-derives them in 0.6 s and checks the lemma
exhaustively for word sizes 2 to 8; the Python checker re-derives them
independently; eight injected defects are each rejected. Real go1.27.5
agrees with the model on every positive finite f32, every certificate value
and 6,000,000 random lines (`make verify-full`). No defect found.

## 5. SQLite's REAL <-> TEXT conversions

SQLite 3.52 rewrote its float conversions in 64-bit integer arithmetic and
made `CAST(x AS TEXT)` round-trip (17 digits from an 18-digit decode, shortened
when SQLite's own re-parse allows). [SQLITE.md](SQLITE.md) checks the 3.55.0
code: lemma W says its decimal -> binary scaling (96-bit power, 32-bit middle
words) is exact up to `(2 + |pm - P|) 2^-32` of the product's last bit, and
the certificate bounds the 17-digit output per binade.

| question | result |
|---|---|
| `CAST(CAST(x AS TEXT) AS REAL) == x` | certified for every finite double (`-0.0` comes back as `+0.0`) |
| `sqlite3Fp10Convert2(d, p)` correctly rounded | certified for every `d < 2^64` and `p`, on exact ties and outside a `2^-38` ulp window around each rounding boundary |
| inputs inside that window, n-digit `printf` digits | outside the certificate (counted by `sqlite-cert counts`; results kept in private notes) |

`floatproof sqlite-cert check` re-derives the certificate in 0.2 s, checks
lemma W exhaustively at small word sizes and runs the cross-checks; the
Python checker reproduces it byte for byte; eight injected defects are each
rejected. Real SQLite 3.55.0 (both product branches) agrees with the model on
every certificate value, the f64 corpus, 10,000,000 random values printed and
read back and 100,000,000 random decimal strings (`make verify-full`).

## 6. Rust's integer <-> float conversions (compiler-builtins)

When the target has no instruction, `as` between integers and floats calls
`compiler_builtins` (`src/float/conv.rs`): every 128-bit integer <-> float
cast and every `f128` cast on x86-64, the 64-bit ones on 32-bit targets.
Mara Bos's branch-free rewrite (2022) is tested upstream by hand-picked
values and random samples. Here every function is proved for every
argument: integer -> float rounds to nearest, ties to even, and float ->
integer truncates and saturates exactly as Rust's `as` says; no operation
on the path overflows. Pinned: compiler_builtins 0.1.160 (the copy in
rustc 1.97 has the same code). Method: [PROOF.md section 11](PROOF.md).

| | f32 | f64 | f128 |
|---|---|---|---|
| u32 -> | `__floatunsisf` proved | `__floatunsidf` proved | `__floatunsitf` proved |
| u64 -> | `__floatundisf` proved | `__floatundidf` proved | `__floatunditf` proved |
| u128 -> | `__floatuntisf` proved | `__floatuntidf` proved | `__floatuntitf` proved |
| i32 -> | `__floatsisf` proved | `__floatsidf` proved | `__floatsitf` proved |
| i64 -> | `__floatdisf` proved | `__floatdidf` proved | `__floatditf` proved |
| i128 -> | `__floattisf` proved | `__floattidf` proved | `__floattitf` proved |
| -> u32 | `__fixunssfsi` proved | `__fixunsdfsi` proved | `__fixunstfsi` proved |
| -> u64 | `__fixunssfdi` proved | `__fixunsdfdi` proved | `__fixunstfdi` proved |
| -> u128 | `__fixunssfti` proved | `__fixunsdfti` proved | `__fixunstfti` proved |
| -> i32 | `__fixsfsi` proved | `__fixdfsi` proved | `__fixtfsi` proved |
| -> i64 | `__fixsfdi` proved | `__fixdfdi` proved | `__fixtfdi` proved |
| -> i128 | `__fixsfti` proved | `__fixdfti` proved | `__fixtfti` proved |

Counterexamples: none. Two independent proofs of each function:

* a case-split certificate (`proofs/conv/intconv.cert`, 5,589 classes):
  inside each class every shift is constant, so the transcription runs
  exactly over BDDs and is compared with the specification built from its
  definition. `floatproof conv-cert check` re-derives it in 0.2 s and a
  separate Python implementation (own transcription, BDDs and
  specification) reprints it byte for byte in 4 s;
* z3 on 36 SMT-LIB queries generated from the same transcription against
  the SMT-LIB floating-point theory (`proofs/conv/*.smt2`): all `unsat`,
  3 min 39 s.

11 injected defects (rounding, sticky and round bits, exponent, saturation,
NaN, sign) are each rejected by both. All 2^32 arguments of the 12
functions that take 32 bits agree with the specification. The pinned crate,
the running toolchain's own symbols and `as` (x86-64 instructions for
64-bit and narrower) agree with the specification on every class boundary
and on 100,000,000 random arguments per function
([research/floatproof/intconv](../../research/floatproof/intconv)).

.NET's `UInt128`/`Int128` conversions credit the same author but are a
different algorithm (a port of `floatconv`'s `u128_to_f64_round`, which
adds two doubles). Its four `double` conversions are proved separately with
z3 in research/floatproof/intconv/dotnet.

## 7. Swift's float printer (SwiftDtoa v2)

`print(x)` and `description` for `Double` and `Float80` in Swift come from
SwiftDtoa v2. Upstream checked binary64 and float80 against reference files
and billions of random values; there was no proof.
[SWIFTDTOA.md](SWIFTDTOA.md) proves for every finite input that the output
reads back to the input and has the fewest significant digits (closeness
among equally short decimals is not claimed). Pinned: `SwiftDtoa.cpp` of
swift-6.2.4 (the last release with the C file) for both formats, and the
Swift port that replaced it in 6.3 (`FloatingPointToString.swift` of
swift-6.4.3) for binary64.

| | binary64 | float80 |
|---|---|---|
| exponent fields closed | 2,047 of 2,047 | 32,767 of 32,767 |
| significands checked one by one | 11,238 near cuts, 1,150 residue classes, 16,777,215 subnormals | 6,100 near cuts, 1,490 residue classes, 1,023 denormals |
| re-derivation (two independent checkers) | Rust 2.3 s, Python 1 s | Rust 24 s, Python 33 s |
| mutations rejected | 6 of 6 | |
| real code, same text | C 6.2.4 and Swift 6.4.3: 1,272,443 values | C 6.2.4: 2,417,127 values |

The real-code counts are every value the certificates run through the model
plus 1,000,000 random bit patterns per format (`make verify-full`, the C file
built with g++, Swift's `Double.description` from the 6.4.3 Linux toolchain).
float80 is a format no other shortest-printer proof covers: a 64-bit
significand with an explicit integer bit, pseudo-denormals, 256-bit scaling.

## 8. A corpus for anyone who writes a float printer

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
floatproof xjb-cert gen|check|mutate [DIR]   the same for xjb
floatproof gouscale-cert gen|check|mutate [DIR]   the same for Go's uscale (GOUSCALE.md)
floatproof gouscale-cert f32-all             Go model vs certified zmij model, all f32
floatproof sqlite-cert gen|check|mutate|counts [DIR]   SQLite 3.55 REAL <-> TEXT (SQLITE.md)
floatproof sqlite-cert values|lines          certificate values; model answers to harness lines
floatproof sqlite-cert render-digest|parse-digest N SEED   model side of the random harness runs
floatproof conv-cert gen|check|mutate [DIR] integer <-> float conversions: case-split certificate
floatproof conv-cert smt|smt-check [DIR]     the z3 queries
floatproof conv-cert exhaustive [DIR] [STRIDE]  32-bit arguments vs the specification
floatproof swiftdtoa-cert gen|check [DIR] [f64|f80|all]   Swift's SwiftDtoa v2 (SWIFTDTOA.md)
floatproof swiftdtoa-cert mutate|points|model   mutation test; link-gate inputs and model text
floatproof yy-cert gen|check [DIR]           the three yy certificates
floatproof yy-cert mutate|variants|explain N mutation test, harmless variants, one defect's failures
floatproof yy-dec yyjson_f64 3ff0000000000000 one value through a yy model
floatproof corpus [DIR] [f32|f64]            rebuild the boundary-hard corpus
```

## Gates

`make verify` (about 85 s on 4 vCPU after the build, the yy gates about 14 s of it): build, `no_std` +
`forbid(unsafe_code)`, wasm32 build, unit tests, exhaustive small formats,
the zmij and xjb certificates re-derived byte for byte, 6/6 and 8/8
mutations rejected, the Python checkers, the f32 corpus rebuilt, the
rendering certificate re-derived (Rust and Python) with 3/3 rendering
mutations rejected, the token alignment, the real zmij 1.0.23 source
linked in the default configuration (needs the cargo cache or
static.crates.io; without them it fails as UNVERIFIED), and the four Go
certificates with lemma U, cross-checks, 8/8 mutations and their Python
checker, the SQLite certificate with lemma W, cross-checks, 8/8
mutations and its Python checker, and the conversion certificate (Rust and
Python), its 11/11 mutations, the z3 queries regenerated byte for byte and
every 256th 32-bit argument, the SwiftDtoa binary64 certificate (Rust
and Python, tables re-extracted from the pinned sources) with 6/6
mutations, and `make cert-yy`: the three yy certificates re-derived, 8/8 yy
mutations rejected, the Python yy checker. `make verify-full`
adds the real-crate harness (zmij, half), nightly std `f16`,
numpy/ml_dtypes, the f64 corpus rebuild, the printer differential, the link
in the other five build configurations, other languages' printers on the
corpus (research/floatproof/oracles/langs), the xjb C++ harness, the
real-Go oracle for the uscale certificates (go1.27.5), the real SQLite
3.55.0 harness (amalgamation pinned by SHA3, built twice), all 2^32
arguments of the 32-bit conversions, z3 on the conversion queries and their
mutants, the compiler-builtins harness, the SwiftDtoa float80 certificate
and the real SwiftDtoa C file (and the Swift 6.4.3 port when `swiftc` is on
PATH or in `SWIFTC`), the harmless yy variants and the real yyjson /
yy_double.c C code (`make harness-yy`, needs git access to github.com and a
C compiler, else UNVERIFIED).
