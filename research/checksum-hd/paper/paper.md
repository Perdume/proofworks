---
title: "How many bit errors do the 64-bit CRCs in use detect? Exhaustive searches and a Lean proof of their Hamming distance tables"
subtitle: "proofworks research note OP-20"
date: "{{date}}"
---

# Abstract

Four 64-bit CRC generators carry most of today's 64-bit checksums: ECMA-182
(xz, Go's `crc64.ECMA`), the ISO 3309 polynomial (Go's `crc64.ISO`), Jones (Redis)
and the NVM Express polynomial (CRC-64/NVME, also called Rocksoft). For each
Hamming distance HD, the useful number is the longest data word over which every
error of HD − 1 or fewer bits is detected. Koopman's CRC Polynomial Zoo lists
these numbers, but its 64-bit page has been under construction since 2019:
the ECMA-182 and Jones rows have blank and lower-bound cells, the ISO row one
lower bound, and the NVMe polynomial is absent.

We settle all {{nsettled}} of those cells exactly and add the NVMe row, HD 3 to 16,
all {{nvme_exact}} cells exact, so no cell of the four rows is open any more.
Each upper bound is an explicit undetected error pattern; each lower
bound is an exhaustive search, logged, run by one of five search engines that
are cross-checked against brute force, an independent Python search,
Koopman's published values and each other. A new meet-in-the-middle engine,
`hdfast`, keeps its working tables inside the L2 cache and continues a search
from where the log left off, so a long search is a chain of short logged runs. Finally, a Lean 4 library
(core only, no Mathlib) proves the reduction from Hamming distance to minimal
multiples, checks every witness and the order of x in the kernel, and states each
table row as a theorem whose only hypotheses are the logged exhaustive searches.
For ECMA-182 it needs none up to HD 8: a BCH argument over GF(2^15) and a discrete
logarithm modulo the generator's factor of degree 17 prove the HD 5–8 entries
(126,701 and 65,470 bits) outright.

# 1. The question

A CRC with generator polynomial $g(x) = x^{64} + p(x)$ over GF(2) appends the 64
remainder bits of $m(x)\,x^{64} \bmod g$ to a message $m$. A transmission error
flips a set $E$ of bit positions of the codeword; it goes unnoticed exactly when
$g$ divides $e(x) = \sum_{i \in E} x^i$, position $i$ being the coefficient of
$x^i$ (the last codeword bit is $x^0$). A codeword with $k$ data bits has
$n = k + 64$ bits, positions $0, \dots, n-1$.

The CRC has Hamming distance at least $h$ at data length $k$ if every nonzero
error of fewer than $h$ bits inside an $(k + 64)$-bit codeword is detected.
Koopman's table [1, 2] lists, for each $h$, the largest such $k$; we call it the
entry $k_h$. Larger $h$ means fewer protected bits: $k_3 \ge k_4 \ge \dots$.

All four generators have $p(0) = 1$ (a $+1$ term), as every CRC does. In normal
form (bit $i$ of $p$ is the coefficient of $x^i$):

| generator | used by | normal form $p$ |
|---|---|---|
| ECMA-182 [3] | xz, Go `crc64.ECMA` | `0x42f0e1eba9ea3693` |
| ISO 3309 | Go `crc64.ISO`, SWISS-PROT | `0x000000000000001b` |
| Jones [4] | Redis | `0xad93d23594c935a9` |
| NVMe [5] | NVMe 64b Guard protection information | `0xad93d23594c93659` |

# 2. From Hamming distance to minimal multiples

Let $L_w$ be the smallest degree of a multiple of $g$ that has exactly $w$
terms and lowest term $x^0$ ($L_w = \infty$ if there is none).

**Theorem 1.** For every $h \ge 2$, the entry is
$$k_h = \min(L_2, \dots, L_{h-1}) - 64.$$

