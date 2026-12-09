# SQLite's REAL <-> TEXT conversions: a certificate for SQLite 3.55.0

SQLite 3.52.0 (2026-03-06) replaced its floating-point based conversions
(double-double "Dekker" products in `sqlite3FpDecode` and `sqlite3AtoF`, 15
significant digits for `CAST(x AS TEXT)`) with 64-bit integer arithmetic and
made the default text form round-trip
([floatingpoint.html §1.3.1](https://sqlite.org/floatingpoint.html)). The
round trip is promised by the documentation and exercised by SQLite's tests;
this file proves it for the code that ships in 3.55.0 and states exactly how
far the parser is certified.

Code: [`src/sqlite.rs`](src/sqlite.rs) (line-by-line integer model of the C
functions), [`src/sqlite_cert.rs`](src/sqlite_cert.rs) (derivation and gates),
[`tools/check_sqlite.py`](tools/check_sqlite.py) (independent Python
re-derivation), [`proofs/sqlite_f64.cert`](proofs/sqlite_f64.cert) (the
certificate, 6,176 lines), [`data/sqlite_pow10.txt`](data/sqlite_pow10.txt)
(SQLite's power-of-ten tables, extracted by
`research/floatproof/sqlite/extract_tables.py`), and
`research/floatproof/sqlite/` (download, table extraction and the real-SQLite
harness).

## 1. Statement

Target: SQLite 3.55.0 (2026-12-07), `sqlite-amalgamation-3550000.zip`
SHA3-256 `d1ae05ff…b824214` (as published on sqlite.org), `sqlite3.c`
SHA-256 `d16663a4…1df5a`, source id `2026-12-07 14:18:39 c63252be…a985`.
The functions are `powerOfTen`, `sqlite3Multiply128`, `sqlite3Multiply160`,
`sqlite3Fp2Convert10`, `sqlite3Fp10Convert2`, `sqlite3FpDecode`, the
`etGENERIC` branch of `sqlite3_str_vappendf` and `sqlite3AtoF`, with the
`__uint128_t` products (gcc/clang on x86-64, aarch64, riscv64); the portable
32-bit product branch (`-DSQLITE_DISABLE_INTRINSIC`) is compared on the real
build.

* **Round trip (certified).** For every finite double `x`,
  `CAST(CAST(x AS TEXT) AS REAL)` returns `x` bit for bit, except that `-0.0`
  prints as `0.0` and so comes back as `+0.0`. `CAST(x AS TEXT)` is
  `sqlite3_str_appendf("%!.*g", db->nFpDigit, x)` with `nFpDigit = 17` (the
  default; `SQLITE_DBCONFIG_FP_DIGITS` is a no-op in 3.55.0). `Inf` and `-Inf`
  also round-trip; NaN cannot be stored (it becomes NULL).
* **Parsing (certified in a stated range).** For every `d` in `[1, 2^64)` and
  every integer `p`, `sqlite3Fp10Convert2(d, p)` is `d * 10^p` correctly
  rounded (nearest, ties to even, overflow to `+inf`, underflow to `0`)
  whenever `d * 10^p` lies exactly on a rounding boundary (a midpoint between
  adjacent doubles) or more than `2^-38` ulp away from every boundary.
  `sqlite3AtoF` reads the text into such a `(d, p)` call (digits that no
  longer fit below `2^64` are dropped, as its source comment says); the K
  line below pins that reading for every text the printer can produce.
* **Outside the certificate.** Decimals within `2^-38` ulp of a rounding
  boundary (and not on it) are not covered; the certificate makes no claim
  about them. Whether SQLite's n-digit output (`printf('%.15g')` and the 17
  digits before shortening) equals the correctly rounded n digits is counted
  exactly by `floatproof sqlite-cert counts` (floor_sum per binade, n = 1..17)
  but is not part of the certificate; the counts and examples are kept in
  private notes.

## 2. The code

`CAST(x AS TEXT)` for `x > 0` (the sign is handled separately):

1. `sqlite3FpDecode(x, iRound = 17, mxRound = 20)` normalizes `x = v * 2^e`
   (`v` with bit 63 set) and calls `sqlite3Fp2Convert10(v, e, 18)`: `p = 17 -
   pwr2to10(e + 63)`, `h = (v * aPow10[p]) >> 64` with SQLite's 64-bit power of
   ten (`powerOfTen(p)`, top word only), `D = h >> sh` rounded at the last bit
   (`n == 18`: `(h' + ((h' << 1) & 2)) >> 1`). `D` has 18 or 19 digits.
2. The digit string is rounded half-up at 17 digits, after the `iRound == 17`
   shortening: if digits 15 and 16 are `99`, the run of 9s is rounded away
   (`v2` = the prefix plus one, at most 14 digits); else if the value is an
   integer (`iDP >= n`) or digits 14 to 16 are `000`, trailing zeros are cut
   (`v2` = the first `jj <= 13` digits). Either is kept only if
   `sqlite3Fp10Convert2(v2, exp + n - jj) == x`.
3. `%g` layout: exponent notation when the decimal exponent is below -4 or
   above 16, otherwise fixed; the `!` flag keeps a `.0` on integers and on
   one-digit mantissas (`1.0e+20`).

`CAST(t AS REAL)`: `sqlite3AtoF` accumulates up to 19 or 20 significant digits
into `d < 2^64` (later digits are dropped), computes the decimal exponent `p` and calls
`sqlite3Fp10Convert2(d, p)`, Russ Cox's unrounded scaling with SQLite's
widths: `x = d << (64 - b)` (`b` = bit length of `d`), the 96-bit power `pm =
pm_hi * 2^32 - pm_lo` (from `powerOfTen`'s 64-bit word and 32-bit `aScaleLo`
word: `pm_hi = hi + 1`, `pm_lo = ~lo` when `lo != 0`), `(hi, lo) = x * pm_hi`,
middle words `mid1 = lo >> 32` and `mid2 = (x * pm_lo) >> 64`, sticky
`(mid1 - mid2) mod 2^32 > 1`, borrow `hi -= mid1 < mid2`, `u = (hi >> s) |
sticky`, then the `u >= 2^55 - 2` adjustment, rounding `m = (u + 1 + ((u >> 2)
& 1)) >> 2`, `INF` for `e <= -972`. The shift is `s = 8` on the normal path;
results below `2^-1022` cap `e` at 1074 (`s` in 9..63); `e >= 1130` returns 0;
`p` outside `-348..347` returns 0 or infinity.

Before 3.52 (checked on 3.51.3): `CAST(x AS TEXT)` used `%!.15g` (not a round
trip in general), `sqlite3FpDecode` scaled with double-double products by
`1e±100`, `1e±10`, `1e±1`, and `sqlite3AtoF` did the same on the parsed digits.
`floatingpoint.html` describes the 3.52 default as "round to 15 digits; if that
does not read back, round to 17"; 3.55.0's code is the procedure above (17
digits from an 18-digit decode, shortened only through the `99`/`000` tests),
which is what this file certifies.

