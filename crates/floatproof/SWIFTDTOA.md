# Swift's float printer (SwiftDtoa v2): certificates for binary64 and float80

`Double.description`, `debugDescription` and `print(x)` in Swift come from
SwiftDtoa v2 (Tim Kientzle, [swiftlang/swift#35299](https://github.com/swiftlang/swift/pull/35299),
2021). Its binary16 and binary32 paths were tested exhaustively upstream;
binary64 and float80 were checked against reference files and billions of
random values, with no proof. This file proves, for every finite input, that
the binary64 and float80 outputs read back to the input and are as short as
possible. float80 (64-bit significand with an explicit integer bit, 32,767
exponents) is a format no other shortest-printer proof covers.

Code: [`src/swiftdtoa.rs`](src/swiftdtoa.rs) (integer model, both formats),
[`src/swiftdtoa_tables.rs`](src/swiftdtoa_tables.rs) (the power-of-ten
tables, generated), [`src/swiftdtoa_cert.rs`](src/swiftdtoa_cert.rs)
(derivation, gates), [`tools/check_swiftdtoa.py`](tools/check_swiftdtoa.py)
(independent Python re-derivation of both certificates),
[`proofs/swiftdtoa_f64.cert`](proofs/swiftdtoa_f64.cert) and
[`proofs/swiftdtoa_f80.cert`](proofs/swiftdtoa_f80.cert), and
[`research/floatproof/swiftdtoa/`](../../research/floatproof/swiftdtoa)
(pinned sources, table extraction, the C and Swift harnesses, the link gate).

## 1. Statement

Targets, pinned by SHA-256 in `research/floatproof/swiftdtoa/extract_tables.py`:

* `stdlib/public/runtime/SwiftDtoa.cpp` and `include/swift/Runtime/SwiftDtoa.h`
  of swift-6.2.4-RELEASE, the last release that ships the C file
  (`1cdf7d33…3e41`, `4016b34b…7041`): `swift_dtoa_optimal_binary64_p` and
  `swift_dtoa_optimal_float80_p` with `_swift_dtoa_256bit_backend`, compiled
  where `__uint128_t` exists (every 64-bit target).
* `stdlib/public/core/FloatingPointToString.swift` of swift-6.4.3-RELEASE
  (`8b663b96…bbc2`), the Swift port that replaced the C file in Swift 6.3:
  `_Float64ToASCII`. Its tables are the C file's word for word (checked by
  `extract_tables.py`) and its binary64 decision code differs at one place
  (section 3).

**Theorem A.** For every finite nonzero binary64 `x`, both versions print a
decimal `d` such that (1) `d` lies in the rounding interval of `x` (so reading
`d` back with round-to-nearest-even gives `x`), endpoints included only when
the significand of `x` is even, and (2) no decimal in that interval has fewer
significant digits than `d`. For every finite nonzero float80 encoding the C
file accepts (normal numbers, denormals and pseudo-denormals), the C file
prints such a decimal.

Not claimed: that `d` is the closest to `x` among the shortest decimals
(Steele-White/Ryu "closest"); the text layout (`finishFormatting`, compared
with the real code by the link gate only); unnormals, pseudo-infinities and
pseudo-NaNs, which the code prints as `nan`. The float80 certificate is about
the C file; the Swift port's float80 path is not certified here.

## 2. The specification

`x = c * 2^q` with `c` the integer significand. The rounding interval is
`[x - 2^(q-1), x + 2^(q-1)]`, except at a power of two above the smallest
normal binade (exponent field 2 and up), where the lower half-width is
`2^(q-2)`. Let `10^k <= 2^q < 10^(k+1)`.

*Shortest.* Let `10^m` be the largest power of ten of which the interval
holds a multiple (`m <= k+1` because the interval is narrower than `10^(k+1)`;
`m >= k-1` because it is at least `0.75 * 2^q` wide). A decimal in the
interval that is a multiple of `10^m` has the fewest significant digits:
any other member `f` is a multiple of `10^(m-1)` only, and `f / 10^(m-1)`
differs from ten times `d / 10^m` by less than 10, so it has at least as many
digits as `d / 10^m` (the only way to lose a digit is to cross a power of
ten, which would itself be a multiple of `10^m` in the interval). If the
interval holds a multiple of `10^(k+1)`, it holds exactly one.