*Proof.* An undetected error $E$ with smallest position $m$ is $x^m f(x)$ with
$f$ a multiple of $g$ of the same weight and lowest term $x^0$, because $g$ and
$x$ are coprime ($p(0) = 1$). $E$ fits in $n$ bits iff $m + \deg f < n$, so the
shortest codeword containing an undetected error of weight $w$ has $L_w + 1$
bits. Hence HD $\ge h$ holds at $n$ bits iff $L_w \ge n$ for all $w < h$, and the
largest such $n$ is $\min_{w<h} L_w$. Weights 0 and 1 never occur ($g \nmid x^m$).
$\square$

This is Lean theorem `Checksum.hdAtLeast_iff` (Section 6). Two consequences
shape the work:

* An **upper bound** $k_h \le D - 64$ needs one witness: a weight-$w$ multiple
  of degree $D$ with $w < h$. Checking it is one polynomial division.
* A **lower bound** $k_h \ge N - 64$ needs, for every $w < h$, the fact that no
  weight-$w$ multiple with lowest term $x^0$ has degree below $N$. That is an
  exhaustive search over all $\binom{N-1}{w-2}$ choices of the middle terms, or
  an algebraic argument.

Two algebraic facts remove whole weights:

* **Weight 2** is the order of $x$ modulo $g$: $1 + x^e \equiv 0$ iff
  $x^e \equiv 1$. For the primitive generators (ISO, Jones, NVMe) it is
  $2^{64} - 1$; for ECMA-182, $g = (x+1)^2 m_1 m_3 m_5 p_{17}$ with $m_1$
  primitive of degree 15 and $p_{17}$ primitive of degree 17, and the order is
  $2 (2^{15}-1)(2^{17}-1) = 8{,}589{,}606{,}914$.
* **Odd weights** are impossible when $(x+1) \mid g$, i.e. when $g(1) = 0$,
  i.e. when $g$ has an even number of terms: every multiple then vanishes at 1
  and has even weight. ECMA-182 is such a generator; ISO, Jones and NVMe are not.

# 3. Search programs

All programs work with remainders: $\mathrm{val}(S) = \sum_{e\in S} x^e \bmod g$,
a 64-bit word, and $x^e \bmod g$ is computed by shifts and XORs (or by
square-and-multiply for large $e$). A weight-$w$ multiple with lowest term
$x^0$ is a set $\{0\} \cup S$ with $|S| = w - 1$ and $1 + \mathrm{val}(S) = 0$.
Every program re-checks each multiple it reports against $x^e \bmod g$ before
printing it, and every run, successful or not, is appended to a log with its
command line, start time, duration and the number of candidates it enumerated.

**`hdsearch tri`** (weight 3, any generator). Weight 3 asks for
$1 + x^a = x^b$, $0 < a < b < N$. The program streams $x^i \bmod g$ for $i < N$
in passes keyed by the top bits of the value, sorts each pass, and reports
pairs of values that differ only in bit 0. Cost: one step of the sequence
$x^i$ per $i$ and pass, and sorting $8N$ bytes in all; $N = 7.5 \cdot 10^9$ in
32 passes took ten minutes.

**`hdsearch mitm`** (any generator, $w \ge 4$). Split $S$ into its
$a = \lfloor (w-1)/2 \rfloor$ smallest elements $X$ and the $b = w - 1 - a$
largest $Y$; then $1 + \mathrm{val}(X) = \mathrm{val}(Y)$. Both sides are
generated one value partition (top bits) at a time from bucketed sub-tables, and
matched through a hash table sized for the L2 cache. Cost: about
$\binom{N}{b}$ lookups.

**`zech`** (primitive generators). With $g$ primitive every nonzero remainder
is a power of $x$. Writing the multiple as
$(1 + \sum_{Z_1} x^z) + x^c (1 + \sum_{Z_2} x^z)$, both brackets are powers of
$x$ and $c$ is a difference of discrete logarithms, so matching becomes a
near-collision search in sorted logarithms. Logarithms in $\mathrm{GF}(2^{64})$
use Pohlig–Hellman [7] over the smooth group order
$2^{64}-1 = 3 \cdot 5 \cdot 17 \cdot 257 \cdot 641 \cdot 65537 \cdot 6700417$
with full subgroup tables. Cost: $\binom{N}{(w-2)/2}$ logarithms. This is the
idea of Didier and Laigle-Chapuy [8] for low-weight multiples.

