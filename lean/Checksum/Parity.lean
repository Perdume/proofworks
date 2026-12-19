import Checksum.Reduce

/-!
# Odd weights when `x + 1` divides `g`

`g(1) = 1 + p(1)`, so `x + 1` divides `g = x^64 + p` exactly when `p` has an odd number of
set bits. Then every multiple of `g` vanishes at `1`, i.e. has even weight, and no error
of odd weight goes undetected (ECMA-182 is such a generator).

In remainder terms: the parity of the 64 bits is preserved by `mulx` (the bit shifted out
is replaced by `p`, which has parity 1), so every `x^e mod g` has parity 1 and the
remainder of a pattern has the parity of its length (`par_synSum`).
-/

namespace Checksum

/-- Parity of the low `k` bits of `u`. -/
def par : Nat → Nat → Bool
  | 0, _ => false
  | k + 1, u => par k u ^^ u.testBit k

theorem par_zero_right : ∀ k, par k 0 = false
  | 0 => rfl
  | k + 1 => by simp [par, par_zero_right k]

theorem par_xor : ∀ k a b, par k (a ^^^ b) = (par k a ^^ par k b)
  | 0, _, _ => rfl
  | k + 1, a, b => by
    simp only [par, par_xor k a b, Nat.testBit_xor]
    cases par k a <;> cases par k b <;> cases a.testBit k <;> cases b.testBit k <;> rfl

/-- Shifting left by one inside 64 bits moves the low `k` bits up by one place. -/
theorem par_shift (u : Nat) : ∀ k, k ≤ 63 → par (k + 1) ((u <<< 1) % 2 ^ 64) = par k u
  | 0, _ => by simp [par]
  | k + 1, hk => by
    have ih := par_shift u k (by omega)
    simp only [par] at ih ⊢
    rw [ih]
    simp only [Nat.testBit_mod_two_pow, Nat.testBit_shiftLeft]
    have h1 : k + 1 < 64 := by omega
    have h2 : k + 1 ≥ 1 := by omega
    simp [h1, h2]

theorem par_mulx {p : Nat} (hp : par 64 p = true) (u : Nat) : par 64 (mulx p u) = par 64 u := by
  unfold mulx
  rw [par_xor, par_shift u 63 (by decide)]
  show (par 63 u ^^ par 64 (if u.testBit 63 = true then p else 0)) = (par 63 u ^^ u.testBit 63)
  cases u.testBit 63
  · simp [par_zero_right]
  · simp [hp]

theorem par_syn {p : Nat} (hp : par 64 p = true) : ∀ e, par 64 (syn p e) = true
  | 0 => by rw [syn_zero]; decide +kernel
  | e + 1 => by rw [syn_succ, par_mulx hp, par_syn hp e]

theorem par_synSum {p : Nat} (hp : par 64 p = true) :
    ∀ E : List Nat, par 64 (synSum p E) = decide (E.length % 2 = 1)
  | [] => by simp [synSum, par_zero_right]
  | e :: E => by
    rw [synSum, par_xor, par_syn hp, par_synSum hp E, List.length_cons]
    by_cases h : E.length % 2 = 1
    · have : ¬ (E.length + 1) % 2 = 1 := by omega
      simp [h, this]
    · have : (E.length + 1) % 2 = 1 := by omega
      simp [h, this]

/-- If `x + 1` divides `g` (odd parity of `p`), there is no multiple of odd weight. -/
theorem noneBelow_odd {p w : Nat} (hp : par 64 p = true) (hw : w % 2 = 1) (N : Nat) :
    NoneBelow p w N := by
  intro E _ _ hl hs
  have := par_synSum hp E
  rw [hs, par_zero_right, hl] at this
  simp [hw] at this

end Checksum