The certificate's test (`valid` in Rust, `theorem_a` in Python) is this
definition, in exact integer cross products: membership with the parity rule,
then the coarsest `m` among `k+1, k, k-1` for which the multiple of `10^m`
next to `x` (below or above) is in the interval, then `exp(d) >= m`.

## 3. What the code computes

Both paths scale the interval ends by a power of ten taken from a table as an
interval `[pd, pu]` (exact for `10^0 .. 10^55`, otherwise a lower bound and
`lower + 1` or `lower + 2`), with *directed rounding*: for an odd significand
the upper end is rounded down and the lower end up (the scaled interval
`[l, u]` lies inside the exact one), for an even significand the other way
round (it contains the exact one). The fixed point has 32 integer and 96
fraction bits (binary64) or 14 and 242 (float80, 256-bit words).

* binary64: `base10Exponent = (e * 20201781) >> 26`, multiply by
  `10^(6 - base10Exponent)`, then `u *= 10, l *= 10` until `u >= 10^6`, so the
  integer part of `u` has seven digits. If `u - l >= frac(u)` (a multiple of
  the seven-digit unit is in `[l, u]`, "too many digits"), a 32-bit loop on
  `floor(u)` and `ceil(l)` drops digits while a multiple of the next power of
  ten remains, and the midpoint (C: the 1/3 point at a power of two; Swift:
  always the midpoint, because it tests `d.significand == 0`, which a nonzero
  value never satisfies) is rounded to that many digits. Otherwise the code
  writes the seven digits, then eight more at once if no multiple of
  `10^-8` units is in `[l, u]`, then one at a time until `u - l >= frac(u)`.
  The last digit is moved toward the midpoint by `round(delta/2 - t)` (60
  fraction bits) when at least two candidates are in `[l, u]`
  (`deltaHigh >= tHigh + 1`).
* float80: `base10Exponent = (e * 20201781) >> 26`, multiply by
  `10^-base10Exponent` (256-bit tables times a 128-bit exact power), then
  `*= 10` until the integer part is at least 1; the first digit is written,
  then four at a time while no multiple of `10^-4` units is in `[l, u]`, then
  one at a time; the same last-digit adjustment with 50 fraction bits.

The model ([`src/swiftdtoa.rs`](src/swiftdtoa.rs)) transcribes these steps on
`u64`/`u128` and a four-word 256-bit type, including the bytes the code writes
and the arithmetic that would wrap, and reports wraps and out-of-range shifts
as events.

## 4. The per-section argument

A section is one exponent field: the significands `c` of one binade except
its power of two, or the subnormals from `2^24` (binary64) or `2^10`
(float80) up. In a section `q`, `k`, the power `p`, the shift and the
directed-rounding pattern are fixed. Write

* `x = frac(c * 2^q / 10^(k+1)) = (c N mod D) / D` with `2^q / 10^(k+1) = N/D`
  reduced, and `delta = 2^(q-1) / 10^(k+1)`;
* the **cuts**: the 20 points `frac(j/10 + delta)`, `frac(j/10 - delta)`,
  `j = 0..9`, where `x + delta` or `x - delta` is a multiple of `1/10` (where a
  multiple of `10^k`, or of `10^(k+1)` for `j = 0`, sits on an interval end);
* the **radius** `R = 3 * 2^-B * 10^(-p-k-1)` with `B = 96` (binary64) or
  `242` (float80).

**Error bound.** With `T = 10^p * 2^(W - pe)` the exact scaled power
(`W = 128` or `256`) and `M < 2^64` (`2^128`) the scaled midpoint, the code's
`u` is `floor(pd M / 2^(W/2 + s))` or `ceil(pu M / 2^(W/2 + s))` (nested floors
and ceilings of integer divisions compose), so
`|u - T M / 2^(W/2+s)| < (pu - pd) M / 2^(W/2+s) + 1 <= 2^(1-s) + 1 <= 3` units
of `2^-B` once `pd <= T <= pu` and `pu - pd <= 2`; the same holds for `l`.
The steps `*= 10` are exact. In units of `x` this is `R`.