## 3. Lemma W (the scaling is exact up to a tiny perturbation)

Let `P = 10^p * 2^(95 - lp)` (`lp = pwr10to2(p)`, so `P` in `[2^95, 2^96)`;
the T lines check this for every `p`), `delta = pm - P`, and `tau = x * P /
2^96`, the exact scaled value in units of `hi`'s last bit.

**Lemma W.** For word sizes `w1 > w2` (SQLite: 64 and 32), any `x`, `pm_hi`,
`pm_lo`, `s`: the code's `u` equals `<t / 2^s>` (floor, with the low bit set
iff inexact) for some real `t` with `|t - tau| <= (2 + |delta|) * 2^-w2`. If
moreover `0 <= delta < 1` and `tau` is an integer, `u = <tau / 2^s>` exactly.

*Proof.* `x * pm / 2^96 = x * pm_hi / 2^64 - x * pm_lo / 2^96 = hi + lo/2^64 -
x * pm_lo / 2^96`, and `x * pm_lo < 2^96`, so it lies in `(hi - 1, hi + 1)` and
`|x * pm / 2^96 - tau| = x |delta| / 2^96 < |delta| 2^-32`.
Writing `lo / 2^32 = mid1 + a` and `x * pm_lo / 2^64 = mid2 + b` with `a, b`
in `[0, 1)`, the value is `hi + (mid1 - mid2 + a - b) / 2^32`.
(i) If `hi`'s low `s` bits are not all zero the code returns `(hi >> s) | 1`;
every real in `(hi - 1, hi + 1)` has the same `floor(./2^s)` as `hi` and is not
a multiple of `2^s`, so `t = x * pm / 2^96` works.
(ii) Otherwise let `f = (mid1 - mid2) mod 2^32` and `hi'` = `hi` minus the
borrow; the value is `hi' + (f + a - b) / 2^32` with `f + a - b` in `(-1, 2^32)`.
If `f >= 2` the fraction is in `(2^-32, 1)`, the code sets sticky and
`t = x * pm / 2^96` works. If `f <= 1` the code returns `hi' >> s` as exact;
`t = hi'` is within `2 * 2^-32` of the value. In both cases `|t - tau| <= (2 +
|delta|) 2^-32`.
Exact case: `x * pm_hi / 2^64 = tau + x (delta + pm_lo) / 2^96` with `0 <= x
(delta + pm_lo) < 2^96`, so `hi = tau`; then `mid1 - mid2 = floor(c + x delta /
2^64) - floor(c)` (with `c = x pm_lo / 2^64`) is 0 or 1 because `x delta /
2^64 < 1`: no borrow, `f <= 1`, `u = <tau / 2^s>`. ∎

