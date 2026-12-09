# How the zmij certificate works

This file explains what `proofs/zmij_f64.cert` and `proofs/zmij_f32.cert`
establish, the argument behind them, and how to read them. The code is
[`src/cert.rs`](src/cert.rs) (derivation), [`src/zmij.rs`](src/zmij.rs) (the
model of zmij) and [`src/reference.rs`](src/reference.rs) (the specification);
[`tools/check_cert.py`](tools/check_cert.py) is an independent second
derivation.

## 1. Statement

For every finite nonzero f64 (and f32) bit pattern, the decimal `d * 10^p`
returned by the model of zmij 1.0.23's `to_decimal` equals the specification:

* **Interval.** A value `c * 2^q` (`c` the integer significand) owns the
  rounding interval from `(c - 1/2) * 2^q` to `(c + 1/2) * 2^q`, both ends
  included when `c` is even and excluded when odd (round-to-nearest-even
  parsing). For a power of two above the smallest normal the lower end is
  `(c - 1/4) * 2^q` instead, because the binade below is twice as dense.
* **Shortest.** Among decimals `d * 10^j` in the interval, take those with
  the fewest significant digits; among those, the one closest to the value;
  if two are equally close, the one with an even last digit.

zmij writes no trailing zeros, so "equals" means equal after normalising
`d` (the model's output is interpreted by `zmij::interpret`, which also flags a
last digit of 0 or above 9 as a defect).

What is not part of the statement:

* The model is a transcription. `src/zmij.rs` follows zmij 1.0.23's
  `to_decimal` line by line with integers (192-bit product, shifts, the
  `fractional == 2^62` special case, the `+6` bias of f64 and the f32 path).
  It is tied to the real crate by testing, not by a mechanised link: the real
  zmij 1.0.23 agrees with the model on all 2^32 f32 bit patterns, on every
  f64 named in the certificate (13,281 values) and on 1,000,000 seeded random
  f64 (`make verify-full`, research/floatproof/harness).
* Rendering (digits and exponent to text) is tested, not proved.
* Zero, infinities and NaN do not reach `to_decimal`.

## 2. Why two candidates and one digit suffice

Fix a binade: raw exponent `r`, values `sig * 2^e` with `sig` in
`[2^52, 2^53)` (f64; the subnormal range uses `e = -1074` and `sig` in
`[1, 2^52)`). Let `k` be the integer with `10^k <= 2^e < 10^(k+1)`; the
certificate checks this for every section (it is zmij's `dec_exp` plus one,
computed by its own formula).

The interval has width `2^e < 10^(k+1)`, so it contains at most one multiple
of `10^(k+1)`. With `n = floor(sig * 2^e / 10^(k+1))`, that multiple can only
be `n * 10^(k+1)` (the lower candidate) or `(n + 1) * 10^(k+1)` (the upper
candidate).

**Lemma.** Write `x = sig * 2^e / 10^(k+1) - n` in `[0, 1)` and
`delta = 2^(e-1) / 10^(k+1)`.

1. If the lower candidate is in the interval (`x < delta`, or `x == delta`
   and `sig` even) it is the answer. Likewise the upper one (`1 - x < delta`,
   or equal and even). Both cannot hold, since `2 * delta < 1`.
2. Otherwise the answer is `(10n + t) * 10^k` with `t` the integer nearest to
   `10x`, ties to even, and `t` is in `1..=9`.

Proof sketch. (1) Any member of the interval with fewer digits than a
multiple of `10^(k+1)` would be a multiple of `10^(k+1)` itself (all members
lie within a factor `1 + 2^-52` of each other, so they share their leading
power of ten unless the interval contains a power of ten, which is itself a
multiple of `10^(k+1)`), and there is only one. (2) If no multiple of
`10^(k+1)` is inside, every member has a nonzero digit at position `k`, so all
multiples of `10^k` inside have the same number of digits, and fewer digits
are impossible. The nearest multiple of `10^k` is at distance at most
`10^k / 2 <= 2^(e-1)`, with equality only for `e = k = 0` where it is the
value itself, so it is inside. If `t` were 0 or 10 that nearest point would be
a multiple of `10^(k+1)` inside the interval, contradicting the case. The
code asserts `t` in `1..=9` every time it applies the lemma.

