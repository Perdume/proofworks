# checkdigit results (OP-19)

## 1. A 4-digit decimal code with one check digit that catches every single error, transposition and twin error exists

**Question** (Verhoeff, *Error detecting decimal codes*, Mathematisch Centrum 1969, §1.5): is there a decimal code
of length 4 with one check digit (1,000 codewords) that detects all single errors, all adjacent transpositions
(`ab → ba`) and all twin errors (`aa → bb`)? Verhoeff had such a code for length 3 and wrote that none was known
for length 4 or more, that extending the 3-digit code "is a tremendous task" and that non-existence would be hard
to prove. Dunning (arXiv [2501.06641](https://arxiv.org/abs/2501.06641), [2504.05326](https://arxiv.org/abs/2504.05326),
2025) still quotes it as open; a 4-digit code splits into 10 pairwise-disjoint 3-digit codes (one per first digit),
and the 2025 paper had found 3.

**Answer: yes.** Two such codes, found 2026-12-09:

| file | symmetry imposed | kissat 4.0.4 | jump transp. missed | jump twin missed |
|---|---|---|---|---|
| [`codes/q10_L4_TW_z9.txt`](codes/q10_L4_TW_z9.txt) | `x → x+1 mod 9` on `0..8`, `9` fixed (Z9) | SAT, 258 s, `--seed=1` | 162 / 1,800 | 216 / 1,800 |
| [`codes/q10_L4_TW_z3x3.txt`](codes/q10_L4_TW_z3x3.txt) | translations of GF(9) on `0..8`, `9` fixed (Z3×Z3) | SAT, 356 s, `--seed=1` | 270 / 1,800 | 162 / 1,800 |

The brief's thread reproduced the Z9 result independently (equality clauses on top of `cd_cnf.py`, another seed,
about 4 minutes, a third code: `codes/q10_L4_TW_z9_independent.txt` on that branch).

**Check it** (seconds, no solver):

```sh
python3 research/checkdigit/verify_code.py 10 research/checkdigit/codes/q10_L4_TW_z9.txt
# q=10 L=4 words=1000 single-undetected=0 transposition-undetected=0 twin-undetected=0 jump-transposition-undetected=162 jump-twin-undetected=216
cargo run -q --release -p checkdigit -- code -c single,transposition,twin research/checkdigit/codes/q10_L4_TW_z9.txt
```

`make verify.checkdigit` runs both checkers on every code file and compares every count. The code is in the crate as
scheme `q10-l4` (`checkdigit gen -s q10-l4 123` → `1237`).

**Re-find it** (minutes):

```sh
python3 research/checkdigit/sym_cnf.py 10 4 T,W '(0 1 2 3 4 5 6 7 8)' z9.cnf   # sha256 eb30b878...0588ae, 1,112 vars
kissat -q --seed=1 z9.cnf > z9.out                                               # s SATISFIABLE
python3 research/checkdigit/decode.py z9.cnf.map z9.out > code.txt
```

`sym_cnf.py` builds the CNF of `cd_cnf.py` (one variable per word, exactly one codeword per line, a binary clause per
pair of words related by an error, the implied "one twin codeword per slice" clauses) with one variable per *orbit*
of words under the group, so a solution is a code invariant under the group. Without symmetry the instance has 10,000
variables and was undecided after 40 minutes; the 10 symmetry cubes of `mkcubes.py` were still running after 20.

**Structure of the Z9 code.** With `+1` meaning `x+1 mod 9` on `0..8` and `9+1 = 9`, the check digit `f(a,b,c)`
satisfies `f(a+1, b+1, c+1) = f(a,b,c) + 1`, so 112 values fix the whole table: `f(0,b,c)` for all `b, c` (below),
`f(9,0,c) = 5 8 9 6 3 2 1 7 0 4` for `c = 0..9` (equal to row `b = 4`), `f(9,9,0) = 2`, `f(9,9,9) = 9`.

```
f(0,b,c)   c=0 1 2 3 4 5 6 7 8 9
b=0          4 1 3 8 2 9 0 6 5 7
b=1          8 7 6 3 5 1 4 9 2 0
b=2          7 9 5 2 1 0 6 8 4 3
b=3          0 2 7 1 9 8 5 4 3 6
b=4          5 8 9 6 3 2 1 7 0 4
b=5          3 0 8 7 4 6 2 5 9 1
b=6          6 5 2 4 0 3 9 1 7 8
b=7          2 3 4 5 6 7 8 0 1 9
b=8          1 6 0 9 7 4 3 2 8 5
b=9          9 4 1 0 8 5 7 3 6 2
```