The gate checks the lemma exhaustively at small sizes (all `x`, `pm_hi`,
`pm_lo`, `s`, and `delta` in `[-1, 3]` in steps of 1/4, 1/3, 1/5, 1/7, so that
`tau` can be an integer while `P` is not) for `(w1, w2)` up to `(7, 4)`:
278,289,904 cases, 1.0 s.

The T lines give, for SQLite's table, `delta` in `[-0.658, 2.297]`: 28 powers
are exact (`p` in 0..27), 406 are ceilings (`0 <= delta < 1`), 262 are neither.
So `|t - tau| <= 4.297 * 2^-32`.

## 4. Parsing (P lines)

The result is `RNE(t / 2^(s+2))` (the two low bits of `u` are the round and
sticky bits), the correct answer is `RNE(tau / 2^(s+2))`. On the normal path
`s = 8`, so the two differ by at most `4.297 * 2^-42 < 2^-39.8` ulp: if `tau` is
more than `2^-38` ulp from a rounding boundary they round alike. On the capped
path `s` is larger and the error smaller.

The P line of each `p` records which bit lengths `b` of `d` take the normal,
capped and zero paths and checks that path's premise exactly (big rationals):
normal: `s = 8` and `y = x * 10^p * 2^(-11 - lp)` in `[2^52, 2^54 - 2)` for
all `x` in `[2^63, 2^64)` (the binade logic and the `2^55 - 2` adjustment pick
the right exponent); capped: `s` in 9..63 and `d * 10^p * 2^1074 < 2^53 - 1`
(the result fits the capped exponent: below `2^53` units of `2^-1074`); zero: `(2^b - 1) * 10^p <= 2^-1075`. Two more
lines cover `p < -348` (`(2^64 - 1) * 10^-349 <= 2^-1075`) and `p > 347`
(`10^348` above the overflow threshold).

Exact ties: a midpoint is `odd * 2^(q-1)` with an odd part in `(2^53,
2^54)`. If `p = -k < 0`, `d = v * 10^k >= 2^53 * 5^k`, so `d < 2^64` forces `k <=
4`; if `p >= 0`, `5^p` divides the odd part, so `p <= 23`. All of `p` in
`-4..23` are exact or ceilings (T lines), and a tie is an integer in units of
`t` (it sits on a multiple of `2^(s+1)`), so the exact case of lemma W gives
the correctly rounded tie. Checked on the real build: `1e23`, `8e23`,
`9007199254740993`, `562949953421312.0625`.