The lemma turns the specification into three threshold functions of `x`
(compare with `delta`, with `1 - delta`, and with the digit midpoints
`(j + 1/2) / 10`), plus the parity of `sig`. The big-integer reference
(`reference::shortest`) implements the definition directly instead (it
searches decimal grids and compares lengths and distances), and every
significand the certificate checks one by one is compared with that
reference, not with the lemma.

For powers of two the interval is asymmetric; those values (one per binade,
2,046 for f64) go through zmij's separate irregular path and are all checked
one by one (`I` lines).

## 3. What zmij computes

zmij scales by a 128-bit truncation `M` of a power of ten and reads a 64-bit
fixed point number with `F = 64` fractional bits (f32: `F = 34` in its own
layout):

    Q = floor(sig * M / 2^S),  integral = Q >> F,  fractional = Q mod 2^F

and decides, from `fractional` and the parity:

* `round_up`   iff `fractional + half_ulp` overflows `2^F`,
* `round_down` iff `half_ulp > fractional`,
* otherwise the last digit `floor((10 * fractional + bias) / 2^F)`, with
  `bias = 2^63 + 6` (f64; f32 `2^33`), and digit 2 when `fractional == 2^62`
  (f32 `2^32`),

where `half_ulp = (M_hi >> (7 - shift)) + even` (f32 `(M_hi >> (65 - shift)) +
even`). These are again threshold functions of `fractional`.

The exact counterpart of `Q` is `Y = sig * 2^e / 10^(k+1) * 2^F = n * 2^F +
x * 2^F`. The difference is linear in `sig`:

    Y - sig * M / 2^S = sig * kappa,   kappa = 2^(e+F) / 10^(k+1) - M / 2^S

The certificate checks `|sig_max * kappa| < 1` exactly (`margin=` is the
number of spare bits, `(over)` marks `M` above the true value), so
`|Y - Q| < 2` for every significand of the binade.

## 4. The per-binade argument

All positions below are in units of `2^-F` of the fraction, so `x` is a real
number in `[0, 2^F)` and `fractional` an integer.

1. **Cuts.** Collect every threshold of either side: zmij's `round_up`
   and `round_down` limits for both parities, the ten points where its digit
   formula steps, the special fraction (just below and just above it), the
   specification's `delta` and `2^F - delta`, its ten digit midpoints
   `(j + 1/2) * 2^F / 10`, and `0` and `2^F`. zmij's thresholds are placed
   half an integer below the first integer `fractional` on the new side, so
   no integer sits on a cut. After removing duplicates an f64 binade has 29
   cuts.
2. **Gaps.** Between two consecutive cuts both sides are constant. A
   significand whose `x` is more than `RADIUS = 3` away from every cut has its
   `fractional` in the same gap as `x` (`fractional` is within `(x - 2, x + 1]`
   because `|sig * kappa| < 1`) and the same `integral` (`n`). So one evaluation per gap and parity settles every such
   significand: zmij's outcome at an integer point of the gap must equal the
   specification's outcome at any point of it. The certificate counts these
   (`gaps=`). Gaps no wider than `2 * RADIUS` lie entirely inside the windows
   of step 3, which are merged when they overlap (`windows=`).
3. **Windows.** Significands with `x` within 3 of a cut are found exactly.
   With `2^e / 10^(k+1) = N / D` in lowest terms, `x * D / 2^F = sig * N mod
   D`, so the number of significands in a window is a count of `sig * N mod
   D` in an interval, which `floor_sum` (the AtCoder Library algorithm) gives
   in `O(log D)`. If the count is at most `LIMIT = 256`, bisection on the
   count lists them, and each one is run through the model (exact product)
   and the big-integer reference: an `S` line.
4. **Residue classes.** Larger windows happen only where `D` is small (the
   binades whose values are integers or have short decimal expansions). Then
   `x` takes at most `LIMIT_RESIDUES = 64` exact values in the window; each
   value `y` is one residue class `sig = first (mod D)`. Over the class, `x` is
   fixed and the model's error `sig * kappa` ranges over a known interval, so
   `fractional` takes a known small set of integers; the model is evaluated
   at each of them, for both parities, and must give the specification's
   outcome at `y`: a `K` line, with the class size.

A window is closed only if its significands are all accounted for, by `S`
lines or by classes. Anything else is a failure, and the generator prints the
failures instead of a certificate.