**`crtlog`** (ECMA-182). Its factors have degree at most 17, so
$\mathbb{F}_2[x]/g$ is a product of small rings where logarithms are table
lookups; equal coset keys and a Chinese-remainder difference give $c$. This
settles ECMA weights 4 to 8 in minutes.

**`hdfast`** (new; any generator, $w \ge 4$). The same $X$/$Y$ split as `mitm`,
with independent code and a different data layout:

1. All values are multiplied by a fixed $x^{M}$ ($M$ = `0x9E3779B97F4A7C15`).
   This is a bijection on remainders, so it preserves every equation, but it
   spreads the values: $x^e$ for $e < 64$ is a single bit, and without the
   mixing, sets of small exponents gave keys and fingerprints that collided
   20–45% of the time.
2. The values are split into $2^k$ partitions by their top $k$ bits. For each
   partition, every $X$ inserts $1 + \mathrm{val}(X)$ into a fingerprint filter
   of $2^{17}$ 64-bit slots (1 MiB, inside the 2 MiB L2 cache), four 16-bit
   fingerprints per slot; a slot that overflows becomes a wildcard.
3. Every $Y$ of the partition probes the filter, eight at a time with AVX-512
   gathers (a scalar loop where AVX-512 is missing). The few values that pass
   (about $10^{-5}$ of the probes) are checked exactly against the $X$ side of
   the partition, generated again and sorted.
4. With `--lo LO` only multiples of degree in $[LO, N)$ are enumerated: the
   continuation of an earlier search that found nothing below $LO$. A long
   search is therefore a chain of short runs, each of which leaves a log line
   for the range it covered; `logcov.py` merges the ranges, and a lower bound
   is only claimed for degrees that some run covered.

On four cores `hdfast` handles about $4 \cdot 10^7$ to $1.5 \cdot 10^9$ values per
second (inserts into the filters plus probes), the rate falling as the weight and
the tables grow; the logs record both counts and the time of every run.

**Driver.** `run_search.py` grows $N$ by a fixed factor (5–15%) until a
multiple appears; the first run that finds one has enumerated every degree
below its $N$, so its smallest multiple is $L_w$, and the witness file records
it together with the exhaustive bound. For `hdfast` it also narrows each run's
degree range until both inner tables fit in memory with at most two outer
positions per side: a run that does not fit gets a third outer position and
probes about four times more slowly (ECMA-182 weight 16, $[107, 113)$: 3,295 s).

**Several machines.** A run claims nothing beyond its own degree range, so one
search can be split between machines: `run_range.py` runs a given range and
appends it to that machine's log, and the logs are merged run by run (a run is
identified by its start time and command) before `logcov.py` reads them. The
last searches ran this way on up to nine 4-core machines. ECMA-182 weight 16
went one degree per run, each machine taking every fifth degree from 124; the
run for degree 129 found the minimum (5,017 s) after degrees 124 to 128 had
found none. A one-degree run enumerates the whole $X$ side again, so it costs
more per degree than a wider run, but with the degree fixed its $V$ table is
the smallest.

# 4. How the results are checked

* **Witnesses**, three times: Python integers (`verify_witnesses.py`), the Rust
  crate (`checksum witness`), and the Lean kernel (Section 6).
* **Search programs** (`cross_check.py`, `hdfast_brute.py`, both in
  `make verify.checksum`): against plain enumeration of every subset up to
  degree 40 on nine 8- to 16-bit CRCs, and for `hdfast` on twelve small CRCs,
  comparing the full set of minimum-degree multiples on both the AVX-512 and
  scalar paths, with and without `--lo`; against an independent incremental
  Python search below 2,000 bits on the CRC-64s, CRC-32 and CRC-32C; against
  Koopman's published CRC-32 and CRC-32C [6] rows entry by entry; and engine
  against engine (`crtlog`, `zech` and `hdfast` against `hdsearch`).