**Which symmetries cannot work** (all refuted by kissat in under a second, recorded so nobody re-tries them):

- *Reversal* `abcd ↔ dcba`, alone or with any group: UNSAT for q = 5, 7 and 10.
- *Any group element whose fixed symbols number 2, 3 or 6*: if `g` fixes the set `F`, the codewords inside `F⁴`
  form a code over `|F|` symbols with the same properties, and none exists for `|F| = 2, 3` (a slice permutation
  needs one fixed point and no 2-cycle) or `|F| = 6` (the DRAT certificate `certs/Q6_L4_T_W.cert`). This rules out
  Z7, Z8, the dihedral and affine extensions of Z9 (`x → −x` fixes `0` and `9`), and Z5 with five fixed points
  (refuted directly).
- *A fixed-point-free involution* (Z10 = ⟨(0 1 … 9)⟩, whose fifth power is one): Z10 refuted in 0.3 s; the
  involution alone was undecided after 300 s.
- Z5 × 2 = ⟨(0 1 2 3 4)(5 6 7 8 9)⟩ and Z3 = ⟨(0 1 2)(3 4 5)(6 7 8)⟩: undecided after 300 s (not pursued).

## 2. Open: all five classes at length 4, and length 5

Stopped after 27 minutes of kissat 4.0.4 (`--seed=1`, one core each, 2026-12-09) without an answer. The instances
are deterministic; anyone can resume them with `sym_cnf.py` (hashes are of the full CNF file):

| q | L | classes | symmetry | CNF | status |
|---|---|---|---|---|---|
| 10 | 4 | T, W, JT, JW | Z9: `'(0 1 2 3 4 5 6 7 8)'` | sha256 prefix `4abd31f259c0d303` (1,112 vars) | undecided at 27 min |
| 10 | 4 | T, W, JT, JW | Z3×Z3: `'(0 1 2)(3 4 5)(6 7 8);(0 3 6)(1 4 7)(2 5 8)'` | sha256 prefix `88891b0eb8060e23` | undecided at 27 min |
| 10 | 5 | T, W | Z9 | sha256 prefix `b05c2ea0a33819b9` (11,112 vars, 295,062 clauses) | undecided at 27 min |

A length-4 decimal code catching all five classes would also answer the stronger form of Verhoeff's question; the
length-3 one exists (`codes/q10_L3_all.txt`). Length 5 with T and W is the next step after §1.

### 2-1. Work in progress (2026-12-11, stopped at the user's request)

- The three instances above (hashes checked) were re-run with kissat 4.0.4 `--seed=2` (`--sat` for the two Z9 ones):
  still undecided after 683 s each when stopped.
- **Reversal cannot work for T, W at length 4, for any q ≥ 2** (explains the UNSAT runs of §1): in a code invariant
  under `abcd ↔ dcba`, fix `a = d`; the middle permutation `μ` (`c = μ(b)` for the codewords `(a, b, c, a)`) satisfies
  `μ = μ⁻¹`, so with no 2-cycle (T at 2-3) it is the identity, but W at 2-3 needs exactly one fixed point. With
  `abcd ↦ π(d)π(c)π(b)π(a)` the same slice gives `πμ` an involution, so `π` must fix `μ`'s fixed point; kissat still
  refutes Z9 + this map with `π = −x` in 6.4 s and Z3×Z3 + it in 5.0 s (606 orbit variables each).
- **All five classes at length 4 have two more symmetries**: the pairs at distance ≤ 2 form K4 minus the edge {1,4},
  so swapping positions 2 and 3, or 1 and 4 (`abcd ↦ dbca`, i.e. every `a ↦ f(a, b, c)` an involution), maps every
  error class onto one. A pure 2-3 swap is impossible (T at 2-3). `gsym.py` (orbit CNF for groups that may also
  permute positions) gives: Z9 + (1 4) UNSAT 1.9 s; Z9 + (2 3)∘(−x), Z9 + (1 4)∘(−x), Z3×Z3 + (1 4),
  Z5×Z5 + (1 4)∘(i ↔ i+5) UNSAT under 0.1 s; **(1 4) alone (5,500 vars) undecided at 300 s, Z5×Z5 + (1 4)
  (1,100 vars) undecided at 120 s**. These two are the next candidates.
