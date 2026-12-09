# How the zmij certificates work

This file explains what floatproof establishes about zmij 1.0.23, the float
printer serde_json 1.0.157 uses, from the bits of an f64 or f32 to the text.

* Sections 1 to 6: `proofs/zmij_f64.cert` and `proofs/zmij_f32.cert`, the
  decimal (`to_decimal`). Code: [`src/cert.rs`](src/cert.rs) (derivation),
  [`src/zmij.rs`](src/zmij.rs) (the model of zmij) and
  [`src/reference.rs`](src/reference.rs) (the specification);
  [`tools/check_cert.py`](tools/check_cert.py) is an independent second
  derivation.
* Section 7: `proofs/zmij_render.cert`, the text (`write` after `to_decimal`).
  Code: [`src/render_cert.rs`](src/render_cert.rs), the format rules in
  [`src/render.rs`](src/render.rs) (`zmij_style`), and
  [`tools/check_render.py`](tools/check_render.py).
* Section 8: the mechanical link between the model and the real crate,
  [`research/floatproof/link/`](../../research/floatproof/link/).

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

What is not part of this statement, and where it is covered:

* **The model is linked to the real code mechanically** (section 8). The
  certificate is about `src/zmij.rs`, an integer transcription of zmij
  1.0.23's `to_decimal`. Every one of the 1,185 tokens of the real
  `to_decimal` and its six helpers is accounted for by a checked alignment
  with the model (`token_link.py`), and the real code, compiled unchanged from
  the pinned crates.io tarball, is run at every decision point the
  certificate names (each `S`, `K` and `I` line and one significand per gap
  and parity, 0 missing) with every per-binade constant compared, in six
  build configurations.
* **Rendering (digits and exponent to text) is proved by class enumeration**
  (section 7). `proofs/zmij_render.cert` lists, for every class of
  `to_decimal` result (22,905), the text zmij's `write` produces; it is
  derived from written format rules, re-derived from the same rules in
  Python, and reproduced byte for byte by the real writer. Digit extraction
  is checked on every input it can receive.
* Zero, infinities and NaN do not reach `to_decimal`. Zero is written by its
  own branch (`0.0`, `-0.0`, run by the link check); serde_json writes
  infinities and NaN as `null` before zmij is called.

Together: for every finite f64 and f32, serde_json 1.0.157's text is the
format rules of section 7 applied to the shortest, closest, ties-to-even
decimal of section 1. The scope and the parts that are argued rather than
run are listed in section 7.6 and 8.4.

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

* Rendering (section 7): the trust base is the four written rules and two
  implementations of them (Rust `zmij_style`, Python `check_render.py`),
  Lemma D's runs, and the reading of `write` in the copy-or-constant lemma.
  Three planted rendering defects are each rejected (section 7.5).
* Link (section 8): the Rust compiler that builds zmij's own source, the three
  edits of `probe_write` (printed on every run), the tokenizer of
  `token_link.py`, and the reasons of the 18 `equiv` entries.
* Upstream: the C++ zmij repository proves its regular binary64 path in Lean
  (`test/Zmij.lean`, August 2026, `extra_shift = 9`). The Rust port that
  serde_json uses kept the earlier `extra_shift = 6` constants and has the
  f32, subnormal and irregular paths, which this certificate covers. The two
  results are independent and agree where they overlap in method, not in
  constants.

## 7. From the decimal to the text

### 7.1 Statement

For every finite nonzero f64 (f32) bit pattern, zmij 1.0.23's `write` (so
serde_json 1.0.157's `to_string`) produces exactly the text that the format
rules below give for the decimal `to_decimal` returned, with `-` in front of
a negative value. With section 1, the text is the rules applied to the
shortest, closest, ties-to-even decimal.

### 7.2 The format rules

Let `d1 d2 ... dn` be the significant digits (no trailing zeros) and `E` the
scientific exponent, so the value is `d1.d2...dn * 10^E`. zmij writes
positionally when `E` is in its window `W`, which is `-5..=15` for f64 and
`-6..=12` for f32 (zmij's `FIXED_DEC_EXP`; the C++ upstream uses `-4..=15` and
`-4..=6`):