* **Known values**: where Koopman's table has an exact entry, it is
  reproduced (Section 5); none disagrees.
* **Tables from files**: `table.py` derives every entry from the witness files
  and logs; `gen_lean.py` derives the Lean statements from the same function, so
  the markdown tables, the crate's built-in table and the Lean theorems cannot
  disagree (the build fails if any is stale).

# 5. Results

{{tables}}

**What is new.** Against Koopman's 2019 page: the ECMA-182 cells HD 7–18 and
the Jones cells HD 8–16 (blank or lower bounds there) are exact, which completes
both rows; ISO HD 4 (a lower bound there) is exact; the NVMe row is new, and
exact from HD 3 to 16. ECMA-182 HD 18 needs no search of its own: with no
odd-weight multiples, HD 18 holds exactly as far as HD 17. Every cell Koopman lists as exact is
reproduced exactly, including Jones HD 4: the weight-3 search up to its degree
(every pair $a < b < 12{,}296{,}205{,}813$, eleven minutes) finds Koopman's
pattern and no other. ECMA-182's cells up to HD 8 are also proved in Lean
without any search (Section 5.2).

The searches behind the table are {{nruns}} logged runs, {{hours}} hours of
wall time on four cores.

## 5.1 Compared with a random generator

{{random}}

{{fit}} The exceptions are structural.
ECMA-182 is far worse than random at weight 4 and far better at weight 6:
126,765 and 65,534, where a random generator divisible by $x + 1$ (it divides
each even-weight candidate with probability $2^{-63}$) has medians {{m4_63}}
and {{m6_63}}. Its factors are small, which brings weight-4 multiples early,
and its BCH-like factors forbid weight 6 below $2 \cdot 32767$ (Section 5.2). It has no
odd-weight multiples at all, which is why its HD entries come in pairs. The
primitive generators reach the largest possible HD 3 length, $2^{64} - 65$ bits;
ECMA-182's HD 3 length is $2 \cdot 32767 \cdot 131071 - 64$.

## 5.2 ECMA-182: weights 4 and 6 have proofs

Koopman's table stops at "HD = 7, 8: $\ge$ 32,768" for ECMA-182. The exact value
is 65,470, and it follows from the structure of $g$, independently of the search;
so does the HD 5 and 6 value, 126,701.

$g = (x+1)^2 m_1 m_3 m_5 p_{17}$ where $m_1 = x^{15} + x + 1$ is primitive (its
root $\alpha$ has order $n = 32767$), $m_3$ and $m_5$ are the minimal
polynomials of $\alpha^3$ and $\alpha^5$, and $p_{17}$ has degree 17
(`ecma_bch.py` checks each fact). Let $f$ be a weight-6 multiple of $g$ with
lowest term $x^0$ and degree $D < 2n$.

1. Reduce the exponents of $f$ modulo $n$. Since $\alpha^n = 1$, the reduced
   word $f'$ still vanishes at $\alpha, \dots, \alpha^6$, so it lies in the
   length-$n$ BCH code of designed distance 7. It has weight at most 6, so
   $f' = 0$: the exponents of $f$ cancel in pairs modulo $n$.
2. All exponents lie in $[0, 2n)$, so a residue class holds at most $r$ and
   $r + n$, and $f = (1 + x^n) h$ with $h$ a sum of three distinct powers.
3. $n$ is odd, so $x + 1$ divides $1 + x^n$ exactly once, and $(x+1)^2 \mid f$
   requires $(x + 1) \mid h$, i.e. $h(1) = 0$. But $h$ has three terms, so
   $h(1) = 1$.

Hence $L_6 \ge 2n = 65534$. Multiples of degree exactly 65534 exist, and the
exhaustive `crtlog` search below 65,600 found 4,082 of them, all of the shape the
proof leaves open, and none shorter.

