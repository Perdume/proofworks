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
* Lean: §7 states the same result as a Lean 4 theorem, checked by the Lean
  kernel, covering every path of the Rust port.

## 7. The Lean proof

[`lean/Floatproof.lean`](../../lean/Floatproof.lean) proves, with no
Mathlib and no compiled code trusted:

```lean
theorem zmij_f64_correct (bits : Nat) (h0 : 0 < bits) (hfin : bits < 0x7ff0000000000000) :
    Shortest (decode .f64 bits).1 (decode .f64 bits).2.1 (decode .f64 bits).2.2
        (interpret (toDecimalBits .f64 bits)).1 (interpret (toDecimalBits .f64 bits)).2 ∧
      CorrectlyRounded (decode .f64 bits).1 (decode .f64 bits).2.1 (decode .f64 bits).2.2
        (interpret (toDecimalBits .f64 bits)).1 (interpret (toDecimalBits .f64 bits)).2
```

and `zmij_f32_correct` for `0 < bits < 0x7f800000`. Both depend on the axioms
`propext`, `Classical.choice` and `Quot.sound` only (pinned with
`#guard_msgs in #print axioms`).

* **Specification** (`Floatproof/Spec.lean`, `Rat`): §1's interval, narrow at
  powers of two above the smallest normal. `Shortest c q narrow d k`: `d·10^k`
  is in the interval and no multiple of `10^(k+1)` is. `CorrectlyRounded`: no
  point of the grid `10^k` inside the interval is closer to the value, and an
  equally close one only if `d` is even. The two predicates are modelled on
  those of the C++ zmij Lean proof, extended by the narrow interval.
* **Model** (`Floatproof/Model.lean`): `src/zmij.rs` transcribed onto `Nat`,
  wrap-arounds reduced `mod 2^64` explicitly. `Floatproof/Product.lean` proves
  that the 192-bit (f64) and 128-bit (f32) products, the carry test and the
  split compute `⌊sig·M / 2^S⌋` exactly when the operands are in range, and
  the checker verifies they are in range for every exponent.
* **Binades** (`Checker`, `Sound`, `Sum`): the §4 argument with one change:
  the error of the truncated product is used exactly,
  `v = ⌊(y·2^(F+S) − sig·K) / (D·2^S)⌋`, with `K` the truncation of the power
  of ten, so `v` is pinned by the residue `y` and the significand's position
  in the binade. Residues are tiled into windows around every threshold
  (three fraction units wide) and the gaps between them; a gap is settled at
  its ends by monotonicity, a window of at most 64 residues residue by
  residue, any other window by a list of its significands
  (`Floatproof/Hits.lean`, generated by `tools/lean_hits.py`, about 22,000
  f64 and 8,000 f32 significands) that `floor_sum` proves complete. The lists
  only steer: a wrong list makes the check fail, never pass.
* **Bridge** (`Bridge`, `Regular`): in the unit `10^k / (2·D)` every quantity
  of the specification is an integer, and the checker's outcome is shown to be
  shortest and correctly rounded, after stripping trailing zeros as zmij's
  writer does.
* **Powers of two** (`Irregular`): `pointOK` settles one value and one
  decimal by integer arithmetic; it is run on zmij's output for all 2,046 f64
  and 254 f32 powers of two.
* **Certificate** (`Floatproof/Cert/*.lean`, generated by
  `tools/lean_certs.py`): `decide +kernel` over all 2,047 + 255 sections and
  2,046 + 254 powers of two, 32 sections per declaration to bound the kernel's
  memory, 11 modules for parallel checking: about 95 s on 4 cores (5 min CPU,
  under 1 GB per module).

`make lean` at the repository root builds it with warnings as errors. What it
does not prove is the same as for the certificate: that `Floatproof/Model.lean`
is zmij 1.0.23 (tested, §1), rendering to text, and negative values (zmij
prints the sign and then the same digits).
