# A full-range proof of Joffe's 64-bit date algorithm

**Claim.** Ben Joffe's "very fast 64-bit date algorithm"
([benjoffe.com/fast-date-64](https://benjoffe.com/fast-date-64), 2025), with the
published x64 constants, returns the proleptic Gregorian date of every day count
`d` in

```text
MIN_DAYS = -690,527,216,974,164   (-1,890,599,303,900-03-01)
MAX_DAYS =  690,527,217,032,721   (+1,890,599,308,000-02-29)
```

that is 1,381,054,434,006,886 consecutive days, and it is wrong on both neighbours
of that interval. So the range the article states is correct and exactly maximal.
The author reports no proof and estimates a month of CPU time for a brute-force
check of the range. The proof below reduces the range to 2,002,962 cases, each
checked by one comparison with a calendar. Two independent implementations of the
check (Rust and Python) run in 0.4 s and 7.5 s.

The range contains every `i64` count of Unix seconds (`i64::MIN / 86400` and
`i64::MAX / 86400` are about ±1.07e14 days). The same arithmetic with the same
constants appears in other implementations, for example the Rust crate `fasttime`
0.3.0 (`Date::from_days_since_unix_epoch`, checked step by step against
`civil.rs`), and the article has been proposed for LLVM libc
([llvm-project#208312](https://lists.llvm.org/pipermail/libc-commits/2026-July/062553.html),
July 2026; not checked here). Where another implementation's code matches this
arithmetic step for step, the result applies to it too.

Reproduce:

```sh
cargo run --release -p fastdate --bin fastdate -- check-cert crates/fastdate/proofs/joffe64.cert   # Rust checker, about 0.4 s
python3 research/fastdate/check_cert.py crates/fastdate/proofs/joffe64.cert                       # Python checker, about 8 s
```

## 1. The algorithm

From `src/civil.rs` (`joffe64_with`); all arithmetic is on `u64`, wraps modulo 2^64,
and `mulhi(a, b) = floor(a*b / 2^64)` uses the full 128-bit product.

```text
ERAS = 4726498270      D_SHIFT = 146097*ERAS - 719469      Y_SHIFT = 400*ERAS - 1
C1 = 505054698555331   = floor(2^66 / 146097)    r1 = 2^66 - 146097*C1 = 13357
C2 = 50504432782230121 = ceil(2^66 / 1461)       e2 = 1461*C2 - 2^66   = 317
C3 = 8619973866219416  = floor(2^64 / 2140)

rev  = D_SHIFT - d
cen  = mulhi(rev, C1)
jul  = rev + cen - cen/4
hi   = floor(jul*C2 / 2^64);  low = jul*C2 mod 2^64
yrs  = Y_SHIFT - hi
ypt  = mulhi(782432, low)
bump = ypt < 126464
n    = (yrs mod 4)*512 + (bump ? 191360 : 977792) - ypt
year = yrs + bump;  month = n / 65536;  day = mulhi(n mod 65536, C3) + 1
```

`rev` counts days backwards from `+1,890,599,308,000-02-29` (`rev = 0`).

## 2. civil_from_days

### 2.1 Coordinates

Write `rev = 146097*q + p` with `0 <= p < 146097` and `q >= 0`. One Gregorian era
is 146097 days, so the calendar date of `rev` is

```text
z = d + 719468 = 146097*ERAS - 1 - rev = 146097*(ERAS - q - 1) + w,   w = 146096 - p
date(rev) = (400*(ERAS - q - 1) + Y[w], M[w], D[w])
```

where `(Y[w], M[w], D[w])` is the date `w` days after 0000-03-01 (`0 <= Y[w] <= 400`).
The checker builds this table by walking the calendar one day at a time from
0000-03-01 (`Era::walk`, 30 lines; Python `walk_era`), and asserts that the walk
ends exactly at 0400-03-01.

### 2.2 Three invariants

Fix `p`. For each `q` define

```text
A(q) = cen - 4q        B(q) = hi - 400q        C(q) = ypt
```

**Lemma 1.** `A(q) = floor((p*C1 - q*r1) / 2^64)`, a non-increasing function of `q`.

*Proof.* `146097*C1 = 2^66 - r1`, so `rev*C1 = q*2^66 - q*r1 + p*C1`; divide by
2^64 and take the floor. `r1 >= 0`. ∎

**Lemma 2.** While `A` is constant, `J = p + A - floor(A/4)` is constant,
`jul = 146100*q + J`, and `B(q) = floor((J*C2 + 100*e2*q) / 2^64)` is
non-decreasing in `q`; `low = J*C2 + 100*e2*q - B*2^64`.

*Proof.* `cen = 4q + A >= 0`, so `floor(cen/4) = q + floor(A/4)` and
`jul = 146097q + p + 4q + A - q - floor(A/4)`. Then `146100*C2 = 100*(2^66 + e2)`,
so `jul*C2 = 400q*2^64 + 100*e2*q + J*C2`. `e2 >= 0`. ∎

**Lemma 3.** While `A` and `B` are constant, `low` is non-decreasing in `q` (slope
`100*e2`), so `C(q) = floor(782432*low / 2^64)` is non-decreasing. ∎

**Corollary (pieces).** For any `q0`, the set `{q >= q0 : (A,B,C)(q) = (A,B,C)(q0)}`
is an interval `[q0, q1]`: `A` can only fall, and once it falls it never returns;
inside a run of constant `A`, `B` can only rise; inside a run of constant `(A, B)`,
`C` can only rise.

### 2.3 The output on a piece

**Lemma 4.** If `(A, B, C)` is constant on `[q0, q1]`, then `month` and `day` are
constant there and `year = Y_SHIFT - B + bump - 400q`.

*Proof.* `yrs = Y_SHIFT - 400q - B (mod 2^64)`. Since `4 | 400q` and `4 | 2^64`,
`yrs mod 4 = (Y_SHIFT - B) mod 4` is constant, and `bump`, `n`, `month`, `day` depend
only on `yrs mod 4` and `C`. The year is `yrs + bump` read as `i64`; its true value
`Y_SHIFT - B + bump - 400q` has magnitude below 2^42. ∎

**Theorem.** On a piece, `output(rev) = date(rev)` for every `q` iff it holds for one
`q`: both sides have constant month and day, and the years differ by
`Y_SHIFT - B + bump - 400*(ERAS - 1) - Y[w] = 399 - B + bump - Y[w]`, which does not
depend on `q`.

### 2.4 Side conditions

The lemmas need `r1 >= 0`, `e2 >= 0`, and no wrap-around of `rev` or `jul`; `jul` is
monotone in `rev`, so checking `rev_max` suffices. Lemma 1 also gives
`A in {c(p), c(p) - 1}` as long as `q*r1 < 2^64`, and Lemma 2 gives
`B in {H, H + 1}` as long as `100*e2*q < 2^64`; both hold with a factor of more than
60,000 to spare at `q_max = 9,452,996,529`. `Domain::side_conditions` and the Python
checker test all of these.

### 2.5 The check

The domain `0 <= rev <= rev_max = D_SHIFT - MIN_DAYS` splits into 2,002,962 pieces.

* **Prover** (`proof::closed_form_pieces`): computes every breakpoint from the
  formulas above (`q*r1 <= f`, `L + 100*e2*q >= 2^64`, and the `q` where
  `floor(782432*low/2^64)` steps), evaluates the closed-form output of each piece,
  and compares it with the walked calendar. It never calls the production function.
* **Checker** (`proof::black_box_pieces`): evaluates only the production function
  `joffe64_with(&JOFFE64, d)` (the code `civil_from_days` runs). From each piece start
  it finds the piece end by galloping and binary search on "(A, B, C) unchanged",
  which is valid by the corollary, then compares both ends with the calendar and
  checks `days_from_civil` on both ends. 118,891,718 evaluations.
* **Python checker** (`research/fastdate/check_cert.py`): a third implementation in
  big-integer arithmetic. It re-derives every field of the certificate, enumerates the
  pieces in closed form, and also evaluates a bit-exact model of the algorithm at both
  ends of every piece to confirm the closed form.

All three produce the same 44-byte-per-piece record stream, whose SHA-256 is in
`proofs/joffe64.cert`:

```text
pieces = 2002962
pieces_sha256 = cda8157341420099f302b4a2b6c955b71b1741650851719d0fbe70a31a81e4c6
mismatches = 0
```

### 2.6 Maximality

* `d = MIN_DAYS - 1` gives `-1,890,599,303,900-02-29`, a date that does not exist (a
  century year not divisible by 400); the calendar says `-02-28`. This is the first `q`
  at which Lemma 1's `A` drops at `p = 109573`, a century boundary: `cen` is one too
  small, the Julian map skips the wrong leap day, and every later day of that century
  shifts. Larger `q` fails at more places.
* `d = MAX_DAYS + 1` makes `rev` wrap to 2^64 - 1 and gives `853,526,005,011-10-22`.

So the published interval is the largest interval around 0 on which the algorithm is
correct. `ERAS` only slides the window; `C1` sets its length, because Lemma 1's
error term `q*r1` is the first to bite.

### 2.7 How much slack the constants have

`fastdate margins` moves one constant at a time and re-runs the proof on the whole
range (the first failing change is confirmed by the black-box checker):

| constant | value | largest safe decrease | largest safe increase |
|---|---|---|---|
| C1 | 505054698555331 | 0 (-1 fails) | 0 (+1 breaks Lemma 1: r1 < 0) |
| C2 | 50504432782230121 | 0 (-1 breaks Lemma 2: e2 < 0) | 0 (+1 fails) |
| C3 | 8619973866219416 | at least 2^40 | at least 2^40 |
| 782432 | 782432 | 373 | 21 |
| 126464 | 126464 | 62 | 460 |
| 191360 | 191360 | 959 | 167 |
| 977792 | 977792 | 14 | 237 |

`C1` and `C2` have no slack at all: the published range uses all of their precision.
`C3` has a lot, and `fastdate variants` proves on the whole range the variant
`day = ((n mod 65536) * 2006994) >> 32`, a 32x32->64 multiply instead of a
64x64->128 one (useful on targets without a 128-bit product, such as wasm32).

`fastdate mutants` is the non-vacuity check in `make verify`: for single-unit changes
of every constant, the prover and the checker must produce the same pieces and the
same failing pieces. `C1 - 1` (64 failing pieces) and `C2 + 1` (63,300) are caught;
the others are equivalent, consistent with the table above.

## 3. days_from_civil

```text
jf = (M <= 2);  y = Y + 1890599308000 - jf;  m = M + 12*jf          (3 <= m <= 14)
c = y / 100
d = (1461*y / 4 - c + c / 4) + (979*m - 2919) / 32 + D - 690527218471659
```

Every division is exact integer division, and `1461*y/4 - c + c/4 = 365y + floor(y/4)
- floor(y/100) + floor(y/400)` is the number of days from March 1 of year 0 to March 1
of year `y` (March-based years). `(979m - 2919)/32` takes 12 values, the day offsets of
March..February. On the range, `4100 <= y <= 3,781,198,615,999`, so `1461*y < 2^53`
and nothing wraps. Adding 400 to `Y` adds exactly `146100 - 4 + 1 = 146097` days, so
checking one full era of dates proves every era; the checker checks five eras (both
ends of the range and the era of 1970), plus both ends of every piece above.

## 4. What the proof trusts

* the four lemmas above (paper);
* the walked calendar (`Era::walk`; the Python checker has its own);
* `u128` arithmetic in Rust and integer arithmetic in Python;
* SHA-256 (the crate's own implementation is tested against the FIPS 180-2 vectors);
* that `civil_from_days` calls `joffe64_with(&JOFFE64, ..)`, which is the function
  the checker evaluates.

Independent of the lemmas, `make verify` also compares `civil_from_days` with the
walked calendar on all 2^32 `i32` day counts (3.6 s), and `make verify-full` on
±2^35 days and 2^32 days at each end of the range.

## 5. The SIMD kernel

The batch RFC 3339 formatter (`src/simd.rs`) restricts itself to years 0000..9999 and
32-bit multiply-shift divisions (`vpmuludq`). `fastdate simd-proof` checks:

* the day/second split `((u >> 7) * 3257812231) >> 41 = u / 86400` for every one of
  the 2,465,386,875 values of `u >> 7` in range (exhaustive);
* every other multiply-shift constant on all of its reachable inputs;
* the AVX2 and AVX-512 kernels against the scalar formatter on every day of
  0000..9999 at 00:00:00 and 23:59:59, and on every second of six whole days.

Date and time of day are computed independently from the split, so this covers
every input of the kernel.

---

# Part II. The rest of Joffe's date and time series

Ben Joffe's articles after the 64-bit date algorithm each state a range for their
functions: [fast-day-of-week](https://www.benjoffe.com/fast-day-of-week) (280
functions for 8- to 64-bit inputs), [safe-date](https://www.benjoffe.com/safe-date),
[fast-leap-year](https://www.benjoffe.com/fast-leap-year),
[fast-time-of-day](https://www.benjoffe.com/fast-time-of-day) and the draft
[fast-ordinal-date](https://www.benjoffe.com/fast-ordinal-date). The code is
transcribed from the articles' repositories at pinned commits
([`research/fastdate/joffe-series/SOURCES.md`](../../research/fastdate/joffe-series/SOURCES.md)).
Sections 6 to 10 settle every stated range: each one is either proved and shown to be
exactly maximal (the inputs just outside it are wrong), or refuted with its smallest
counterexample. Functions without a stated range get their exact range too.

| what | how | result |
|---|---|---|
| 280 day-of-week functions (8/16/32/64-bit) | section 6 (all affine ones), exhaustive for 8/16/32-bit | every stated range exact; the 56 64-bit ones were only sampled before |
| leap year: Drepper-Neri-Schneider v3, Joffe fuzzy century 32-bit and `u32` | section 6 and exhaustive | exact (whole type) |
| leap year: 64-bit fuzzy century (`isleap64`, no stated range) | section 9 | right for every `i64` |
| leap year: Hüffner `u32`, `i16`, `u64` | exhaustive | exact: `0..=102,499`, all `i16`, `0..=5,965,232,499` |
| safe-date `to_date` (4 variants), `to_rata_die` | exhaustive | exact (every `i32`) |
| time of day V1 to V4, leap-second, ds/cs/ms, Consroe, Neri (32-bit) | exhaustive | every stated range exact |
| time of day, nanosecond versions (64-bit, no stated ranges) | section 10 | exact ranges, all at least 26 days; `ns2` every `u64` |
| ordinal date 32-bit | exhaustive | exact: `-869,850,215..=869,848,022` |
| ordinal date 64-bit (no stated range) | section 8 | exact: 1,381,054,434,006,886 days |
| month and day from ordinal | exhaustive (731 inputs) | repository code right; the article's text wrong on 2 inputs (section 7) |

The whole table is [`proofs/series.tsv`](proofs/series.tsv) (329 rows: 307 stated
ranges exact, 2 refuted, 20 without a stated range). The 64-bit rows are in the
certificate [`proofs/series64.cert`](proofs/series64.cert).

Reproduce:

```sh
cargo run --release -p fastdate --bin fastdate -- check-series crates/fastdate/proofs/series64.cert     # 0.2 s
python3 research/fastdate/joffe-series/check_series64.py crates/fastdate/proofs/series64.cert           # 1.2 s
cargo run --release -p fastdate --bin fastdate -- series-verify crates/fastdate/proofs/series.tsv       # every scan, ~11 min on 4 vCPU
```

## 6. Multiply-add-shift functions by residue classes

Every day-of-week function of the `Affine` shape and the fuzzy-century leap tests
compute, with `x` the input (sign-extended for signed types),

```text
v(x) = x*M + Z + sum_i floor(x / 2^s_i)   (mod 2^w)
```

and are right iff `v` lies in an interval `[a, b)` that depends only on `x mod P`.
For the day of week the result is the top three bits of `v`, so `[a, b) =
[r*2^(w-3), (r+1)*2^(w-3))` with `r` the right weekday code of `x mod 7`, and
`P = 7*2^max(s_i)`. For the leap tests `P = 400` (section 9).

**Lemma 6.1 (classes are affine).** Write `x = P*t + s` with `0 <= s < P`. Since every
`2^s_i` divides `P`, `floor(x / 2^s_i) = (P / 2^s_i)*t + floor(s / 2^s_i)` for every
integer `t`, negative too (arithmetic shifts are floors). So

```text
v = c_s + d*t  (mod 2^w),   c_s = s*M + Z + sum floor(s / 2^s_i),   d = P*M + sum P / 2^s_i.
```

Lift `v` to the integer `U(t) = c_s + d*t`, with `d` taken in `(-2^(w-1), 2^(w-1)]`.
The input is right iff `U(t)` is in `[a + k*2^w, b + k*2^w)` for some integer `k`.

**Lemma 6.2 (runs).** Let `t0` be the class element nearest above `x0` and suppose it is
right, with `U(t0)` in the lifted interval `I_k`. The `t >= t0` that keep `U(t)` in `I_k`
form a run `t0..=t_hi`, and `t_hi` is a division: `(b + k*2^w - 1 - c_s) div d` for
`d > 0` (symmetrically for `d < 0`, and every `t` for `d = 0`). If moreover
`|d| <= 2^w - (b - a)` (the side condition), the step that leaves `I_k` lands in the
gap `[b + k*2^w, a + (k+1)*2^w)`, so `t_hi + 1` is wrong: the run is exactly the right
inputs of the class near `x0`, and its two neighbours are counterexamples. The same
holds below `t0`.

**Theorem 6.3.** The largest interval around `x0` on which the function is right runs
from one past the largest class counterexample below `x0` to one before the smallest
counterexample above it, clipped to the input type. Its two neighbours are the first
counterexamples.

For every function, `x0` is 0 (or the bottom of an unsigned type), `t` ranges over the
class inside the input type, and a class whose interval is the whole circle (`b - a =
2^w`, every leap class with nothing to decide) is right everywhere. The prover
(`src/series/affine.rs`) computes all of this in closed form, without evaluating the
function. The certificate stores, per function, the hash of all `P` class records
`(s, c, d, a, b, t_lo, t_hi)`, the proved range and the counterexamples.

**The check.** `fastdate check-series` re-derives every certificate field with the
production code (`dow_value`, `fuzzy_value`) instead of the closed form: at both ends
of every run it evaluates the real function and requires `v = c_s + d*t` and the same
lifted interval, it requires the slope `v(t+1) - v(t) = d` from the real function, and
it evaluates every counterexample. `check_series64.py` does the same with its own
arithmetic and asserts the side condition. For the 8-, 16- and 32-bit functions the
same prover runs and an exhaustive scan of all `2^w` inputs agrees with it; the
32-bit `Hilo`, `Mulsub` and `Muladd` shapes are not affine and are only scanned.

**Results.** All 280 stated ranges are exact, including the 56 64-bit ones, which
the article's repository sampled (four chunks of 10^9 days and random dates). For
example `get_weekday_64e3_narrow` is right on exactly
`-230,584,300,921,369,397..=230,584,300,921,369,397` and wrong on both neighbours, and
`get_weekday_64e3`, which `Weekday::from_days` now runs, is right on every `i64`
(`M = floor((2^64-1)/7)`, shifts 2 and 5, `P = 224`, `d = -1`).

Single-unit mutants of `M` and `Z` (`fastdate series-mutants`, 236 of them) show which
constants are tight: 127 break the stated range, 109 keep it (mostly `Z +- 1` of
whole-type functions); prover and checker agree on every one.

## 7. Exhaustive results (32-bit and smaller)

Every function with at most 2^32 inputs is scanned on all of them against an
independent reference (Hinnant's algorithm in `i128` for dates, `%` and `/` for times),
in parallel, recording the largest right interval around the bottom of the range, its
neighbours and the number of wrong inputs in the type. Results:

* **safe-date.** `article_2`, `article_2_l1`, `fast32_v1_wide` (x86 and ARM variants)
  `to_date`, and `to_rata_die` on the date of every `i32` day: right on every `i32`,
  as stated.
* **Time of day.** V1 right on every `u32`; V1 with fixed point, V3, V3 64-bit:
  `0..=2,257,198`; V2 and V2 64-bit: `0..=2,255,818`; V4: `0..=115,199`; leap-second
  versions 0 to 2: `0..=86,400`; `ms2`: every `u32`; Consroe 1 and 2:
  `0..=1,198,378` and `0..=41,288,398`; Neri: `0..=97,612,918`. Every stated range is
  exact. Without a stated range: V3b `0..=2,255,818`, V3c and V3 64-bit b
  `0..=2,257,198`, `ds1` `0..=1,187,998`, `cs1` `0..=13,055,998`, `cs2`
  `0..=225,581,899`, `ms1` `0..=2,257,198,999`, Neri fixed point `0..=97,612,918`.
* **Leap year.** Drepper-Neri-Schneider v3, Joffe's fuzzy century (`i32` and `u32`)
  and the 16-bit fuzzy century: whole type. Hüffner `u32`: exactly `0..=102,499` as
  stated (102,500 is a century year it calls leap); Hüffner `i16` with bias 32,800:
  every `i16`; Hüffner `u64`: scanned on `0..=` its stated bound `+ 2^24`, right on
  exactly `0..=5,965,232,499` as stated, wrong on 5,965,232,500. So these Hüffner
  constants cannot be widened to more of `u64` or to `i64`; section 9's test covers all
  of `i64`.
* **Ordinal date, 32-bit.** Right on exactly `-869,850,215..=869,848,022`, the stated
  range, and wrong on both neighbours. The repository's 64-bit version with its
  `int32_t` input is right on every `i32`.
* **Month and day from an ordinal.** The repository code
  (`ordinal <= 59 + leap`) is right on all 731 inputs (365 common, 366 leap), for both
  `SCALE = 1` and `SCALE = 2`. The article's pseudo-code has `ordinal < 59 + leap`
  instead and returns February 30 for ordinal 59 of a common year and ordinal 60 of a
  leap year (`FINDINGS.md` section 6). `fastdate::month_day_from_ordinal` is the
  repository version.

`make verify` does not repeat the 2^32 scans (about 10 minutes on 4 vCPU). It recomputes
the cheap rows (every proof, every small domain) and checks every other committed row:
its recorded counterexample is wrong, and the first and last 2^16 inputs of its range
and 2^16 inputs spread over it are right. `make verify-full` reruns every scan and
requires the table to come out byte for byte.

## 8. The 64-bit ordinal algorithm

`ordinal_benjoffe_fast64.hpp` takes an `int32_t` day number. With an `i64` input
(`src/ordinal.rs`, `ordinal64_with`), all arithmetic on `u64`, wrapping:

```text
C1 = floor(2^66/146097) = 505054698555331     146097*C1 = 2^66 - r1,  r1 = 13357
C2 = ceil(2^66/1461)    = 50504432782230121   1461*C2   = 2^66 + e2,  e2 = 317
CUT = floor(2^64*365/36525)
day  = days + 146097*ERAS + 719528            (days from 0000-01-01, plus ERAS eras)
cen  = floor(day*C1 / 2^64);   cpt = day*C1 mod 2^64
ijy  = (cen mod 4 == 0) or cpt > CUT
jul  = day + cen - floor(cen/4)
yrs  = floor(jul*C2 / 2^64);   ypt = jul*C2 mod 2^64
year = yrs - 400*ERAS;  ordinal = floor(ypt*1461 / 2^66) + ijy;  leap = (yrs mod 4 == 0) and ijy
```

### 8.1 Pieces

Write `day = 146097*q + p` with `0 <= p < 146097`. Then `day*C1 = 4q*2^64 + p*C1 -
q*r1`, so

```text
cen = 4q + A,     A = floor((p*C1 - q*r1) / 2^64),     cpt = p*C1 - q*r1 - A*2^64
jul = 146100q + J,     J = p + A - floor(A/4)
yrs = 400q + B,   B = floor((J*C2 + 100*e2*q) / 2^64),   ypt = J*C2 + 100*e2*q - B*2^64
O = floor(ypt*1461 / 2^66)
```

and the outputs are `year = 400(q - ERAS) + B`, `ordinal = O + ijy`, `leap = (B mod 4
== 0) and ijy`. The calendar gives `400(q - ERAS) + Y[p]`, `ord[p]`, `leap[p]` for the
date `p` days after 0000-01-01 (one walked era). So for fixed `p` the output is right
iff `(B, O + ijy, leap)` matches the era table, and `q` enters only through the
invariants `(A, ijy, B, O)`.

**Lemma 8.1 (monotone invariants).** For fixed `p`, as `q` grows: `A` is
non-increasing; while `A` is fixed, `cpt` decreases, so `ijy` is constant (if `A mod 4
= 0`) or true then false; `J` is fixed, so `B` is non-decreasing; while `A` and `B` are
fixed, `ypt` increases, so `O` is non-decreasing. A **piece** is a maximal run of `q`
with all four constant. On a piece the output is right for every `q` iff it is right
for one, and equal invariants at both ends of a run of `q` imply equal invariants in
between.

**Lemma 8.2 (no overflow).** For `0 <= day < 2^64 / 2` the products fit in 128 bits and
`jul < 2^64`, so the formulas above are exact. Below `day = 0` the addition wraps.

### 8.2 The check

`fastdate series-cert` lists the pieces of every `p` in closed form for `0 <= day`, up
to the first wrong piece. `check-series` evaluates the production function at both
ends of every piece, requires the four invariants (read back from the trace) to be the
closed form's, compares the output with the walked era, and evaluates the first wrong
day above and the day below `day = 0`. `check_series64.py` repeats this with its own
era walk and arithmetic.

### 8.3 Result

The algorithm is right for every `day` in `0..L`, `L = 1,381,054,434,006,886`
(146,098 pieces: `q` runs from 0 to 9,452,996,529, and one `p` has two pieces), and
wrong on both neighbours:

* `day = L` is January 1 of a year `= 300 (mod 400)` (`q = 9,452,996,529`, `p =
  109,573`). By then `q*r1` has moved `cpt` past `CUT`, `ijy` is true, and the
  algorithm calls a century year a leap year.
* `day = -1` wraps to `2^64 - 1` and gives an unrelated date.

The interval does not depend on `ERAS`, which only translates it:

| constants | proved days | dates |
|---|---|---|
| published, `ERAS = 5,000,000,000` | `-730,485,000,719,528..=650,569,433,287,357` | -2,000,000,000,000-01-01 to 1,781,198,611,899-12-31 |
| fastdate, `ERAS = 4,726,498,260` | `-690,527,217,010,748..=690,527,216,996,137` | about ±1.89e12 years around 1970 |

For the published constants the first wrong day is 1,781,198,611,900-01-01 (reported as
day 1 of a leap year; it is a common year), and one day before the start the year comes
out as -962,926,697,012. The range has the same length as `civil_from_days`' in
section 2.

### 8.4 Balanced range

The repository's comment asks for a range balanced around zero. Since `ERAS` only
translates `0..L`, the best choice puts 1970 in the middle: `ERAS = 4,726,498,260`
puts the centre of the range 7,306 days (20 years) before 1970, the closest a whole
number of eras can get. `fastdate::ordinal_from_days` uses it;
its range contains every `i64` count of Unix seconds. `fastdate ord64-range` prints the
range for the published and the balanced constants.

## 9. Leap years for every `i64`

`isleap64_benjoffe` in the repository's `leap_tests.cpp` (credited there to reddit user
`sporule`; no range is stated) is the fuzzy-century test with 64-bit constants:

```text
v   = (y + bias) * 1106804644422573097  (mod 2^64),   bias = floor(2^63/100)*100
cen = v < 737869762948382065
leap = (y & (cen ? 15 : 3)) == 0
```

Over-reporting `cen` near centuries is harmless as long as it never decides. Per class
`s = y mod 400` the test needs:

* `s` not a multiple of 4, or `s` a multiple of 400, or `s` a multiple of 16: nothing
  (both masks give the right answer);
* `s` a multiple of 4 but not of 100 or 16: `cen` false, `v >= cut`;
* `s` a multiple of 100 but not of 400: `cen` true, `v < cut`.

That is section 6's shape with `M = 1106804644422573097`, `Z = bias*M mod 2^64`, no
shifts, `P = 400`, and slope `d = 400*M mod 2^64 = 16`. The side condition holds, and in
every class the run around 0 covers the whole class inside `i64`: the test is right for
every `i64` year (certificate section `isleap64_benjoffe (sporule)`, re-derived by both
checkers, and the 32- and 16-bit fuzzy tests agree with an exhaustive scan).
`fastdate::is_leap_year` now runs it; the unit tests also compare it with the textbook
rule on every year within 10^6 of zero, of `i64::MIN` and of `i64::MAX`.

## 10. Nanosecond time of day

The `ns1` to `ns6` functions of the time-of-day repository split a `u64` count of
nanoseconds since midnight into hour, minute, second and nanosecond. Their ranges are
not stated. They are too large to scan, but each of them computes quotients of `t`
(`time` ~ `t/10^9`, and for `ns2` and `ns3` also `tmin` ~ `t/(6*10^10)` and `hour` ~
`t/(3.6*10^12)`) and derives everything else from those quotients and from `t - C`.

**Lemma 10.1.** On second `k`, `t` in `[k*10^9, (k+1)*10^9)`, the reference is `(h(k),
m(k), s(k), t - k*10^9)`. Each quotient is a floor of a non-decreasing function of `t`
(computed exactly in `u128` by `quot_ns*` in `src/series/transcribed.rs`), and every
`u64` product that could wrap is non-decreasing in `t`. If at both ends of the second
the quotients equal `(k, floor(k/60), floor(k/3600))` and nothing wraps at the upper
end, then the quotients are constant on the second, the function's own `u64` and `u32`
intermediates are constant, and the output is `(h, m, s, (t - C) mod 2^32)` for
constants `h, m, s, C`. It is then right on the whole second iff it is right at one end.

`fastdate series` checks both ends of every second in order (about 2 * 1.8e10
evaluations for the whole `u64`, in parallel) and scans the first second that fails
exhaustively for the first wrong `t`:

| function | right on exactly | first wrong `t` | limited by |
|---|---|---|---|
| `ns1`, `ns4` | `0..=2,255,818,999,999,999` (26.1 days) | 2,255,819,000,000,000 | the seconds-to-h:m:s step |
| `ns2` | every `u64` | none | |
| `ns3` | `0..=2,167,199,999,991,807` (25.1 days) | 2,167,199,999,991,808 | `hour` (multiply-high) is one too large |
| `ns5` | `0..=94,559,031,295,487` (26.3 hours) | 94,559,031,295,488 | `(t>>9)*99881871` wraps `u64` exactly there |
| `ns6` | `0..=233,500,999,999,487` (64.9 hours) | 233,500,999,999,488 | `time` (multiply-high) is one too large |

Every one covers at least one day plus a leap second (86,401 s).

## 11. What part II trusts, and the gates

* Lemmas 6.1-6.2, 8.1-8.2 and 10.1 (paper);
* the references: Hinnant's algorithm in `i128` (tested against the walked era), the
  walked era (Rust; the Python checker walks its own), `/` and `%` for times;
* the transcriptions in `src/series/transcribed.rs` and `src/series/dow_table.rs`
  (generated from the C++ header by `gen_dow.py`). `research/fastdate/joffe-series/`
  has a script that compiles the original C++ at the pinned commits and compares
  digests with `fastdate series-digest`;
* `u128` arithmetic in Rust, integers in Python, SHA-256.

`make verify` (section `series` of the Makefile, about 6 s) re-derives the certificate
with the Rust and Python checkers, regenerates it byte for byte, rejects two tampered
copies, checks the table as in section 7, runs the mutants and the speed gates (Joffe
weekday <= 1.10x the previous `rem_euclid` version, fuzzy64 leap <= 1.6x
Neri-Schneider, ordinal64 <= 1.10x civil date plus a cumulative-days table, each
timed in the same process in rotating order, median of per-round ratios). The two
leap tests compile to the same instructions, Neri-Schneider with one more (a rotate);
how far apart they time depends on where the code lands, 1.00x to 1.41x on the
GitHub runners, so that gate only catches a slower test.
`make verify-full` reruns every scan (`fastdate series-verify proofs/series.tsv`).

# Part III. Go's `time` package (OP-10)

Every Go program that calls `time.Date`, `t.Date()`, `t.Year()`, `t.YearDay()`,
`t.Weekday()` or `t.ISOWeek()` runs the code below. Go's tests check one million
consecutive days from its internal epoch (about 2,700 years) and January 1 of 9,999
years; the range is about 5.8e11 years. This part proves the code correct on all of
it and finds where exactly it stops being correct.

Reproduce:

```sh
cargo run --release -p fastdate --bin fastdate -- check-gotime crates/fastdate/proofs/gotime.cert   # Rust, 0.1 s
python3 research/fastdate/gotime/check_gotime.py crates/fastdate/proofs/gotime.cert                 # Python, 5 s
research/fastdate/gotime/run_go.sh local go1.27.5                                                    # real Go, 30 s
```

## 12. The code

CL 586257 (Russ Cox, "time: optimize time <-> date conversions") rewrote the date
code with Neri and Schneider's Euclidean affine functions. It first shipped in
**go1.24.0** (go1.23.x has none of it), and its arithmetic is the same in every release
since, up to go1.27.5, the newest on 2026-12-09: the only change in the excerpt is
`bits.Mul32(2939745, uint32(cd))` becoming `bits.Mul32(2939745, cd)` with `cd` already
a `uint32`. `research/fastdate/gotime/extract.py` cuts the 30 functions and constants
the date paths use out of the pinned `src/time/time.go` of go1.24.7 and go1.27.5
(SHA-256 checked) and reads the 18 arithmetic constants out of them with one regular
expression each (`upstream/constants.txt`); a unit test compares them with the
constants compiled into the transcription `src/gotime.rs`. The arithmetic, with
`absDays` a `uint64` count of days since March 1, -292277022400 (`absoluteYears =
292277022400`):

```text
absDays.split:   d = 4*days + 3                          (uint64, wraps)
                 century = d / 146097;  cd = uint32(d % 146097) | 3
                 hi, lo = bits.Mul32(2939745, cd);  cyear = hi;  ayday = lo / 2939745 / 4
absYday.split:   x = 2141*ayday + 197913 (uint32);  amonth = x >> 16;  mday = 1 + (x & 0xFFFF)/2141
                 janFeb = ayday >= 306;  month = amonth - 12*janFeb
                 year = int(century*100 - absoluteYears) + cyear + janFeb
                 yday = ayday + 60 + leap&^janFeb - 365*janFeb
weekday:         (days + 3) % 7
dateToAbsDays:   janFeb = month < 3;  amonth = month + 12*janFeb
                 y = uint64(year) - janFeb + absoluteYears              (uint64, wraps)
                 ayday = (979*amonth - 2919) >> 5                       (uint32)
                 century = y / 100;  cyear = y % 100
                 days = 146097*century/4 + 1461*cyear/4 + ayday + day - 1   (uint64, wraps)
Time:            absSec = uint64(unixSec + offset + unixToAbsolute)    (int64 adds, wrap)
                 unixToAbsolute = 9223372028741760000
time.Date:       unix = int64(dateToAbsDays(...))*86400 + h*3600 + m*60 + s + absoluteToUnix - offset
```

## 13. Result

| what | correct exactly on | outside |
|---|---|---|
| K1: `absDays.date`, `yearYday`, `weekday` | `absDays` `0 ..= 2^62 - 1` (`ISOWeek`: `..= 2^62 - 4`) | `4*days + 3` wraps at `2^62`. Every `absSeconds` gives `days <= 213,503,982,334,601`, so a `Time` never gets there |
| K2: `dateToAbsDays` | `-292277022400-03-01 ..= 12626075186860900-02-28` | below: no `absDays` exists; above: `146097*century` wraps |
| T1: `time.Unix(s, ns).In(loc)` then `Date`, `Year`, `Month`, `Day`, `YearDay`, `Weekday`, `ISOWeek`, `Clock` | local second `s + offset` in `[-9223372028741760000, 2^64 - 1 - 9223372028741760000]`; in UTC: every `int64` second from `-292277022400-03-01T00:00:00Z` to `292277026596-12-04T15:30:07Z` (`math.MaxInt64`) | all 8,113,015,808 `int64` seconds below are wrong |
| T2: `time.Date(y, m, d, h, mi, s, ns, loc).Unix()` | local `-292277022400-03-01T00:00:00` to `292277026596-12-04T15:30:07Z` | every earlier date is wrong (section 14.4); later instants do not fit an `int64` |

So the range is not symmetric: it starts at Go's absolute epoch, March 1 of
-292,277,022,400 (the comment on `absoluteYears` says dates before it "will not
compute correctly"), and ends where `int64` Unix seconds end. Inside it nothing is
wrong. Both limits are exact to the second.

`time.Unix(math.MaxInt64, 0)`, which the documentation of `time.Unix` names as a value
with no corresponding time, still gives the right date: `t.ext` wraps, but every date
path adds the offsets back modulo 2^64 (14.3).

## 14. The argument

### 14.1 Forward (K1)

Write `days = 146097*q + p` with `0 <= p < 146097` and assume `4*days + 3 < 2^64`.
Then `d = 4*146097*q + (4p + 3)`, so

```text
century = 4q + c(p),  d mod 146097 = (4p + 3) mod 146097,   c(p) = floor((4p + 3) / 146097)
```

The divisions are exact integer divisions, so `cd`, and with it `cyear`, `ayday`,
`amonth`, `mday`, `janFeb` and `yday`, depend only on `p` (the leap flag uses `century
mod 4 = c(p) mod 4`), and `year = 400q + year(p)`. The weekday is `(p + 3) mod 7` because
7 divides 146097. The calendar repeats every 146,097 days with the year moved by 400,
so `output(days) = calendar(days)` iff `output(p) = calendar(p)`: one era of residues
decides `0 ..= 2^62 - 1`. `ISOWeek` adds -3..3 days and needs `days + 3` in range.

The `bits.Mul32` step and the 16-bit month step are not exact divisions, but they only
see `cd <= 146099` and `ayday <= 365`, both covered by the era.

The checkers evaluate every residue at `q = 0`, at `q_max`, at the last `q` for
`ISOWeek` and at a pseudo-random `q`, compare all seven outputs with the calendar and
check the invariant `(century - 4q, cd) = (c(p), cd(p))` (584,388 evaluations).

### 14.2 Reverse (K2)

For `y = year - janFeb + absoluteYears = 400Q + r` with `0 <= r < 400`, `century = 4Q +
floor(r/100)` and `cyear = r mod 100`, and `146097*century/4 = 146097Q + 146097*floor(r/100)/4`
exactly while `146097*century < 2^64`. So `dateToAbsDays = 146097Q + f(r, month, day)`,
and the calendar's day count is `146097Q + w`: one era of dates (146,097) decides it.
Each date is also evaluated at the largest `Q` with `century <= floor((2^64 - 1)/146097)`.

### 14.3 The `Time` paths (T1, T2)

`time.Unix` stores `ext = sec + unixToInternal`, `Unix()` returns `ext - unixToInternal`,
and `absSec` adds the zone offset and `unixToInternal + internalToAbsolute`, all in
wrapping `int64`. Whatever wraps in between, `absSec = (sec + offset + unixToAbsolute)
mod 2^64`. The side conditions, checked against the walked calendar: `unixToAbsolute =
86400 * 106751991073400` is exactly the number of seconds from -292277022400-03-01 to
1970-01-01, and `math.MaxInt64 + unixToAbsolute < 2^64`. So in UTC every `int64`
second from `absoluteToUnix` up gives the true absolute second, whose day is at most
213,503,982,334,601, inside K1, and the time of day is right because `unixToAbsolute`
is a whole number of days. Below `absoluteToUnix` the sum wraps up to `2^64 - 8.1e9 ..
2^64 - 1`: Go's year is positive, the true year is about -2.9e11.

`time.Date` computes `unix = 86400*dateToAbsDays + seconds + absoluteToUnix - offset`
modulo 2^64, and `Unix()` returns that modulo 2^64. With K2 this is the true value
modulo 2^64, so it is right iff the date is not before the absolute epoch and the true
value fits an `int64`.

### 14.4 Before the absolute epoch

For a date before March 1, -292277022400, `y` wraps to just below 2^64. Let `delta` be
Go's `absDays` minus the true day count (negative), modulo 2^64. Moving the date 400
years down lowers `y` by 400 without wrapping (down to `year = math.MinInt64`),
`century` by 4, and `X = 146097*century mod 2^64` by `584388` modulo 2^64; so
`floor(X/4)` drops by 146097, or by `146097 - 2^62` when `X` wraps. The true count drops
by 146097. Hence `delta` is periodic modulo 2^62 with period 400 years, and the error
of `Unix()`, `86400*delta mod 2^64`, is periodic (86400 * 2^62 = 0 mod 2^64). It is
zero iff `delta = 0 mod 2^57`. On the 146,097 dates of the 400 years just below the
epoch, no `delta` is a multiple of 2^57, so `time.Date` returns a wrong `Unix()` for
every date before the epoch, including the 257 years whose true value still fits an
`int64`. The checkers also confirm the periodicity on each of those dates at 1, a
pseudo-random number and the largest number of 400-year steps that stays in `int64`.

## 15. The link to the real code

`research/fastdate/gotime/harness` is a Go program that runs `time.Unix(...).In(loc)`
and `time.Date(...)` on given cases and prints `Date`, `YearDay`, `Weekday`, `ISOWeek`,
`Clock`, `Unix` and `Nanosecond`; `fastdate gotime-model` prints the same from the
transcription. `run_go.sh` (part of `make verify-full`) compares them:

* 462 boundary cases (`fastdate gotime-boundaries`): both ends of T1 and T2 with their
  neighbours, `math.MinInt64`, `math.MaxInt64`, the documented non-representable band
  of `time.Unix`, year 1, year 0 and leap days, each in UTC and six fixed zones: Go
  go1.24.7, Go go1.27.5 and the transcription print identical lines;
* 10,000,000 generated cases (splitmix64, seed 1): uniform `int64` seconds, both ends,
  near zero, unnormalized nanoseconds, days, hours and months, years over the whole
  `int` range, zones up to ±2^33 s: the three outputs have the same SHA-256
  (`bb860ecf...8148bca`). Of these cases, 5,963,503 have a calendar answer inside the
  proved range (all right) and 3,333,873 outside it (all wrong).

Independent of the proof, `fastdate gotime-exhaustive` runs the first and the last 2^32
reachable `absDays` against a calendar stepped one day at a time: 0 mismatches.

## 16. What part III trusts, and the gates

* Lemmas 14.1-14.4 (paper) and the side conditions, which the checkers test;
* that `src/gotime.rs` and the Python checker's transcription are Go's code: both were
  written from the excerpts, the constants come from them by script, and the harness
  agrees on 10,000,462 cases with go1.24.7 and go1.27.5. The Go compiler turns
  `d / 146097` into a multiply-high; that it is exact is the compiler's (well-known)
  guarantee, exercised by the harness, not proved here;
* the walked calendar (each checker walks its own), `i128` in Rust, integers in Python,
  SHA-256.

**Mutants** (`fastdate gotime-mutants`, `proofs/gotime-mutants.txt`): each of the 18
constants moved by one (`absoluteYears` by 400, the smallest change Go compiles). 29
of the 36 give a counterexample. Six are equivalent on the whole range: the multiplier
`2939745 + 1`, the divisor `2939745 - 1`, `197913 - 1`, the day divisor `2141 + 1`, and
`2919 ± 1`; the Neri-Schneider constants have that much slack on their domains.
`absoluteYears - 400` is correct with the range moved 400 years down; `+ 400` breaks the
top, because `math.MaxInt64 + unixToAbsolute` then wraps.

`make verify` (target `gotime`, about 11 s): the excerpts and constants match
`upstream/SHA256SUMS`, the Rust checker re-derives the certificate and regenerates it
byte for byte, the Python checker re-derives it, four tampered copies are rejected
(two by both checkers, all four by the Rust one; `verify-full` runs the Python checker
on all four), and the mutant table is reproduced. `make verify-full` adds `run_go.sh`
(UNVERIFIED without a Go toolchain; `GOTIME_TOOLCHAINS="local go1.27.5"` adds a
downloaded release) and the two exhaustive windows.

# Part IV. `java.time.LocalDate` epoch days (OP-10, Java)

`LocalDate.ofEpochDay` turns a day count since 1970-01-01 into a date and
`toEpochDay` turns it back; `plusDays`, `LocalDateTime.ofEpochSecond` and
`LocalDate.ofInstant` go through them. This part proves both correct on every input
Java accepts, in JDK 21, 25 and 27.

Reproduce:

```sh
cargo run --release -p fastdate --bin fastdate -- check-javatime crates/fastdate/proofs/javatime.cert   # Rust, 0.1 s
python3 research/fastdate/javatime/check_javatime.py crates/fastdate/proofs/javatime.cert                 # Python, 5 s
research/fastdate/javatime/run_java.sh                                                                     # real JDK, 14 s
```

## 17. The code

`research/fastdate/javatime/extract.py` cuts the members the conversions use out of
the pinned `LocalDate.java`, `temporal/ChronoField.java`, `chrono/IsoChronology.java`
and `Year.java` of **jdk-21.0.13** (the JDK installed in the container), **jdk-25.0.5**
and **jdk-27.0.1** (the newest 25 LTS update and feature release on 2026-12-09), SHA-256
checked, and reads 19 constants out of them with one regular expression each
(`upstream/constants.txt`); a unit test compares them with the constants compiled into
the transcription `src/javatime.rs`. `ofEpochDay`, `create` and `toEpochDay` are
byte-identical in the three releases. Only the leap test differs: JDK 21's
`IsoChronology.isLeapYear` is the textbook `(y & 3) == 0 && (y % 100 != 0 || y % 400
== 0)`; by 25.0.5 it calls `Year.isLeap`, which is `(y & 15) == 0 ? (y & 3) == 0 : (y &
3) == 0 && y % 100 != 0`. The arithmetic (`/` truncates toward zero, all `long` unless
marked):

```text
ofEpochDay(e):   EPOCH_DAY.checkValidValue(e)            -365243219162 <= e <= 365241780471, else throws
                 zeroDay = e + 719528 - 60                days since 0000-03-01
                 if zeroDay < 0:  adjustCycles = (zeroDay + 1) / 146097 - 1
                                  adjust = 400*adjustCycles;  zeroDay -= 146097*adjustCycles
                 yearEst = (400*zeroDay + 591) / 146097
                 doyEst = zeroDay - D(yearEst),  D(y) = 365y + y/4 - y/100 + y/400
                 if doyEst < 0:  yearEst--;  doyEst = zeroDay - D(yearEst)
                 yearEst += adjust;  marchDoy0 = (int) doyEst
                 marchMonth0 = (5*marchDoy0 + 2) / 153                     (int)
                 month = marchMonth0 + 3 - 12*(month > 12)
                 dom = marchDoy0 - (306*marchMonth0 + 5) / 10 + 1          (int)
                 year = (int) (yearEst + (marchDoy0 >= 306))
LocalDate.of:    YEAR -999999999..=999999999, MONTH 1..=12, DAY 1..=31, else throws;
                 create(): day > month length (leap test for February) throws
toEpochDay:      total = 365y + (y >= 0 ? (y+3)/4 - (y+99)/100 + (y+399)/400
                                        : -(y/-4 - y/-100 + y/-400))
                 total += (367m - 362)/12 + day - 1 - (m > 2) - (m > 2 && !isLeapYear(y))
                 return total - 719528
```

## 18. Result

| what | correct exactly on | outside |
|---|---|---|
| J1: `LocalDate.ofEpochDay(e)` | every `e` in `-365243219162 ..= 365241780471`, which maps onto `-999999999-01-01 ..= 999999999-12-31`, `LocalDate.MIN ..= MAX` | throws `DateTimeException` |
| J2: `LocalDate.of(y, m, d).toEpochDay()` | every valid date in `LocalDate.MIN ..= MAX`, with either leap test | `of` throws for every invalid date |
| `IsoChronology.isLeapYear(y)` | every `long`, both forms | |

So the two methods are inverse bijections between the accepted epoch days and the
dates `LocalDate` can hold, and there is no wrong value anywhere: the range check runs
before the arithmetic, and the arithmetic cannot overflow inside the range. The JDK 25
leap test is equal to JDK 21's on every `long`.

## 19. The argument

### 19.1 `ofEpochDay`

Inside the range `|zeroDay| < 2^39`, so no step wraps (`400*zeroDay + 591 < 2^63` is a
side condition). Write `zeroDay = 146097*Q + p` with `0 <= p < 146097`; `zeroDay < 0`
exactly when `Q <= -1`.

*Negative branch.* `zeroDay + 1` lies in `(146097*Q, 146097*(Q + 1)]` and is `<= 0`, so
the truncating `(zeroDay + 1) / 146097` is `ceil((zeroDay + 1) / 146097) = Q + 1` and
`adjustCycles = Q`. The code continues with `zeroDay = p` exactly and `adjust = 400*Q`:
the output is the output for `p` with the year moved by `400*Q`.

*Non-negative branch* (`Q >= 0`). All operands are non-negative, so truncation is floor
and `yearEst = 400*Q + floor((400p + 591) / 146097) = 400*Q + yearEst(p)`. For `y >= 0`,
`D(400*Q + y) = 146097*Q + D(y)`, so `doyEst` is the one for `p`; if the estimate is
fixed, `yearEst(p) >= 1` (for `yearEst(p) = 0`, `doyEst = p >= 0`), so the identity still
applies. `marchDoy0`, month, day and the January step depend only on `doyEst`; the year
is `year(p) + 400*Q`.

The calendar repeats every 146,097 days with the year moved by 400, so
`ofEpochDay(e)` is right for every `e` iff it is right for the 146,097 residues `p` at
`Q = 0`. The checkers evaluate every residue at `Q = 0`, at the largest and smallest
`Q` in the range and at a pseudo-random positive and negative `Q`, compare with the
calendar's date of `e` (not of `zeroDay`, so the offset 719528 - 60 is checked too) and
check the invariant above on `(zeroDay, adjust, yearEst)` after the branch (730,485
evaluations).

### 19.2 `toEpochDay`

For `y >= 0` the leap-day term `L(y) = (y+3)/4 - (y+99)/100 + (y+399)/400` counts the
leap years in `[0, y)`; for `y < 0`, `-(y/-4 - y/-100 + y/-400)` is minus the number in
`[y, 0)`. In both branches moving `y` by `400*k` (staying in the branch) moves the term
by `97*k`, so `365y + L(y)` moves by `146097*k`; the month term and the March
correction depend on `m` and on the leap test, which depends only on `y mod 400`
(19.3). The calendar's epoch day also moves by `146097*k`, and `LocalDate.of` accepts a
date iff it accepts it 400 years away. So every date of one era decides each branch:
the checkers take all 146,097 dates of years 0..399, and the same dates moved to years
-400..-1, then each also at the largest and a pseudo-random distance in steps of 400
years up to `999999999` and down to `-999999999`, under both leap tests (1,753,164
evaluations). `365y` stays below `2^39`.

### 19.3 The leap tests

`y & 3` and `y & 15` are `y mod 4` and `y mod 16` in two's complement, and `y % 100`,
`y % 400` are zero exactly on multiples, whatever the sign. 4, 16, 100 and 400 divide
400, so both tests are functions of `y mod 400` on every `long`; the checkers compare
them with the Gregorian rule on `-400..=399` and on `Long.MIN_VALUE`, `MIN_VALUE + 1`,
`MAX_VALUE`, `MAX_VALUE - 1`.

### 19.4 The range

`ChronoField.EPOCH_DAY`'s range is `[-365243219162, 365241780471]`; the certificate
checks that these are the epoch days of `-999999999-01-01` and `999999999-12-31`,
`Year.MIN_VALUE` and `MAX_VALUE`, so J1 and J2 cover the same dates. Out-of-range epoch
days (including both ends of `long`) and the 14 invalid dates of the certificate
(years one beyond each end, February 29 of 1900, April 31, months 0 and 13, day 0;
each under both leap tests) throw.

## 20. The link to the real code

`research/fastdate/javatime/Harness.java` runs `LocalDate.ofEpochDay`,
`LocalDate.of(...).toEpochDay()` and `IsoChronology.INSTANCE.isLeapYear` on given
cases; `fastdate javatime-model` prints the same from the transcription. `run_java.sh`
(part of `make verify-full`) compares them on the installed JDK (21.0.13, Ubuntu build
21.0.13.1):

* 95 boundary cases (`fastdate javatime-boundaries`): both ends of the epoch-day and
  year ranges with neighbours, both ends of `long`, both sides of year 0, of the branch
  point `zeroDay = 0` and of 1970-01-01, leap days and invalid dates: identical lines;
* 10,000,000 generated cases (splitmix64, seed 1): 3,333,117 epoch days (uniform `long`,
  both ends, near zero, uniform in range; 1,113,391 rejected), 3,332,801 dates (years
  over the whole `int` range and at both ends, invalid months and days; 448,360
  rejected), 3,334,082 leap tests on uniform `long`s: same SHA-256 (`8d8bd71e...a729c210`),
  and the model gives that digest under either leap test.

JDK 25 and 27 are not installed; their conversion code is byte-identical to JDK 21's,
and their leap test is covered by 19.3. Independent of the proof, `fastdate
javatime-exhaustive` runs the first and the last 2^32 epoch days and the 2^32 around
year 0 against a calendar stepped one day at a time, through `ofEpochDay` and back
through `toEpochDay` under both leap tests: 0 mismatches.

## 21. What part IV trusts, and the gates

* Lemmas 19.1-19.4 (paper) and the side conditions, which the checkers test;
* that `src/javatime.rs` and the Python checker's transcription are Java's code: both
  were written from the excerpts, the constants come from them by script, and JDK 21
  agrees with the model on 10,000,095 cases;
* the walked calendar (each checker walks its own), `i128` in Rust, integers in
  Python, SHA-256.

**Mutants** (`fastdate javatime-mutants`, `proofs/javatime-mutants.txt`): each of the 17
arithmetic and range constants moved by one. 28 of the 34 give a counterexample. Two
are equivalent on the whole domain: `591 + 1` in `yearEst` and `5 - 1` in the day
formula. Moving either end of the `EPOCH_DAY` range gives no wrong date but a range
that is no longer `LocalDate`'s (a side condition fails), so the certificate rejects
all four.

`make verify` (target `javatime`, about 9 s): the excerpts and constants match
`upstream/SHA256SUMS`, the Rust checker re-derives the certificate and regenerates it
byte for byte, the Python checker re-derives it, four tampered copies are rejected (two
by both checkers, all four by the Rust one; one of them changes `591` to the equivalent
`592`, which the certificate still rejects because it records the constant Java uses),
and the mutant table is reproduced. `make verify-full` (target `javatime-full`, about
95 s) adds the Python checker on all four tampered copies, `run_java.sh` (UNVERIFIED
without a JDK) and the three exhaustive windows.