**Weight 4.** Step 1 pairs four exponents as well, but below $4n$ a pair can be
$n$, $2n$ or $3n$ apart. So a weight-4 multiple of degree $D < 4n$ is
$f = 1 + x^{kn} + x^b + x^{b + jn}$ with $k, j \in \{1, 2, 3\}$, and $m_1 m_3 m_5$
divides it automatically (it divides $1 + x^n$). Since $f(1) = 0$ (even
weight), $(x+1)^2 \mid f$ exactly
when the formal derivative of $f$ vanishes at 1, i.e. when the sum of the
exponents, $(k + j)n + 2b$, is even: when $k + j$ is even. Everything else
is decided modulo $p_{17}$. There $x$ has order $2^{17} - 1 = 131071$, a prime,
so $x^b (1 + x^{jn}) = 1 + x^{kn}$ fixes $b$ modulo 131071, and $b < 4n < 131071$:
$b = 0$ (the terms cancel, no pattern) for $k = j$, $b = 28464$ for
$(k, j) = (1, 3)$ and $b = 102607$ for $(3, 1)$. The first is the witness, of
degree $28464 + 3n = 126765$; the second has degree 135,374, beyond $4n$.
Hence $L_4 = 126765$ without a search.

With odd weights impossible, HD 5 and 6 hold up to exactly
$126765 - 64 = 126{,}701$ bits and HD 7 and 8 up to $65534 - 64 = 65{,}470$.
Section 6 proves both in Lean, with no search hypothesis. Weight 8 is out of
this argument's reach: the BCH code of designed distance 7 has words of weight 8.

## 5.3 The last cells

The last three cells to close were Jones HD 16 and NVMe HD 15 and 16; they
needed Jones $L_{15}$, NVMe $L_{14}$ and NVMe $L_{15}$. Jones weight 15 had run
range by range up to degree 159 (the range $[151, 159)$ alone took 11,560 s),
and above that the two inner tables of a run with a lower degree bound no longer
fit in 16 GB. A run from degree 0 needs only one: with equal inner sizes
(`--b2 5 --a2 5`) the $X$ side uses the $V$ table of the $Y$ side, here every
5-subset of the positions 1 to 166, 988 million entries (13.8 GB). One such run
for each generator enumerated every weight-15 multiple below degree 167 and
found Jones $L_{15} = 162$ (6,020 s) and NVMe $L_{15} = 143$ (5,440 s); NVMe
weight 14 in $[183, 199)$ found $L_{14} = 184$ (1,931 s). These give Jones
HD 16 = 98 bits, NVMe HD 15 = 120 and NVMe HD 16 = 79.

`hdfast`'s automatic choice keeps the $V$ table within 80% of the memory budget
and would have taken the slow three-position split here, so these runs set the
sizes by hand. They also used filters of $2^{20}$ slots (8 MiB, beyond the L2
cache) instead of $2^{17}$, and so 8 times fewer partitions: at these sizes the
pass of each partition over the buckets of the inner tables takes more time
than the probes. The weight-15 runs handled $2 \cdot 10^8$ values per second,
against 5 to $6 \cdot 10^7$ for the earlier weight-15 range runs.

# 6. The Lean proof

The library `lean/Checksum` (Lean 4.36 [9], core library only, `lake build --wfail`,
no `sorry`; the whole library checks in about 40 seconds on four cores) states
and proves the table rows.

**Specification** (`Checksum/Spec.lean`, the only file a reader must trust).
A remainder is a natural number below $2^{64}$; multiplying by $x$ is

```lean
def mulx (p u : Nat) : Nat :=
  ((u <<< 1) % 2 ^ 64) ^^^ (if u.testBit 63 then p else 0)
```

and $x^e \bmod g$ is `syn p e`, $e$ steps of `mulx` from 1. An error pattern
is a nonempty strictly increasing list of positions; `synSum p E` is the XOR of
`syn p e` over it. `HDAtLeast p n h` says every pattern of $1..h-1$ positions
below $n$ has `synSum ≠ 0`, and