- Another thread ran 29 symbol groups for all five classes at 300 s each: all UNSAT within a second except Z9, Z3×Z3
  and Z5×Z5 = `(0 1 2 3 4)(5 6 7 8 9)` (2,000 vars), undecided.

## 3. Alphanumeric codes with one check symbol: all five classes at every length

For an alphabet of `q` symbols read as a ring `R` and a check `Σ wⱼ xⱼ = 0` (`j` counted from the right, `w₀`
a unit), an error changing positions `i, j` by `δ, ±δ` goes unnoticed only if `(wᵢ ∓ wⱼ) δ = 0`. Taking `R` a
product of fields and every weight difference and sum at distance 1 and 2 a unit catches single errors, adjacent and
jump transpositions, twin and jump twin errors at *every* length:

- **q = 32 (Crockford Base32)**: `R = GF(32)`, `wⱼ = αʲ` with `α⁵ = α² + 1`. Distinct weights at distance `< 31`
  make every transposition and twin error up to distance 30 detectable (characteristic 2: difference = sum).
  Crate scheme `cd32`.
- **q = 36 (`0-9A-Z`)**: `R = GF(4) × GF(9)`, symbol `v ↦ (v div 9, v mod 9)`, `wⱼ = (ωʲ, (1+i)ʲ)`.
  `ω` has order 3 and `1+i` order 8 with `(1+i)⁴ = −1`, so `ωᵈ ≠ 1`, `(1+i)ᵈ ≠ ±1` for `d = 1, 2`.
  Crate scheme `cd36`. (ISO 7064 MOD 37-2 reaches the same classes only with a 37th check symbol `*`; the
  36-symbol hybrid MOD 37,36 misses 0.16% of transpositions and 1.9% of twin errors at length 12.)
- The construction needs, in every field factor, three non-zero weights that are pairwise neither equal nor
  opposite (any three consecutive positions). GF(2), GF(3) and GF(5) have fewer than three such classes, so it
  fails whenever `q` has one of them as a factor: `q ≡ 2 (mod 4)` (decimal, 26 letters), and `q` divisible by
  3 or 5 but not by 9 or 25. Decimal codes are the case Verhoeff asked about, and §1 shows that at length 4 they
  exist anyway, without ring structure.

`make verify.checkdigit` checks `cd32` and `cd36` for all five classes at lengths 2..12 with the exact profile, and
the Python oracle re-implements both from the weight formulas (not the Horner form the crate uses).

## 4. Base 6 (the impossible case): fewest twin errors missed

Base 6, length 4 cannot catch all transpositions and all twin errors (`certs/Q6_L4_T_W.cert`). Keeping every
single error and every adjacent transposition, iterative SAT with a sequential-counter bound on the number of
twin-related codeword pairs (`q6_min_twins.py 6 4`, CaDiCaL 1.9.5 via pysat) found
[`codes/q6_L4_T_minW20.txt`](codes/q6_L4_T_minW20.txt): 20 such pairs, i.e. 40 of the 540 ordered twin errors
missed (7.4%), after about 150 s. The search for 19 was stopped after 20 minutes, so **the optimum is open**
(somewhere in 1..20). For comparison the transposition-only code `codes/q6_L4_T.txt` misses all 540.

## 5. Small cases with all five classes

| q | L | classes | answer | evidence |
|---|---|---|---|---|
| 6 | 3 | T, W, JT, JW | does not exist | `certs/Q6_L3_all.cert`: kissat DRAT proof checked by drat-trim (0.2 s), re-derived by `make verify` |
| 26 (letters) | 3 | T, W, JT, JW | exists | [`codes/q26_L3_all.txt`](codes/q26_L3_all.txt) (676 codewords, kissat, under 5 minutes, no symmetry) |

26 ≡ 2 (mod 4), so the field construction of §3 does not apply to letters; this code shows length 3 is still
possible. Length 4 over 26 letters is not attempted.

## 6. Error profiles of real schemes

[`PROFILES.md`](PROFILES.md): the exact share of each error class missed by 14 variable-length schemes at lengths
4..12 and by 25 fixed-length identifiers (ISBN, ISSN, Korean BRN/CRN/RRN/ARN, ISO 6346, ABA, VIN, CAS, IBAN for
seven countries). Highlights: Luhn and GS1 miss every jump transposition; 사업자등록번호 misses 10.9% of adjacent
transpositions and 29.4% of twin errors; 법인등록번호 misses 5.1% of single errors; 주민등록번호 misses 1.7% of single
errors; VIN misses 7.8% of single errors; IBAN (two check digits mod 97) misses none of the five classes.