## 5. File format

Text, one fact per line, fully determined by the zmij constants, so two
implementations must print identical bytes.

    E <tag> e=<e> k=<k> shift=<s> pow10=<M hex> half_ulp=<hex> margin=<bits|exact>[(over)] cuts=<n> gaps=<n> windows=<n> sigs=<n> classes=<n> class_sigs=<n>
    S <tag> <sig hex> <digits>e<exp>
    K <tag> y=<hex> first=<hex> count=<n> even:<C|F><n> odd:<C|F><n>
    I <raw> <digits>e<exp>
    T <summary>

`tag` is the raw exponent, or `sub` for the subnormal section. In `K` lines,
`C0`/`C1` mean the lower/upper candidate and `F<t>` the fine digit `t`. The
file starts with a comment header naming the zmij version.

## 6. Trust base and cross-checks

* The Rust derivation uses `bigint.rs` (tested against u128 arithmetic and
  brute-force counts). The Python checker uses Python integers and
  `fractions.Fraction`, its own zmij transcription, its own length-based
  reference and its own `floor_sum`. Both print the same bytes.
* Mutation test: six injected defects must each produce failures.

| mutation | f64 failures | f32 failures |
|---|---:|---:|
| `bias = 2^63` (drop zmij's `+6`) | 2 | 525 |
| drop the `fractional == 2^62` special case | 553 | 524 |
| drop `+ even` from `half_ulp` | 1,242 | 553 |
| `bias = 2^63 - 6` | 556 | 525 |
| `round_down` with `>=` | 621 | 276 |
| shift one too large | 2,047 | 255 |

* Upstream: the C++ zmij repository proves its regular binary64 path in Lean
  (`test/Zmij.lean`, August 2026, `extra_shift = 9`). The Rust port that
  serde_json uses kept the earlier `extra_shift = 6` constants and has the
  f32, subnormal and irregular paths, which this certificate covers. The two
  results are independent and agree where they overlap in method, not in
  constants.

## 7. The xjb certificates

`proofs/xjb_f64.cert`, `proofs/xjb_f32_x64.cert` and
`proofs/xjb_f32_aarch64.cert` apply the same argument to xjb
(github.com/xjb714/xjb, commit `455270ae07ebef7e260ea20bc3b626e207bc95c2`,
2026-11-19), the printer behind ssrJSON. The model is
[`src/xjb.rs`](src/xjb.rs), the derivation [`src/xjb_cert.rs`](src/xjb_cert.rs),
the independent Python derivation
[`tools/check_xjb_cert.py`](tools/check_xjb_cert.py).

**Statement.** For every finite nonzero f64 and f32, `xjb64` and `xjb32` in
`src/ftoa.cpp` and in `src/ftoa_json.cpp`, on both their x86-64 and aarch64
code paths, choose the decimal that section 1 specifies. ssrJSON 0.0.26's
copy (`src/xjb/xjb.cpp`) has the same decision code; it differs only in the
strings for NaN and infinity.

**What xjb computes.** The decision part is scalar code; SIMD only turns
the chosen digits into ASCII and counts trailing zeros
(research/floatproof/xjb/README.md lists where).

* f64: the table entry for `10^(-k-1)` is a 128-bit `(hi, lo)` built at
  compile time by multiplying a 192-bit approximation of `10^-293` by ten with
  truncation and adding one to the low word (and to `hi` for `10^0..10^27`,
  which makes those entries exact). With `k = floor(q * 78913 / 2^18)`,
  `h7 = h + 10`:

      Q = floor(c * ((hi * 2^64 + lo) << h7) / 2^73),  integral = Q >> 64,  dot_one = Q mod 2^64

  `up` iff `dot_one + half_ulp >= 2^64`, `down` iff `half_ulp > dot_one`,
  `one = floor((10 * dot_one + 2^63 + 6) / 2^64)`, and `one = 2` when
  `dot_one == 2^62`, with `half_ulp = (hi >> (10 - h7)) + even`. This is
  zmij's shape with xjb's own table and offset 9 (zmij: 6).
* f32: one 64-bit entry `p`, `Q = floor(c * (p << h37) / 2^64)`, `F = 36`.
  xjb computes `m_up = (Q + half_ulp) >> 36` and `up_down = m_up > (Q -
  half_ulp) >> 36`, which equal `integral + up` and `up or down` as above when
  `Q >= half_ulp` (checked in every section: the smallest `Q` of the binade
  is at least `half_ulp + 1`). The digit has a fraction-dependent bias:
  `floor((5 * dot + 2^34 - 7 + floor(dot / 2^32)) / 2^35)` on x86-64,
  `floor((10 * dot + 2^35 - 7 + floor(dot / 2^32)) / 2^36)` on aarch64. The
  two differ by up to 8 units of `2^-36` near each digit step, so each gets
  its own certificate.
* Powers of two take a separate branch (`I` lines, checked one by one for
  both files and both architectures), and 2^-1074 is printed from the fixed
  string `5e-324` (`V` line).

**Model-side cuts.** For zmij the thresholds are written out by hand. Here
they are found on the model: `up` and the digit never decrease as the
fraction grows and `down` never increases (each is a floor or comparison of a
non-decreasing expression of `dot`), so the first fraction where each changes
is found by bisection (`xjb_cert::model_cuts`); the f64 fraction `2^62` gets
a cut on each side. `tools/check_xjb_cert.py` computes the same points in
closed form (`2^F - h`, `h`, `ceil((j * 2^64 - 2^63 - 6) / 10)`, and for
f32 the smallest `f` with `5f + floor(f / 2^32) >= j * 2^35 - 2^34 + 7`),
so the two derivations agree only if every threshold is where the formulas
say. A unit test samples monotonicity around every cut.

**Arithmetic preconditions** checked per section: `c << h7` and `c << h37`
fit in 64 bits, shift counts are in range, `half_ulp < 2^36` (f32), no wrap in
`Q - half_ulp` and no overflow in `Q + half_ulp` (f32), `10^k <= 2^e <
10^(k+1)`, and the aarch64 formula for `k` (a 128-bit product) gives the same
`k` as the x86-64 one. The error bound `|s_max * kappa| < 1` holds with at
least 11 spare bits for f64 and 4 for f32 (186 f64 and 93 f32 binades are
exact).

| | f64 | f32 x64 | f32 aarch64 |
|---|---:|---:|---:|
| sections | 2,047 | 255 | 255 |
| gap evaluations (x 2 parities) | 26,607 | 3,311 | 3,311 |
| boundary significands checked one by one | 5,439 | 3,317 | 3,317 |
| residue classes | 357 (20,045,079,245,699,048 significands) | 114 (37,333,537) | 114 (37,333,537) |
| powers of two | 2,046 x 2 files x 2 architectures | 254 | 254 |
| failures | 0 | 0 | 0 |

The f64 counts equal zmij's because the cuts (half-ulp from the same `hi`
words, the same digit bias and special fraction) coincide; the error terms,
table words and shifts differ.