```lean
def Entry (p h k : Nat) : Prop :=
  HDAtLeast p (k + 64) h ∧ ¬ HDAtLeast p (k + 65) h
```

is Koopman's entry. `MultipleAt p w D` (a witness) and `NoneBelow p w N` (what
a search shows) are the two statements about minimal multiples.

**Proved theorems.**

* `crc_undetected_iff`: the specification is what a CRC check sees. For the
  bit-serial CRC algorithm (a 64-bit register, one message bit at a time, any
  initial value and final XOR), flipping the codeword bits at the positions
  $E$ leaves the receiver's recomputed CRC equal to the received one iff
  `synSum p E = 0`. So `HDAtLeast` is a statement about the algorithm, not
  only about polynomials (`crc_detects`). A reflected CRC is the same
  algorithm on the bits in the order it reads them.
* `check_ecma182`, `check_we`, `check_xz`, `check_redis`, `check_nvme`,
  `check_go_iso`: on the message `"123456789"` that algorithm reproduces the
  catalogued check values [10] of CRC-64/ECMA-182, CRC-64/WE, CRC-64/XZ (Go's
  `crc64.ECMA`), CRC-64/REDIS, CRC-64/NVME and CRC-64/GO-ISO, the reflected
  ones by reading each byte least significant bit first and reversing the
  register at the end. The model is the algorithm in use, not a look-alike.
* `hdAtLeast_iff`: for odd $p < 2^{64}$,
  `HDAtLeast p n h ↔ ∀ w < h, NoneBelow p w n` (Theorem 1). The proof shifts an
  undetected pattern down to position 0, using that `mulx` is XOR-linear and,
  for odd $p$, injective.
* `entry_of`, `entry_le`, `le_entry`, `entry_exists`, `entry_unique`: how
  witnesses and searches pin the entry; `hdAtLeast_64`: every error in at most
  64 bits is detected.
* `synPow_eq`: square-and-multiply (`mulmod`, shift-and-add over the bits of
  the multiplier) computes `syn p e` for all $e < 2^{64}$. With it the kernel
  evaluates $x^e \bmod g$ for $e \approx 10^{10}$ or $2^{64}$ in milliseconds,
  and `multipleAt_of_check` turns one Boolean computation into a witness.
* `orderCheck_sound`: the order certificate (an exponent $M$ with
  $x^M = 1$, its prime factors $q$ with $x^{M/q} \ne 1$, each prime proved by
  trial division) gives `NoneBelow p 2 M`; weight 2 is therefore proved, not
  assumed, for all four generators.
* `noneBelow_odd`: if $p$ has an odd number of set bits (i.e. $(x+1) \mid g$),
  there is no multiple of odd weight. The proof tracks the parity of the 64
  remainder bits, which `mulx` preserves.
* `Bch.ecma_w6`, `Bch.ecma_w4`: Section 5.2 in Lean. `Gf.F` is
  $\mathrm{GF}(2^{15}) = \mathrm{GF}(2)[x]/(x^{15} + x + 1)$ as an instance of
  Lean's `Grind.CommRing` (a kernel walk over the powers of $x$ shows that they
  reach every nonzero element; $u \cdot v$ applies $x^{\log u}$ to $v$).
  A remainder is evaluated at a root $\gamma$ of $g$ in any ring where
  multiplying by $\gamma$ is XOR-linear (`ev_synSum`), so the kernel checks
  $g(\alpha) = g(\alpha^3) = g(\alpha^5) = 0$, $g(1 + \varepsilon) = 0$ in
  $\mathrm{GF}(2)[\varepsilon]/\varepsilon^2$ and $g = 0$ modulo $p_{17}$. Instead
  of the BCH bound, Newton's identities for four and six elements of
  characteristic 2 (proved by `grind`) pair the positions. For weight 4, the
  periods of an orbit of multiplication by $x$ modulo $p_{17}$ are closed under
  gcd, so with $2^{17} - 1$ prime one kernel computation per $(k, j)$ fixes $b$.