1. `E` in `W` and `n - 1 <= E`: the digits, `E + 1 - n` zeros, `.0`
   (`1234e7` is `12340000000.0`, `1e0` is `1.0`).
2. `E` in `W` and `0 <= E < n - 1`: the digits with `.` after `d(E+1)`
   (`12.34`).
3. `E` in `W` and `E < 0`: `0.`, then `-E - 1` zeros, then the digits
   (`0.001234`).
4. Otherwise: `d1`, then `.` and `d2...dn` if `n > 1`, then `e`, then `+` if
   `E >= 0` and `-` if not, then `|E|` without leading zeros (`1.234e+33`,
   `5e-324`).

`zmij_style` in [`src/render.rs`](src/render.rs) implements these four rules
and nothing else; [`tools/check_render.py`](tools/check_render.py) implements
them again in Python.

### 7.3 Classes and the domain lemma

`write` receives `ToDecimalResult { sig, exp, last_digit, has_last_digit }`.
The value is `sig * 10^(exp+1)` without a last digit and `(10 * sig +
last_digit) * 10^exp` with one. The *class* of a result is

* `c`, the number of digits of `sig`;
* `l`, `has_last_digit`;
* `m`, when `l = 0`, the number of digits of `sig` up to its last nonzero one;
* `E = exp + c`, the scientific exponent.

**Domain lemma.** For a normal value, `to_decimal` returns `sig = integral`
(after `round_up`), with `c` in `{15, 16}` (f64) or `{6, 7, 8}` (f32), and
`E` in `-324..=308` (f64) or `-45..=38` (f32). `floatproof zmij-render`
re-derives this for each of the 2,046 + 254 regular binades of the zmij
certificate from the exact bounds of `floor(sig * 2^e / 10^(k+1))` over the
binade (f64 integral in `450359962737049..=8997827589086392`, f32 in
`838860..=16615349`). The written last digit is in `1..=9` because the zmij
certificate checks it.

The certificate enumerates every combination of those ranges: 20,889 f64
classes (693 positional, 20,196 scientific) and 2,016 f32 classes (456
positional, 1,560 scientific). Some combinations no value reaches; including
them costs nothing.

### 7.4 Why one template per class is a proof

**Lemma D (digit extraction).** `to_digits(sig)` returns the ASCII digits of
`sig`, zero-padded on the left to 16 (f64) or 8 (f32) bytes, and the number
of bytes up to the last nonzero one. Checked by running zmij's own code
(`zmij-link digits`) on every input it can get:

* f32: `sig < 10^8` after the writer widens a 6-digit `sig` to 7. All 10^8
  values.
* f64: `sig` in `[10^14, 10^16)`. The code splits it with exact integer
  division into `hi = sig / 10^8` and `lo = sig mod 10^8` and converts the two
  halves in separate 64-bit lanes (SSE2) or separate calls (portable code).
  Every SSE2 operation on them is lane-wise (`_mm_mul_epu32`,
  `_mm_srli_epi64`, `_mm_add_epi64`, 16- and 32-bit multiplies and shifts in
  `to_bcd_4x4`, a fixed `_mm_shuffle_epi32`), so the bytes of each half depend
  on that half alone. Run: every `lo` in `0..10^8` (with a varying `hi`),
  every `hi` in `10^6..10^8` with `lo = 0` and with `lo != 0` (the two
  branches of the length count), and 1,000,000 random pairs.

On SSE4.1 the f32 scientific path reads `unshuffled`, the byte reversal of
the digits before `'0'` is added (`digits = swap_bytes(unshuffled) +
0x3030...`); since every byte of `digits` is checked to be `'0'..='9'`, the
low lane of `unshuffled | '0'` is the same digits in reverse order. Its high
lane is replaced by the exponent string, `'0' + last_digit` and `.`.

**Copy-or-constant lemma.** Within a class, every byte `write` produces after
`to_decimal` is a constant or a copy of one significant digit, and the length
is constant. Reading `write` from the `to_decimal` call on:

1. `has_extra_digit = sig >= threshold` (`10^15`, f32 `10^7`) is `c = 16` (f32
   `c = 8`). `dec_exp = exp + MAX_DIGITS10 - 2 + has_extra_digit` is `exp +
   c = E` (f32: a 6-digit `sig` becomes `10 * sig + last_digit * l` and
   `dec_exp` drops by one, again `E`). So every branch below tests only `c`,
   `l`, `E`, or `num_digits`, which Lemma D makes a function of `c` and `m`.
2. Every store writes the `to_digits` bytes at an offset fixed by those, the
   byte `'0' + last_digit`, `'0'` fill, `.`, `e`, a sign, or the exponent
   digits (a table entry or `digits2` indexed by `E`).
3. The SSE4.1 f32 scientific path shuffles the register of step 1's digits
   with a table entry chosen by `(num_digits, has_last_digit,
   has_extra_digit)`; its length is the entry's minus one when `E` has one
   digit.

**Separating vectors.** For each class, `vectors()` draws digit vectors until
every free digit position takes at least two values and every two free
positions differ in some vector (4 vectors for 22,821 classes, 5 for 84). For a writer
that is copy-or-constant on the class, the outputs on such a set determine
the source of every byte uniquely (a constant column, or the one position
whose digit equals the column in every vector), and therefore the output on
every member of the class. `derive()` rejects a writer whose outputs are not
of that form, whose length varies within a class, whose negative output is
not `-` and the positive one, or that copies the unwritten last digit.

The template of each class is written as text in which `A`, `B`, ... stand
for `d1`, `d2`, ... (`f64 16 1 16 -3 0.00ABCDEFGHIJKLMNOPQ`: 16 digits of
`sig`, a last digit, `E = -3`).

### 7.5 Three derivations, one file