**Mutation test** (`floatproof xjb-cert mutate`, failures per certificate):

| mutation | f64 | f32 x64 | f32 aarch64 |
|---|---:|---:|---:|
| f64 `half = 2^63` (drop xjb's `+6`) | 2 | 0 | 0 |
| drop the f64 `dot_one == 2^62` special case | 557 | 0 | 0 |
| drop `+ even` from `half_ulp` | 1,242 | 553 | 553 |
| f32: drop the `- 7` from the digit constant | 0 | 525 | 525 |
| `down = half_ulp >= dot_one` | 621 | 276 | 276 |
| f64 `h7` one too large | 2,051 | 0 | 0 |
| f32: drop the `dot >> 32` term of the digit | 0 | 525 | 525 |
| f32: drop the `++one` for the three special powers of two | 0 | 3 | 3 |

**Tie to the real code.** The model is a transcription, tied to the C++ by
running it (research/floatproof/xjb, `make verify-full`): 14 builds (SSE2,
SSSE3, SSE4.1, AVX-512 IFMA/VBMI, scalar, `-fPIC`, aarch64 scalar paths
compiled on x86-64, assertions on; ftoa_modify.cpp; ftoa_json.cpp on both
paths; ssrJSON's copy scalar and SSSE3) print exactly the certified decimal,
in xjb's layout, for all 2^32 f32 bit patterns, every value the certificates
name (both signs), the boundary corpus and 1,250,000 seeded random inputs.
Rendering is tested, not proved; for f64 `ftoa.cpp`'s layout is Python's
`repr`, and Python itself is used as a second oracle.
