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
