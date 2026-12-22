/-!
# CRC error detection with a 64-bit generator: the specification

A CRC with generator `g = x^64 + p` (`p` the "normal form": bit `i` of `p` is the
coefficient of `x^i`, and `p` is odd, i.e. `g` has a `+1` term) computes remainders in
`GF(2)[x] / g`. A remainder is a number below `2^64` whose bit `i` is the coefficient of
`x^i`. Multiplying a remainder by `x` shifts it left by one bit; the coefficient of `x^64`
that falls off is replaced by `p`, because `x^64 ≡ p (mod g)`. That is the whole
arithmetic this file needs (`mulx`): `x^e mod g` is `e` such steps from `1` (`syn`).

A CRC is linear, so it misses an error pattern (a set `E` of flipped bit positions)
exactly when the remainders `x^e mod g`, `e ∈ E`, XOR to `0` (`synSum`), i.e. when `g`
divides `∑_{e ∈ E} x^e`. Positions are counted from the last bit of the codeword (the
lowest power of `x`); a codeword of `n` bits uses positions `0 .. n-1`, its last 64 bits
being the CRC itself.

`HDAtLeast p n h`: every error of `1 .. h-1` bits inside an `n`-bit codeword is detected.
`Entry p h k`: `k` is the longest data word (codeword `k + 64` bits) with that property,
the number Koopman's tables list for "HD = h".

This file is the only thing a reader has to trust besides the Lean kernel; everything
else is proved from it.
-/

namespace Checksum

/-- Multiply the remainder `u` by `x` modulo `g = x^64 + p`. -/
def mulx (p u : Nat) : Nat :=
  ((u <<< 1) % 2 ^ 64) ^^^ (if u.testBit 63 then p else 0)

/-- `step p k u = u * x^k mod g`: `k` multiplications by `x`. -/
def step (p : Nat) : Nat → Nat → Nat
  | 0, u => u
  | k + 1, u => mulx p (step p k u)

/-- `syn p e = x^e mod g`: the CRC remainder of a single flipped bit at position `e`. -/
def syn (p e : Nat) : Nat := step p e 1

/-- The CRC remainder of the error pattern `E`: the XOR of `x^e mod g` over `e ∈ E`. -/
def synSum (p : Nat) : List Nat → Nat
  | [] => 0
  | e :: E => syn p e ^^^ synSum p E

/-- An error pattern: a nonempty, strictly increasing list of bit positions. -/
def Pattern (E : List Nat) : Prop := E ≠ [] ∧ E.Pairwise (· < ·)

/-- Every error of `1 .. h-1` bits inside a codeword of `n` bits is detected. -/
def HDAtLeast (p n h : Nat) : Prop :=
  ∀ E : List Nat, Pattern E → E.length < h → (∀ e ∈ E, e < n) → synSum p E ≠ 0

/-- Koopman's table entry: data words of `k` bits (codewords of `k + 64` bits) have
Hamming distance at least `h`, data words of `k + 1` bits do not. -/
def Entry (p h k : Nat) : Prop :=
  HDAtLeast p (k + 64) h ∧ ¬ HDAtLeast p (k + 65) h

/-- `g` has a multiple of weight `w`, lowest term `x^0` and degree `D`: an undetected
pattern of `w` bits from position `0` to position `D`. -/
def MultipleAt (p w D : Nat) : Prop :=
  ∃ E : List Nat, Pattern E ∧ E.head? = some 0 ∧ E.length = w ∧ synSum p E = 0 ∧
    D ∈ E ∧ ∀ e ∈ E, e ≤ D

/-- Every weight-`w` multiple of `g` with lowest term `x^0` has degree at least `N`
(it has a term `x^e` with `e ≥ N`). This is what an exhaustive search below `N` shows. -/
def NoneBelow (p w N : Nat) : Prop :=
  ∀ E : List Nat, Pattern E → E.head? = some 0 → E.length = w → synSum p E = 0 →
    ∃ e ∈ E, N ≤ e

end Checksum