**Preconditions** (checked exactly for every section, failing sections are
listed as `U` lines): P1 `pd <= T <= pu`, `pu - pd <= 2`, and for float80 the
`upper.low += 2` of the table code does not wrap; P2 the shift is in
`[0, 64)` (`[0, 32)`); P3 the largest scaled upper end over the section is
below `10^7` (binary64, seven integer digits) or `10` (float80, one), and the
binary64 rounding-up sum does not leave 128 bits; P4 the first scale the
code examines, `10^(-p-z)` for the largest normalization count `z` of the
section, is at least `10^(k+1)`; P5 `2^q / 10^k` is 1 or at least `1 + 2^-20`,
and `2^q / 10^(k+1) <= 1 - 2^-20`; P6 that first scale is at most 3/4 wide in
its own units (`2^q 10^(p+z) <= 3/4`); P7 `R <= 2^-60`.

**Lemma S.** In a section whose preconditions hold, let `c` (not the power of
two) have `x` farther than `R` from every cut. Then the code prints a member
of the interval that is a multiple of `10^(k+1)` if the interval holds one,
and otherwise a multiple of `10^k`; so Theorem A holds for `c`.

*Proof.* Measure `[l, u]` in units of `10^(k+1)` from `n 10^(k+1)`
(`n = floor(c 2^q / 10^(k+1))`). By the error bound the ends are within `R`
of `x - delta` and `x + delta`. No multiple of `1/10` is within `R` of
`x +- delta` (that is the distance to the cuts), so the multiples of `1/10`
in `[l, u]` are exactly those in the exact interval, none at an end: the
model's and the specification's candidate sets agree whatever the parity.
The digit loop of both formats stops at the coarsest scale whose multiples
meet `[l, u]`: digit generation is exact integer arithmetic on `u` and `l`
(P3 and the widths rule out wraps: `frac < 2^96` times `10^8`, `frac < 2^242`
times `10^4`), and taking eight or four digits at once only when the coarser
check fails gives the same scale, since a multiple at a coarse scale is also
one at every finer scale. P4 makes the first scale examined no finer than
`10^(k+1)`.

*Coarse case* (a multiple of `10^(k+1)` in `[l, u]`, unique by P5). In the
digit-loop branch the output is `floor(u)` at that scale, the multiple, and
the adjustment needs `delta >= t + 1 - 2^-60`, impossible as
`delta <= 1 - 2^-20 + 2R` (P5, P7). In binary64's seven-digit branch the
32-bit loop finds the same scale exactly on `ceil(l)`, `floor(u)`, and the
rounded midpoint is the multiple: the midpoint is within `W/2 + 2^-31 < 0.4`
units of it (P6, `W` the width in units of the seven-digit scale), so the
first dropped digit is 0 to 3 when the midpoint is at or above the multiple
and 6 to 9 (followed by nines) when it is below, never the 5 of the
round-half-even branch. float80 writes
`floor(u)` and does not adjust.

*Fine case.* The interval holds a multiple of `10^k` (it is at least
`2^q >= 10^k` wide, and none sits on an end), so the loop stops at `10^k`
with `D = floor(10u)`, `t = frac(10u)`, `delta = 10(u - l)`; `D >= 10l`
because the loop stopped. **Lemma A2:** the adjusted digit stays in
`[l, u]`. The adjustment runs only when `deltaHigh >= tHigh + 2^60`, which
implies `delta >= 1 + t - 2^-60`; it subtracts `round(skew')` or, on an
apparent tie, `floor(skew')` and then clears the digit's low bit, at most
`skew' + 1/2` in both cases, where `skew'` is within `2^-59` of
`delta/2 - t`. `D - 10l = delta - t`, so the result stays `>= 10l` when
`delta/2 + 1/2 + 2^-59 <= delta`, i.e. `delta >= 1 + 2^-58`, which P5 and P7
give (`delta >= 20 delta_spec - 20R >= 1 + 2^-20 - 2^-55`). The one section
with `2^q = 10^k` (`q = 0`) has `x` in `(1/10)Z`, `1/20` from every cut, so
`t` is within `2^-50` of `1/2` and the adjustment does not run. The digit
does not borrow: the result is at least `10l > 10n` and at most `D < 10(n+1)`.
So the output is a multiple of `10^k` in `[l, u]`, hence in the interval. ∎

