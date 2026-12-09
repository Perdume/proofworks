# Go's float printing and parsing (uscale): an independent certificate

Go replaced its Ryū/Dragonbox printer and Eisel-Lemire parser with Russ Cox's
"fast unrounded scaling" in commit
[71300e80](https://go.googlesource.com/go/+/71300e80113c6ca56105aac524e9c1b0db43910f)
(2026-05-20, "internal/strconv: use fast unrounded scaling for
floating-point"). The first release with it is go1.27rc1; `uscale.go`,
`pow10tab.go` and `ftoa.go` are byte-identical in go1.27.0 through go1.27.5
and on master as of 2026-12-08 (`atof.go` on master differs only in the
slow decimal fallback, outside this certificate). The author published a
proof of the algorithm ([fp-proof](https://research.swtch.com/fp-proof),
2026-01-19). This file checks the shipped Go code itself, by a different
method, and adds machine-checkable certificates.

Code: [`src/gouscale.rs`](src/gouscale.rs) (line-by-line integer model of the
Go functions), [`src/gouscale_cert.rs`](src/gouscale_cert.rs) (derivation),
[`tools/check_gouscale.py`](tools/check_gouscale.py) (independent Python
re-derivation), `proofs/gouscale_*.cert` (the four certificates),
[`data/go_pow10tab.txt`](data/go_pow10tab.txt) (Go's `pow10Tab`, extracted by
`research/floatproof/gouscale/extract_pow10tab.py`), and
`research/floatproof/gouscale/` (the real-Go oracle).

## 1. Statement

Target: go1.27.5 `src/internal/strconv` (SHA-256 of `uscale.go`
`bd6b0f22…331a8b8`, `pow10tab.go` `aae76904…2fe36`, `ftoa.go` `93b2dbb2…5d9be`,
`atof.go` `b3322257…b643`; the real-Go gate checks all four).

* **Printing.** For every finite nonzero f64 and f32, the `(d, p)` that
  `ftoa64`/`ftoa32` get from `shortFloat` for precision -1 (`FormatFloat(x,
  'e'|'f'|'g', -1, 64|32)`, `AppendFloat`, `fmt`'s `%v`) is the shortest
  decimal in the rounding interval, the closest among those, ties to an even
  last digit: the specification of [PROOF.md](PROOF.md) §1.
* **Parsing.** For every `p` that `atof64` passes to `parseFloat64`
  (`-345..=310`; smaller and larger `p` take the zero and infinity shortcuts,
  which are correct for any `d < 2^64`) and every `d` in `[1, 2^64)`,
  `parseFloat64(d, p)` returns `d * 10^p` rounded to nearest even, with
  `ErrRange` exactly when that rounds to infinity. Likewise `parseFloat32` for
  `p` in `-70..=40`. Go itself only passes `d <= 10^19` (19 digits, or the
  `d + 1` of a truncated 19-digit prefix).

Not covered: `fixedWidthFloat` (printing with a precision), `readFloat`
(string to `d, p`), `atof64exact` (the float-arithmetic shortcut), the slow
decimal fallback, and the rendering of digits as text. These are exercised by
the real-Go gate (§7) but not certified.

The model is a transcription, tied to the real code by testing: real go1.27.5
prints every positive finite f32 exactly as the model does and reads each
output back, and agrees with the model on every value the certificates name
and on 6,000,000 random printing and parsing lines (`make verify-full`).

## 2. The code

```go
func uscale(x uint64, c *scaler) unrounded {           // pm = pmHi<<64 - pmLo = ceil(10^p * 2^(127-lp))
	hi, mid := bits.Mul64(x, c.pmHi)
	s := c.s & 63
	if hi>>s<<s != hi {
		return unrounded(hi>>s | 1)
	}
	mid2, _ := bits.Mul64(x, c.pmLo)
	hi -= bool2[uint64](mid < mid2)
	return unrounded(hi>>s | bool2[uint64](mid-mid2 > 1))
}
```

`unrounded` holds `floor(4v)` with a sticky bit ORed into bit 0:
`<v> = floor(4v) | [4v not an integer]`, which carries the floor, the half bit
and "anything below" (the post's `⌊2v⌋ || (2v ≠ ⌊2v⌋)`). With `s =
-(e + lp + 3)` from `prescale` and `lp = log2Pow10(p)`, the exact target is
`<x * 2^e * 10^p>`.

## 3. Lemma U (the shipped `uscale` is exact off two thin windows)

Take a word of `w >= 2` bits (Go: 64). Let `x, hi, lo < 2^w`, `pm = hi*2^w - lo
>= 1`, `0 <= s < w`, and a real `P` with `pm - 1 < P <= pm` (so `pm = ceil(P)`).
Let `tau = x*P / 2^(2w)`, `K = floor(tau)`, `f = tau - K`.

**Lemma U.** If `f = 0` or `2^-w < f <= 1 - 2^-(w-1)`, then `uscale_w(x)` (the
code above with `w`-bit words) returns `<tau / 2^s>`, that is `K >> s` ORed
with 1 unless `tau / 2^s` is an integer.

*Proof.* Write `x*hi = H*2^w + M` (the code's `hi`, `mid`) and
`x*lo = M2*2^w + L2` (`mid2`), and put `Phi = H + M/2^w`, `Psi = x*lo/2^(2w)`,
`lambda = 2^w*Psi - M2` in `[0, 1)`, `gamma = x*(pm - P)/2^(2w)` in `[0, 2^-w)`.
Then `x*pm/2^(2w) = Phi - Psi`, so `Phi = tau + gamma + Psi`. Since
`x, lo <= 2^w - 1`, `Psi <= 1 - 2^(1-w) + 2^(-2w)` and `gamma + Psi < 1`.
`H = floor(Phi)` and

    M - M2 = 2^w (tau + gamma - H) + lambda.                          (*)

*f = 0.* `Phi = K + gamma + Psi` lies in `[K, K+1)`, so `H = K`, and (*) gives
`M - M2 = 2^w gamma + lambda`, an integer in `[0, 2)`: no borrow, and
`mid-mid2 > 1` is false. If `K mod 2^s != 0` the fast path returns
`K>>s | 1 = <K/2^s>`; otherwise the slow path returns `K >> s = <K/2^s>`.

*2^-w < f <= 1 - 2^-(w-1).* Now `<tau/2^s> = K>>s | 1`, and `H` is `K` or `K+1`.
If `H = K`: the fast path returns `K>>s | 1`; on the slow path (*) gives
`M - M2 = 2^w (f + gamma) + lambda >= 2^w f > 1`, so no borrow and the sticky
bit is set. If `H = K + 1`: the fast path returns `(K+1)>>s | 1`, equal to
`K>>s | 1` because `K + 1` is not a multiple of `2^s`; on the slow path
(`K + 1 = 0 mod 2^s`), `f + gamma - 1 < -2^-(w-1) + 2^-w = -2^-w`, so (*) gives
`M - M2 < 0`: the borrow makes `hi = K`, and `(M - M2) mod 2^w = 2^w (f + gamma)
+ lambda > 1` sets the sticky bit. ∎

`floatproof gouscale-cert check` verifies the statement exhaustively for
`w = 2..=8` (every `x`, `hi`, `lo`, `s` and every real `P` in `(pm - 1, pm]`,
150 million cases; the Python checker does `w = 2..=5`), using the same Rust
function as the model with the word size as a parameter. That catches a slip
in the case analysis; the proof is what covers `w = 64`.

The lemma needs only `pm = ceil(P)`, not the post's left-justified `x` or the
`b <= 55` / `m >= 66` conditions, so it also covers the lower endpoint of a
power of two (`m - 2^(z-2)`, top bit clear). Where it is silent (the two
windows) the certificate evaluates the call exactly.

## 4. Lemma S (printing) and Lemma P (parsing)

With exact unrounded values the rest is short.

**Lemma S.** In a section (a binade minus its power of two, or the subnormals
with an `L`-bit fraction) Go computes `p` so that the interval width
`omega = 2^(e+z) * 10^p` (in units of `10^-p`) is in `[1, 10)`. Suppose every
interval of the section lies above 10 and the three `uscale` calls are exact.
Then `dmin` and `dmax` are the least and greatest integers of the interval
(`nudge(+odd).ceil()` and `nudge(-odd).floor()` turn an exact endpoint into an
excluded one for odd significands), and:

1. If a multiple of 10 lies in the interval it is the only one (`omega < 10`)
   and has fewer significant digits than any other member (every member is at
   least 10, so a non-multiple has as many significant digits as digits;
   decimals off the integer grid have more). Go tests exactly this
   (`d = dmax/10; d*10 >= dmin`) and returns it.
2. Otherwise all integers of the interval have the same number of digits (a
   power of ten would be a multiple of 10) and no trailing zero, so the
   specification is the closest, ties to even. Go returns `dmin` when it is the
   only integer, else `round(v)` with half-to-even, which lies in the interval
   because `omega/2 >= 1/2` (equality only when `e + z = p = 0`, where `v` is an
   integer).

The power of two of each binade (skewed `p`, interval `[v - omega/3, v +
2omega/3]`) is evaluated whole instead (`I` lines). Without the "above 10"
premise, step 1 gives the coarsest-grid rule (Ryū's) instead of fewest digits;
`check` runs Go's `shortFloat`, instantiated for f16, bf16 and e5m2, against
that rule on every finite value (64,505, no mismatch), which exercises every
branch including subnormals and powers of two.

**Lemma P.** `parseFloat64` scales `x = d << (64 - b)` (`b` the bit length of
`d`) to `v = d * 2^e * 10^p` with `e = min(1074, 53 - b - lp)`. On the normal
path (`e < 1074`) `v` lies in `[2^52, 2^54 - 1)` for every `x < 2^64` (checked
per `p`). If `round(v) >= 2^53`, which is exactly `u >= unmin(2^53) = 4*2^53 -
2`, Go halves: `u>>1 | u&1` is `<v/2>`. The mantissa `round(v')` is then in
`[2^52, 2^53)`, rounded at the ulp of its binade, and `pack64` reports
infinity exactly when the exponent passes the largest finite one. On the
capped path (`e = 1074`, subnormal results) `v < 2^53` and rounding at
`2^-1074` is correct for every value below `2^-1021`. When `s >= 64` Go returns
zero; the certificate checks `(2^b - 1) * 10^p <= 2^-1075` for every such
`(p, b)`. float32 is the same with 23/149/24. `check` also runs the parse
model against big-integer rounding on 417,454 cases: every rounding midpoint
`(2m+1) 2^(q-1)` writable with `d < 2^64` and its neighbours (with trailing
zeros moved into `d`), the shortest output of a sample of every binade read
back, and 200,000 random `(d, p)` per width.

## 5. The certificates

Each `uscale` call of a section takes `x = j * 2^k` with `j` in an interval
(printing: `x` is `min`, `m` or `max`, `j = 2*sig - 1, 2*sig, 2*sig + 1`;
parsing: `j = x` on the normal path, `j = d` per bit length on the capped
path), and `tau = x * P / 2^128 = j * 2^a * 5^c` with `P = 5^p * 2^(p + 127 -
lp)`. With `tau = j*N/D` in lowest terms, `f = (j*N mod D) / D`, so:

* the members with `f` in the windows `(0, 2^-64]` and `(1 - 2^-63, 1)` are
  counted with floor_sum (empty when `D <= 2^63`) and listed by bisection
  (`D` lines), each with the code's result and the exact `<tau/2^s>`;
* where those differ (`DIFF`), every input that makes the call is run through
  the whole model and the big-integer reference (`X` lines);
* the section premises are checked: the table entry (`2^127 <= 10^p * 2^(127 -
  lp) < 2^128`, `pm` its ceiling, stored as `hi*2^64 - lo`; all 696 entries),
  `omega` in `[1, 10)`, `s` in `[0, 63]`, and for parsing the top of the scaled
  range and the zero shortcut;
* a few `j` per section are run through the code to tie the section's `tau` to
  the real call.

File format (one fact per line, fully determined by Go's constants):

    T pow10 p=<min>..<max> entries=<n> exact=<n>
    E <tag> e=<e> z=<z> p=<p> s=<s> j=<lo>..<hi> tau=j*2^<a>*5^<c> exact=<n> danger=<n> explicit=<n>   (printing)
    E <p> lp=<lp> s=<s> x=<lo>..<hi> tau=x*2^<a>*5^<c> exact=<n> danger=<n>                           (parsing, normal path)
    C <p> b=<b> s=<s> tau=j*2^<a>*5^<c> exact=<n> danger=<n>  |  C <p> b=<b> s=<s> zero                 (parsing, capped path)
    D <tag> j=<hex> code=<hex> exact=<hex> same|DIFF
    X <tag> <sig hex> <digits>e<exp>  |  X <p> d=<hex> <bits hex>[ range]
    I <raw exponent> p=<p> <digits>e<exp>
    S sections=<n> window_calls=<n> differing_calls=<n> explicit=<n> irregular=<n> failures=<n>

`exact` counts the `j` with `tau` an integer (exact scaling, covered by lemma
U's `f = 0` case). `explicit` is the subnormals whose interval reaches below
10 (f64: 5e-324 and 1e-323; f32: the seven smallest).

## 6. Results

| | f64 printing | f32 printing | f64 parsing | f32 parsing |
|---|---:|---:|---:|---:|
| sections | 2,098 | 277 | 2,453 (637 normal, 1,816 per bit length) | 1,576 (97, 1,479) |
| `p` used | -292..324 | -31..45 | -345..310 | -70..40 |
| sections with exact scalings | 166 | 123 | | |
| calls in a window (`D`) | 0 | 0 | 932 | 111 |
| of those, code differs from exact | 0 | 0 | 0 | 0 |
| inputs evaluated whole (`X`, `I`) | 2 + 2,045 | 7 + 253 | 0 | 0 |
| failures | 0 | 0 | 0 | 0 |

**Printing: certified** for every finite f64 and f32. **Parsing: certified**
for every `d < 2^64` and every `p` in Go's call range. No counterexample, no
open `p`. No `uscale` call in printing lands in a window at all; in parsing,
1,043 calls do and every one still returns the exact unrounded value.

Independent of the lemmas, the model agrees with the certified zmij f32 model
on all 2,139,095,039 positive finite f32 (`floatproof gouscale-cert f32-all`,
3.5 min on 4 vCPU), and real go1.27.5 agrees with the model on all of them.

## 7. Cross-checks and mutations

`make verify` (gates 6g-6i, about 15 s of the floatproof gate): the four
certificates re-derived byte for byte (0.6 s), lemma U at `w = 2..=8`
(2.2 s), the small formats, the parse cross-checks, eight mutations, and the
Python re-derivation (5 s, byte for byte, lemma U at `w = 2..=5`).

| injected defect | lemma U | small formats | parse checks | certificates |
|---|:-:|:-:|:-:|:-:|
| sticky `mid-mid2 > 0` instead of `> 1` | reject | reject | reject | |
| drop the borrow `hi -= mid < mid2` | reject | | reject | reject |
| fast path without the sticky bit | reject | reject | reject | reject |
| table rounded down instead of up | | | | reject |
| `log2Pow10` multiplier 108852 | | | reject | reject |
| `skewed` offset dropped | | reject | reject | reject |
| odd endpoints included (no nudge) | | reject | reject | |
| `unmin(x) = 4x - 1` | | | reject | |

The certificates alone do not see defects inside `uscale` that keep the
lemma's statement false only off the windows, or inside the algorithm steps
of lemmas S and P; those are what the lemma check and the cross-checks are
for, and each defect is rejected by at least one gate.

`make verify-full` adds `research/floatproof/gouscale/run_go.sh` (about 5
min): it pins the four Go source files by hash, re-extracts `pow10Tab` from
the toolchain and compares it with `data/go_pow10tab.txt`, runs real go1.27.5
on every value the certificates name (4,350 lines) and on 6,000,000 random
lines (printing, reading each output back, random `d * 10^p`), and compares
FNV-1a digests of `FormatFloat(x, 'e', -1, 32)` over all positive finite f32
with the model's (and reads every output back with `ParseFloat`). All agree.
Without `go` or the toolchain it prints UNVERIFIED and exits 2.

## 8. Against the author's proof

| | Russ Cox, "Proof by Ivy" (2026-01-19) | this certificate |
|---|---|---|
| object | the algorithm `Scale`: `top‖middle‖bottom` of the exact 192-bit product, sticky `middle != 0` or `>= 2` | Go's shipped `uscale`: `pm = hi<<64 - lo`, the fast path on `hi`'s low `s` bits, the borrow from `mid2`, sticky `mid-mid2 > 1`, then `shortFloat`, `parseFloat64/32`, `pack64/32` |
| algorithm to code | prose in the main post ("the fix-up looks different ... but it has the same effect") | lemma U, about the code's own operations, checked exhaustively at `w <= 8` |
| condition proved | `middle_R` in `[2, 2^m - 2]` for every `x` of `b` bits (Ivy, `modfirst`/min-max search per `p`) | `f` outside two windows, or the call evaluated exactly (floor_sum count and listing per section) |
| `p` range | `[-400, 400]` (Theorem 2), printing `b <= 55`, parsing `b <= 64` | exactly the `p` each call uses: printing -292..324 (f64), -31..45 (f32); parsing -345..310, -70..40 |
| inputs | `x` of at most 55 (printing) or 64 (parsing) bits | every bit pattern; every `d < 2^64` per `p` (Go uses `d <= 10^19`) |
| float32 | the proof states its bounds for the float64 algorithms; Go's float32 calls run their own constants through the same `uscale` and fall inside those bounds | own certificates, plus every positive finite f32 end to end |
| conversions | Short, FixedWidth, Parse | shortest printing and parsing; FixedWidth not covered |
| steps after scaling | argued in the main post | lemmas S and P, with the premises checked per section |
| link to the binary | Go's test suite | real go1.27.5 on all f32, all certificate values, 6M random lines |
| re-checkable | run the Ivy programs | `make verify` (Rust and Python print the same bytes) |

The two agree: every scaling the code performs is exact. The certificate is
wider in that it is about the code as shipped (lemma U closes the gap between
`Scale` and the optimised `uscale`, including the non-left-justified lower
endpoint of powers of two) and covers float32 and every 64-bit `d`. It is
narrower in `p` (only the values Go uses, not `[-400, 400]`) and leaves out
`FixedWidth`.

## 9. Reproduce

```text
cargo build --release -p floatproof
target/release/floatproof gouscale-cert gen crates/floatproof/proofs     # derive (0.6 s)
target/release/floatproof gouscale-cert check crates/floatproof/proofs   # compare + lemma U + cross-checks
target/release/floatproof gouscale-cert mutate crates/floatproof/proofs  # 8 defects
python3 -I crates/floatproof/tools/check_gouscale.py crates/floatproof/proofs
target/release/floatproof gouscale-cert f32-all                          # all f32 vs certified zmij model
sh research/floatproof/gouscale/run_go.sh target/release/floatproof crates/floatproof/proofs full
```

Not done: the older paths (go1.24 `ryuFtoaShortest`, go1.26 Dragonbox and
Eisel-Lemire) and `fixedWidthFloat`.