## 5. Printing and the round trip (R, I, Z, K lines)

**17 digits.** For a section (one binade, or one bit length of subnormals) the
decode uses one `p` and one shift; with `V = x * 10^p` and `rho` the relative
error of SQLite's 64-bit power (the T lines: `h - P/2^32` in `(-1, 0]`),
`|D - V| <= 1/2 + V |rho - 1|`, and the 17-digit string `w` (half-up at 17
digits, half a unit of the 17th digit `= 5 * 10^(nD - 18)`) satisfies

`|w - V| <= 5 * 10^(nD - 18) + 1/2 + V_max |rho - 1| < H (1 - 2^-37)`,

`H` = half an ulp of `x` in the same units. The R lines split each section by
the digit count `nD` of `D` (18 or 19, found by bisection on the monotone
`D(m)`) and check this inequality exactly; `slack` is `(H - bound) / H` in
units of `2^-20` (smallest: 95135, i.e. at least 9 % of half an ulp is left).
So `w` is strictly inside `x`'s rounding interval with margin `2^-38` ulp, and
by §4 it reads back as `x`. The power of two of each binade `>= 2` has a
lopsided interval `[x - ulp/4, x + ulp/2]`; its I line runs the whole pipeline
on it and checks the margin to both ends.

**Shortened outputs.** A shortened text is the decimal `v2 * 10^(exp + n -
jj)` that SQLite itself passed to `sqlite3Fp10Convert2` and compared with `x`;
the printed digits are exactly `v2` (in the `99` branch the half-up rounding
carries into `v2`; in the `000` branch the cut digit is 0, and for integers
(`iDP >= n`, no zero test) the R line's `big` field checks that a passing test
implies the 14th digit is 0 and the 15th below 5: any other truncation is at
least `5 * 10^(nD - 15) - 1/2 - verr > H (1 + 2^-37)` away from `x`, so by §4 its
test fails). Reading the text back makes the same call except in two layouts:

* one significant digit in exponent notation (`1.0e+20` reads as `(10, 19)`,
  tested as `(1, 20)`): the Z line evaluates both calls for every digit 1..9 and
  every exponent with |e| up to 350 outside fixed notation (6,120 values) and
  they agree;
* integers in fixed notation (`123000.0` reads as `(1230000, -1)`, tested as
  `(123, 3)`): the value is an integer below `10^17`, so it is either exactly
  representable, on a tie, or at least `2^-4` ulp from every boundary; the
  tested call uses an exact power (`p` in 0..16) and the read call `p = -1`, a
  ceiling, so §4 makes both correctly rounded, hence equal.

**Text to call.** The K line checks, for every digit count 1..17, every
decimal point position `iDP` in -330..320 and both signs (22,134 classes), that
`sqlite3AtoF` reads the `%!.17g` layout back as the whole string with `rc > 0`
and makes the predicted call `(W * 10^k, iDP - n - k)`.

Together: every finite nonzero double round-trips; `±0.0` prints `0.0`.

## 6. The certificate

`proofs/sqlite_f64.cert`, one fact per line, all re-derived by
`floatproof sqlite-cert check` and by `tools/check_sqlite.py`:

| lines | content |
|---|---|
| `T p lp= hi= lo= d96= d64= flag` (696) | SQLite's power words; `floor(2^16 (pm - P))`, `floor(2^16 (h - P / 2^32))`; exact / ceil / nonceil |
| `S table …` | counts and ranges; `r = 2 + max|delta|` below 5 |
| `P p normal= capped= zero=` (696 + 2) | path by bit length, premises of §4 |
| `R tag p= n= m=a..b slack= big=` (2,729) | §5 bound per section and digit count |
| `I r text slack=` (2,045) | powers of two |
| `Z …`, `K …` | §5 layouts |
| `F digits=15 roundtrip= doubles=` | positive doubles whose correctly rounded 15 digits read back (floor_sum count) |
| `S roundtrip … failures=0` | summary |