**Windows.** Every `c` with `x` within `R` of a cut is in a window
`[cut - R, cut + R]` (mod 1). For `D` of at most 128 bits the windows are
counted exactly over `c N mod D` with floor sums; otherwise over `c A mod 2^256`
with `A = floor(N 2^256 / D)`, which places `x` within `[y, y + 2^-192)` and
the windows are widened by that. A window with at most 256 significands is
enumerated: each is run through the model and checked by the definition
(`S` lines). A larger window only occurs for small `D`, where `x` takes the
exact values `t/D`; every such residue must lie exactly on the cut (else the
section fails), and then the scaled end is the exact one (when all products
are exact, a property of the section: `p` in `0..55` and
`v2(pd) + v2(M) >= W/2 + s`, flag `exact=`) or strictly on the directed side,
for every member of the class alike. The model's candidate set is then the
same for the whole class, and Lemma A2 confines the output to it, so the
smallest significand of each residue and parity is run (`K` lines).

**Gaps.** One significand of each parity in each gap between windows is also
run and checked (hashed into the section line). Lemma S makes this
redundant; it is what catches a wrong model or a wrong reading of the code
most directly.

**Outside the sections.** The powers of two (one per exponent field, with
the asymmetric interval from field 2 up) are run one by one, both versions
for binary64 (`I` lines). The binary64 subnormals below `2^24` (16,777,215
values, where the seven-digit unit is wider than the interval allows for P6)
are run one by one in Rust: the model's output equal to zmij's (proved equal
to the shortest-closest reference by `proofs/zmij_f64.cert`) or checked by
the definition (`B` line); the Python checker re-runs every 997th. The
float80 denormals below `2^10` are run one by one and checked by the
definition. A pseudo-denormal (exponent field 0, integer bit set) has the
same `binaryExponent` and significand as the exponent-1 encoding of the same
value, so the model computes the same thing for both and the exponent-1
section covers it.

## 5. File format

```text
E exp q= k= p= s= z=zmin..zmax exact= mode=x|a D=bits cuts= pts= cls= reps= h=
S c output            a window significand and its decimal (digits e exponent)
K t parity c output   a residue class on a cut: residue, parity, smallest member
I exp output...       the power of two (binary64: C 6.2.4 then Swift 6.4.3)
B 0 1..N ok           the brute-forced subnormals
U exp reason          a section that does not close (none)
X lo..hi pts= cls= reps= h=   float80 only: the E and I lines of 64 exponent
                      fields folded into one FNV-1a hash (S/K lines kept)
T exponents= points= classes= reps= unclosed=
```

`h=` is FNV-1a over `"<c hex>:<output>;"` of every gap representative in
order (cuts ascending, wrap-around gap last, even before odd).

## 6. Results and cross-checks

| | binary64 | float80 |
|---|---|---|
| exponent fields | 2,047, all closed | 32,767, all closed |
| window significands (`S`) | 11,238 | 6,100 |
| residue classes (`K`) | 1,150 | 1,490 |
| gap representatives | 85,539 | 1,375,779 |
| brute force | 16,777,215 subnormals | 1,023 denormals |
| derivation (4 vCPU) | 2.3 s | 24 s |
| independent checker | Python, byte for byte, 1 s | Python, byte for byte, 33 s |

* `floatproof swiftdtoa-cert check proofs [f80]` re-derives a certificate
  and compares it byte for byte (`make verify` binary64, `verify-full`
  float80); `tools/check_swiftdtoa.py [--f80]` re-derives either one without
  any Rust code (own transcription of the C routines, tables read from the
  pinned source, own floor sum and first-hit search); `make verify` runs it
  on binary64 and every 64th float80 block, `verify-full` on all of float80.
* Six injected defects are each rejected (`swiftdtoa-cert mutate`):
  power-of-ten upper bound not widened, last-digit adjustment without its
  two-candidate guard, skew not halved, eight integer digits instead of seven,
  doubled half-ulp, decimal exponent estimate one too low.
* Link (`make verify-full`, [`link.py`](../../research/floatproof/swiftdtoa/link.py)):
  the pinned SwiftDtoa.cpp built with g++ prints exactly the model's text on
  every value the certificates run through the model (272,934 binary64,
  1,417,158 float80) and 1,000,000 random bit patterns per format; the Swift
  6.4.3 toolchain's `Double.description` (Linux x86-64 release
  `swift-6.4.3-RELEASE-ubuntu24.04.tar.gz`, SHA-256 `9456e95b…a202`) prints
  exactly the model's Swift text on all 1,272,443 binary64 values.
* What is argued on paper rather than checked: Lemma S (with Lemma A2 and the
  seven-digit midpoint step), the error bound, and the reading of the C code
  in the model, which the link gate tests.