* floatproof's `zmij_style` on the separating vectors (`floatproof zmij-render
  check`, 0.1 s). It goes through `zmij::interpret`, the same reading of a
  result that the zmij certificate uses, so the two certificates compose.
* `tools/check_render.py` builds each template straight from the four rules,
  with no vectors and no writer.
* zmij's own `write`, compiled from the pinned crate (section 8), fed each
  vector as the `to_decimal` result (`zmij-link render`), in all six build
  configurations.

All three print `proofs/zmij_render.cert` byte for byte (22,905 class lines,
fnv `791b23563328760b`). The real writer never writes past byte 24 of its
24-byte buffer (the probe buffer is 64 bytes filled with `0xff`, and the
furthest byte touched is recorded).

**Subnormals (lemma N).** For a subnormal, `write` first normalises:
`dec_sig = 10 * sig + last_digit * l`, then `dec_sig *= 10, dec_exp -= 1`
while `dec_sig < threshold`, then `sig = div10(dec_sig)`, `last_digit =
dec_sig - 10 * sig`, `has_last_digit = last_digit != 0`. The value is
unchanged at every step; `div10(x) = floor(x * ceil(2^64 / 10) / 2^64)` equals
`x / 10` for `x < 2^62` (the error is `0.4 * x / 2^64 < 0.1`), and `dec_sig <
10^17` here. The loop count and the source of every digit depend only on the
digit count of `sig`, so again the class decides everything. The subnormal
section of the zmij certificate bounds the input: `sig` has at most 16 (f32:
7) digits, or 0 digits when the value is its last digit alone (`5e-324`), and
`E = k + c` with `k` fixed. `zmij-link subnormal` runs `write`'s subnormal
branch on separating vectors of all 153 f64 and 36 f32 such classes and
requires the same templates as the rules give. Planting `threshold / 10` in
the loop makes it fail.

**Mutation test.** Three rendering defects planted in `zmij_style` must each
change the certificate (`floatproof zmij-render mutate`):

| mutation | classes that differ |
|---|---:|
| positional window ends one early (`E = 15` for f64, `12` for f32, written in scientific notation) | 57 |
| zero fill after `0.` missing (`0.001234` written as `0.1234`) | 252 |
| negative exponent written with `+` | 11,463 |

### 7.6 Scope

Run (each in all six configurations of section 8): x86_64 with SSE2 (the
default build), x86_64 with SSE4.1 (the shuffle-table f32 writer), the
portable code that wasm32, riscv64 and other targets compile (selected on
x86_64 with `--cfg miri`, which zmij uses only as `not(miri)` to switch SIMD
and `asm!` off), and `opt-level = "s"` (computed shift and power-of-ten
tables, a digit-pair exponent writer) with each of the three.

Not run: aarch64 NEON (its `to_digits`, its shuffle writer and
`AArch64Mem` loads), Apple targets (`USE_UMUL128_HI64` switches two integer
formulas: the decimal exponent, checked equal for every exponent in
`-1200..1100` by `zmij.rs` test `decimal_exponent_formulas_agree`, and the
hundreds digit of `|E|`, checked for `0..=400` by
`exponent_hundreds_digit_formulas`), big-endian and 32-bit targets. For
those, the statement rests on the source being the same code, not on a run.

## 8. The mechanical link to the real crate

The model (`src/zmij.rs`) and the format rules are floatproof's own code.
Sections 1 to 7 prove facts about them. This section ties them to zmij
1.0.23 itself, without trusting a transcription.

### 8.1 The probe crate

[`mkprobe.py`](../../research/floatproof/link/mkprobe.py) takes
`zmij-1.0.23.crate` from the cargo cache or static.crates.io, refuses any
file whose sha256 is not
`29666d0abbfad1e3dc4dcf6144730dd3a3ab225bbbdac83319345b1b44ccfc1b`, and
writes a crate whose `src/lib.rs` is zmij's, byte for byte, with a `probe`
module appended. A child module can call the private functions, so the probe
exposes zmij's own `to_decimal`, `to_digits`, `write`, tables and exponent
formulas without editing them. The one generated function, `probe_write`, is
`write` with three textual edits (listed in `mkprobe.py`, printed on every
run): its name, and the two `to_decimal` calls replaced by a parameter, so the
writer can be fed any result. `zmij-link` (`research/floatproof/link/check`)
links the probe and floatproof together.

### 8.2 Decision points and constants

`zmij-link points` reads `zmij_f64.cert` and `zmij_f32.cert` and runs zmij's
own `to_decimal` at

* every `S` significand (5,439 f64, 3,327 f32);
* for every `K` residue class (357, 114) its first and last member and the
  members one period in from each end;
* every power of two (`I` lines, 2,046 and 254), the irregular path;
* one significand per gap and parity: the first significand of the binade
  whose position lies strictly inside the gap, at least `RADIUS` from both
  cuts, found in `O(log D)` by a Euclid-like search on `sig * N mod D`
  (`bigint::first_mod_window_parity`, tested against brute force). Of 53,214
  f64 (gap, parity) pairs, 206 hold no significand of that parity; the rest
  (53,008) are run, and a pair the search misses counts as missing. f32: 6,416
  of 6,622. The empty pairs sit in the 17 binades from `2^-11` to `2^10`, where
  `D` is small; the count is the same for both widths because the binades
  are the same.

Each result must equal the model's field by field, and `write`, unchanged,
must print the same text as `zmij_style` applied to the specification's
decimal, in both signs. For every binade it also compares zmij's decimal
exponent, shift (from the table or computed) and 128-bit power of ten (from
the table or Dougall Johnson's compression under `opt-level = "s"`) with the
model's. Totals: 61,921 f64 and 10,453 f32 significands, 0 mismatches, 0
missing.

### 8.3 Token alignment

[`token_link.py`](../../research/floatproof/link/token_link.py) tokenises
zmij's `to_decimal`, `umul128`, `umul128_hi64`, `umul128_add_hi64`,
`umul192_hi128`, `compute_dec_exp` and `compute_exp_shift` from the pinned
tarball (comments and attributes dropped) and walks
[`align.txt`](../../research/floatproof/link/align.txt): 45 entries whose
zmij snippets must cover those 1,185 tokens in order, with nothing left out.
Each entry has a kind and a reason:

| kind | entries | checked how |
|---|---:|---|
| same | 9 | after the listed renames, the right-hand side of each `let` occurs token for token in the model |
| equiv | 18 | the model snippets occur in `src/zmij.rs`; the reason states the rewriting (an inlined helper, a constant folded, a `u128` instead of a non-overflowing `u64`) |
| const | 4 | the per-binade value is compared at run time for every binade (8.2) |
| exhaust | 1 | the irregular path: all 2,046 + 254 inputs run |
| shape | 10 | signatures and dispatch |
| debug | 2 | `debug_assert!`, compiled out of release builds |
| barrier | 1 | an empty `asm!` comment, no instruction |

### 8.4 What the link does and does not give

The alignment shows that the real `to_decimal` performs the model's
operations, up to the stated rewritings; the runs show that the compiled
code agrees with the model at every point where the certificate's argument
could tell two threshold functions apart, and that every constant the
argument uses is zmij's. A transcription error would have to be invisible
to both. The `equiv` reasons are read by a person, not by a prover; each one
is a single local rewriting, and the runs at the decision points would show
most wrong ones. As a check of the check, planting zmij's `FIXED_DEC_EXP`
upper end at 14, or dropping the `+6` from `biased_half`, in the generated
probe made `zmij-link` fail (the second at the two f64 significands that
section 6 singles out, raw 209 and raw 1239, among others); so did a
subnormal loop bound of `threshold / 10`.

`make verify` runs the token alignment and the link in the default
configuration (about 5 s on 4 vCPU, build included); `make verify-full` runs the
other five configurations. Without the cargo cache or network the link gate
fails as UNVERIFIED rather than passing.

## 10. The yy certificates (yyjson 0.13.0 and yy_double.c)

`proofs/yyjson_f64.cert`, `proofs/yyjson_f32.cert` and `proofs/yy_f64.cert`
apply sections 2-4 to ibireme's yy algorithm. Code:
[`src/yy.rs`](src/yy.rs) (models), [`src/yycert.rs`](src/yycert.rs)
(derivation), [`tools/check_cert_yy.py`](tools/check_cert_yy.py) (independent
derivation).

### 10.1 Targets

| certificate | C function | source |
|---|---|---|
| `yyjson_f64.cert` | `f64_bin_to_dec` | yyjson 0.13.0 `src/yyjson.c` (tag commit 6447536, same code on master be9bd74) |
| `yyjson_f32.cert` | `f32_bin_to_dec` (used by `YYJSON_WRITE_FP_TO_FLOAT` and float values) | same file |
| `yy_f64.cert` | `f64_bin_to_dec` | c_numconv_benchmark bdacf33 `vendor/yy_double/yy_double.c` |

The two `f64_bin_to_dec` share the yy fast path but differ where it gives up:
yyjson calls a Schubfach implementation (round-to-odd with the table entry
plus one), yy_double.c runs yy's own "full path", which settles exact ties by
parity. Both are certified; yyjson is the code people run. Not covered:
`YYJSON_WRITE_FP_TO_FIXED` (`f64_bin_to_dec_fast`, not shortest by design) and
builds with `YYJSON_DISABLE_FAST_FP_CONV` (libc `snprintf`).

**Statement.** For every finite nonzero f64 (f32) bit pattern, the model's
`sig_dec * 10^exp_dec` equals the specification of section 1 after removing
trailing zeros (the writers strip them).

### 10.2 What yy computes

With `10^k <= 2^e < 10^(k+1)` (`k = (e * 315653) >> 20`, checked per
binade) and the table entry `P` of `10^-k` (128 bits, rounded down; f32 uses
its high 64 bits), the fast path forms

    s_hi * 2^f + s_lo = Q = floor(sig * P * 2^(h+1) / 2^64)      f = 64
                          = floor(sig * P_hi * 2^(h+1) / 2^32)   f = 32 (f32)

so `s_hi` counts units of `10^k`. It then looks only at `mod = s_hi % 10` and
`s_lo`: with `c = (mod << (f-4)) | (s_lo >> 4)`, `half_ulp = P_hi >> (4-h)`
(f32 `>> (36-h)`), `t0 = 10 << (f-4)`, `t1 = c + half_ulp`:

* give up if `s_lo == 2^(f-1)`, if `half_ulp == c`, or if `t0 - t1 <= 1`
  (wrapping);
* otherwise round down to the coarse grid if `half_ulp >= c`, up if
  `t1 >= t0`, else print `s_hi` rounded to nearest (`s_lo >= 2^(f-1)`).

`t0 - t1 <= 1` is the one-unit bias from the blog post ("2e2, not 19e1"):
the fast path refuses to decide when the upper end of the interval is within
one unit of the next multiple of ten. In units of `U = 10 * 2^f` per coarse
step, every decision is a threshold function of `R = Q mod U`
(`mod = R >> f`, `s_lo = R mod 2^f`, `c = floor(R / 16)`), and
`Q div U = floor(s_hi / 10)` is the coarse index. That is section 3 with
`2^F` replaced by `U`.

### 10.3 Derivation

The exact counterpart is `x = sig * 2^e / 10^(k+1) * U mod U`, and again
`|Q - (n * U + x)| < 2` from `|sig_max * kappa| < 1` (`margin=`). Per binade:

1. **Cuts** (48 for f64 after deduplication): the fast path's thresholds,
   each half an integer below the first integer `R` on the new side
   (`16*half_ulp`, `16*half_ulp + 16`, `U - 16*half_ulp - 16`, `U -
   16*half_ulp`, `U - 16*half_ulp + 16`, the nine `j * 2^f`, and `t` and `t +
   1` for the ten tie points `t = (2j+1) * 2^(f-1)`), plus the specification's
   `delta`, `U - delta`, ten digit midpoints, `0` and `U`.
2. **Fallback regions.** The three give-up sets are intervals of `R`
   (`[16*half_ulp, 16*half_ulp + 15]`, `[U - 16*half_ulp - 16, U -
   16*half_ulp + 15]`, the ten tie points). Each becomes a window widened by
   `RADIUS`, so a significand whose `R` falls in one has its `x` in a window.
3. **Gaps** between cuts wider than `2*RADIUS` get one evaluation of the fast
   path, compared with the specification for both parities. A gap where the
   fast path gives up must lie inside a window (checked); it is not
   evaluated.
4. **Windows**: significands listed by `floor_sum` bisection and run through
   the whole model (fast path and fallback) against the big-integer reference
   (`S` lines), or, where `D` is small, **residue classes** (`K` lines). In a
   class `x` is fixed and `R` takes at most three values; each one where the
   fast path decides must give the specification's answer. If any gives up:
   * yy_double.c: the full path is also a function of `R` and the parity
     (it uses `sig_hi & 1 = mod & 1`), so it is evaluated the same way
     (`/y` in the line);
   * yyjson: Schubfach is checked for the whole class (`/s`). Its state is
     `(floor(N/2^A), sticky)` for each of `vbl`, `vb`, `vbr`, where `N` is the
     exact product `(4*sig + offset) * 2^(h+1) * (P + 1)`, `A = 128` (f32:
     64) and sticky is `floor(N / 2^(A/2)) mod 2^(A/2) > 1`. Taken relative to
     `40 * (n - 1) * 2^A`, each `N` moves by the same constant when `sig`
     moves by `D` (with `P*` the unrounded table value, `4 * D * 2^(h+1) * P*
     = 40 * N_r * 2^A` where `2^e / 10^(k+1) = N_r / D`, so the step is
     `4 * D * 2^(h+1) * (P + 1 - P*)`), so the high part is monotone along the
     class and the sticky
     bit is monotone while the high part is fixed. Equal states at the first
     and last member of each parity therefore mean one state for all of them,
     and Schubfach's result minus `10 * n` depends only on that state and the
     parity (its comparisons are against `4*s`, `40*sp` and `4*s + 2`, all
     moved by the same multiple of 40). The certificate checks the two states
     and Schubfach's actual result at both ends against the specification.
5. **Powers of two** (`sig_raw == 0`, 2,046 for f64): one by one (`I` lines).
   yyjson sends them all to Schubfach; yy_double.c treats `sig_bin == 2^52`
   as irregular, which includes `2^-1022` (raw 1, whose interval is in fact
   symmetric); its output is still the shortest.

### 10.4 Numbers

| | yyjson f64 | yyjson f32 | yy_double.c f64 |
|---|---:|---:|---:|
| sections | 2,047 | 255 | 2,047 |
| gap evaluations (x 2 parities) | 45,024 | 5,600 | 45,024 |
| significands checked one by one | 10,582 (3,614 through Schubfach) | 5,966 (2,228) | 10,582 |
| residue classes | 659 (39,283,582,901,543,433 significands; 236 with Schubfach) | 215 (73,165,400; 74) | 659 (236 with the full path) |
| powers of two | 2,046 | 254 | 2,046 |
| failures | 0 | 0 | 0 |

The value `1.3076622631878654e65` (`raw 1239 sig 0x13de005bd620df`), which
the author's `verify.py` reports as "enters an incorrect branch but
coincidentally produces the correct result", is an `S` line in both f64
certificates. Its computed `s_lo` is exactly `2^63` while the exact fraction
is 0.69 units above, so the fast path gives up. yy_double.c's full path takes
it for an exact tie and, because `s_hi = 13076622631878653` is odd, rounds up
to the even neighbour, which happens to be the right answer; yyjson's
Schubfach gets it right without luck.

### 10.5 Mutations and harmless variants

`floatproof yy-cert mutate` injects 8 defects; each makes the derivation fail
(the gate stops at the first failure):

| # | defect | first rejected by |
|---|---|---|
| 1 | drop the one-unit bias (`t0 - t1 <= 1` becomes `== 0`; yy_double.c's full path no longer treats `t0 - t1 == 1` as a tie) | yyjson f32 raw 3 |
| 2 | drop the exact-tie check `s_lo == 2^63` | yyjson f32 raw 118 sig 0xa00000 (24414063e-10 instead of 24414062e-10) |
| 3 | drop the `half_ulp == c` check | yyjson f32 raw 1 |
| 4 | `half_ulp` one unit too small | yyjson f32 raw 3 |
| 5 | Schubfach with the floor table entry (no `+1`) | yyjson f32 raw 154 class |
| 6 | Schubfach ignores parity at the interval ends | yyjson f32 raw 152 class |
| 7 | Schubfach rounds an exact midpoint up | yyjson f32 raw 118 sig 0xa00000 |
| 8 | yy_double.c full path drops the `k == 0` rule for `t0 == t1` | yy_double.c raw 1077 class |

Dropping only the bias (`floatproof yy-cert explain 1`) gives 520 f32 and
3,085 f64 failures, of which 258 f32 and 563 f64 are concrete significands
checked one by one (the same 563 for both f64 targets). Each prints one digit
more than needed, the f64 analogue of the blog's `19e1`:

| input | with the bias | without |
|---|---|---|
| f32 `0x55015792` | `8.888832e12` | `8.888319e12`, 7 digits |
| f64 `0x46f0069efb362cda` | `5.20068999938048e33` | `5.200689999380479e33` |
| f64 `0x47f52d02c7e14af6` | `4.503599627370496e38` | `4.5035996273704956e38` |

`floatproof yy-cert variants` checks three changes that look like defects
and are not: the whole certificate still goes through with 0 failures if the
fast path uses the table entry rounded up (`P + 1`), if the irregular `k`
uses zmij's constant `131072` instead of `131237`, or if Schubfach's sticky
bit is `y_lo > 0` instead of `y_lo > 1`.

### 10.6 Trust base and the link to the C code

* Rust derivation and the Python one (`tools/check_cert_yy.py`: own yy
  transcription with Python integers, `check_cert.py`'s length-based
  reference and `floor_sum`) print the same bytes for all three files.
* `research/floatproof/harness-c` fetches the pinned C sources (SHA-256
  checked), compiles them unmodified with the system C compiler and checks:
  both `pow10_sig_table`s equal the model's table (668 rows); every value the
  certificates name (S, the first member of each K class, I) gives the same
  `(sig_dec, exp_dec)` in C and in the model, equals the certified digits,
  and the JSON writer's text parses back to the input; 1,000,000 seeded random
  f64 through both C versions; all 2,139,095,039 positive finite f32 through
  yyjson's `f32_bin_to_dec` equal the model (writer on every 251st). The
  model is tied to the C code by these runs, not by a mechanised link.
* Prior work: `verify.py` in the benchmark repository (2024) searches the
  boundary conditions of yy_double.c's f64 fast path with three-gap counting
  and reports the value above. It covers the fast path's give-up conditions,
  not the full decision, f32 or yyjson's Schubfach fallback, and produces no
  checkable artifact.