## 7. Results

| question | result |
|---|---|
| `CAST(CAST(x AS TEXT) AS REAL) == x` | **certified** for all 2^64 - 2^53 finite bit patterns except `-0.0` (→ `+0.0`); `Inf`/`-Inf` round-trip |
| `sqlite3Fp10Convert2(d, p)` correctly rounded | **certified** for every `d < 2^64`, every `p`, on exact ties and outside a `2^-38` ulp window around each boundary |
| decimals inside that window | outside the certificate (results kept in private notes) |
| n-digit output vs correctly rounded n digits | counted exactly (`sqlite-cert counts`), not certified; results kept in private notes |
| doubles whose correctly rounded 15 digits round-trip | 555,582,171,566,793,542 of 9,218,868,437,227,405,311 positive finite doubles (6.03 %) |

## 8. Cross-checks, the real build, mutations

`make verify` (gates `cert-sqlite`, `mutate-sqlite`, `pycheck-sqlite`, about
8 s together):

* the table file's SHA-256 is pinned; the certificate is re-derived byte for
  byte (0.2 s); lemma W exhaustively (1.0 s); the model round-trips 1,000,000
  random doubles, parses 1,000,000 random decimals and 1,368,036 exact
  midpoints between doubles and their neighbours (integers in `[2^53, 2^64)`,
  written three ways) as Rust's std does;
* `tools/check_sqlite.py` (own transcription of the C, own rationals) reproduces
  the certificate byte for byte (1.1 s);
* eight injected defects, each rejected:

| # | defect | rejected by |
|---|---|---|
| 1 | `pwr10to2` multiplier 108852 instead of 108853 | certificate, cross-checks |
| 2 | `aScaleLo` entry for 1e+135 off by 4 | certificate |
| 3 | sticky from `mid1 - mid2 > 0` instead of `> 1` | lemma W, cross-checks |
| 4 | no borrow `hi -= mid1 < mid2` | certificate, lemma W, cross-checks |
| 5 | `n == 18` truncates instead of rounding | certificate |
| 6 | half-up uses `> '5'` instead of `>= '5'` | certificate |
| 7 | shortened digits accepted without the round-trip test | certificate, cross-checks |
| 8 | AtoF drops the exponent of fractional digits | certificate, cross-checks |

`make verify-full` adds `harness-sqlite`
(`research/floatproof/sqlite/run.sh`, about 50 s): it downloads the pinned
amalgamation and checks both hashes, re-extracts the tables and compares them
with `data/sqlite_pow10.txt`, compiles `harness.c` with the amalgamation twice
(default and `-DSQLITE_DISABLE_INTRINSIC`), and requires both builds to give the
model's answer on every certificate value (42,125 lines: R and I endpoints,
their texts read back, Z and K cases, specials), every row of
`corpus/f64_hard.tsv.gz` (97,174 lines), 10,000,000 random bit patterns printed
and read back (FNV-1a digest of the texts; 0 round-trip failures) and
100,000,000 random `<d>e<p>` strings (1 to 19 digits, `p` in -360..339; digest
of the parsed bits). Every 256th random input also goes through SQL
(`CAST(? AS TEXT)`, `CAST(? AS REAL)`) and must agree with the direct call.
Without a C compiler or the download the gate fails as UNVERIFIED, never
passes.

## 9. Reproduce

```sh
make -C crates/floatproof verify                 # quick gates (this file's: ~8 s)
make -C crates/floatproof harness-sqlite         # real SQLite 3.55.0, ~50 s
B=target/release/floatproof
$B sqlite-cert gen crates/floatproof/proofs      # regenerate the certificate
$B sqlite-cert counts crates/floatproof/proofs   # n-digit mismatch counts, n = 1..17 (2 s)
python3 -I crates/floatproof/tools/check_sqlite.py crates/floatproof/proofs
```