**The tables** (`Checksum/{Ecma,Jones,Nvme,Iso}.lean`, generated by
`gen_lean.py`). Each file defines the generator, checks every witness by
`decide +kernel`, proves the order of $x$, and collects the exhaustive searches
as the fields of a structure `Searches`. Then, for instance,

```lean
theorem Checksum.Nvme.table (S : Searches) :
    Entry p 3 18446744073709551551 ∧ Entry p 4 3279135603 ∧ ... ∧
    Entry p 10 1015 ∧ Entry p 11 522 ∧ ... ∧ {{nvme15}} ∧ {{nvme16}}
theorem Checksum.Ecma.hd5 : Entry p 5 126701      -- no hypothesis
theorem Checksum.Ecma.hd7 : Entry p 7 65470       -- no hypothesis
```

The upper bound of every cell, and the cells that depend only on weights 2, odd
weights and ECMA-182's weights 4 and 6 (HD 3 for all four generators, HD 3 to 8
for ECMA-182), are proved outright; the other lower bounds take `Searches` as
their only hypothesis. `#print axioms` shows `propext`,
`Classical.choice` and `Quot.sound` and nothing else: no `native_decide`, no
`sorry`.

The searches stay hypotheses on purpose: the largest ones decide about
$10^{20}$ candidate patterns with about $10^{12}$ table operations each, far
beyond what the kernel can evaluate. The division of labour is the usual one for computer-assisted
proofs: Lean checks the mathematics (the reduction, the witnesses, the orders,
the parity and BCH arguments) and states precisely which computational facts the table
rests on; the computations are logged, repeatable (`rerun.sh`) and
cross-checked (Section 4).

# 7. Reproducing

```sh
make verify.checksum          # witnesses (Python, Rust), orders, ECMA proof
                              # premises, cross-checks, tables up to date
cd lean && make verify        # the Lean libraries (Checksum: about 40 s)
research/checksum-hd/rerun.sh quick   # re-run the shorter exact searches
research/checksum-hd/rerun.sh all     # every search behind the table (hours)
```

# References

1. P. Koopman, *CRC Polynomial Zoo*, 64-bit page,
   <https://users.ece.cmu.edu/~koopman/crc/crc64.html> (last update 2019).
2. P. Koopman and T. Chakravarty, "Cyclic redundancy code (CRC) polynomial
   selection for embedded networks", *DSN 2004*.
3. ECMA-182, *Data interchange on 12,7 mm 48-track magnetic tape cartridges —
   DLT1 format*, 1992 (the CRC-64 polynomial used by xz).
4. D. T. Jones, "An improved 64-bit cyclic redundancy check for protein
   sequences", University College London, 2002 (as cited in Redis
   `src/crc64.c`).
5. NVM Express, *NVM Command Set Specification* 1.0b, §5.2 (64b CRC protection
   information), 2021; Linux `lib/crc64.c` (CRC64-NVME).
6. G. Castagnoli, S. Bräuer and M. Herrmann, "Optimization of cyclic
   redundancy-check codes with 24 and 32 parity bits", *IEEE Transactions on
   Communications* 41(6), 1993.
7. S. Pohlig and M. Hellman, "An improved algorithm for computing logarithms
   over GF(p) and its cryptographic significance", *IEEE Transactions on
   Information Theory* 24(1), 1978.
8. F. Didier and Y. Laigle-Chapuy, "Finding low-weight polynomial multiples
   using discrete logarithm", *ISIT 2007*, pp. 1036–1040.
9. L. de Moura and S. Ullrich, "The Lean 4 theorem prover and programming
   language", *CADE-28*, 2021.
10. G. Cook, *Catalogue of parametrised CRC algorithms* (RevEng), CRC-64
    entries, <https://reveng.sourceforge.io/crc-catalogue/17plus.htm>.
