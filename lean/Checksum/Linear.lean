import Checksum.Spec

/-!
# Multiplication by `x` is linear and, for an odd `p`, injective

Facts about `mulx`/`step` used by every later file:

* remainders stay below `2^64` (`mulx_lt`, `step_lt`, `syn_lt`, `synSum_lt`);
* `mulx` and `step` are XOR-linear (`mulx_xor`, `step_xor`), so `synSum` commutes with
  shifting a pattern (`synSum_map_add`);
* `step p (a + b) u = step p a (step p b u)` (`step_add`);
* when `p` is odd (`g` has a `+1` term) multiplication by `x` is injective on remainders
  (`mulx_eq_zero`, `step_eq_zero`): `x` is a unit modulo `g`.
-/

namespace Checksum

theorem two_pow_64_pos : 0 < 2 ^ 64 := Nat.two_pow_pos 64

theorem mulx_lt {p : Nat} (hp : p < 2 ^ 64) (u : Nat) : mulx p u < 2 ^ 64 := by
  unfold mulx
  apply Nat.xor_lt_two_pow (Nat.mod_lt _ two_pow_64_pos)
  split
  · exact hp
  · exact two_pow_64_pos

theorem step_lt {p u : Nat} (hp : p < 2 ^ 64) (hu : u < 2 ^ 64) : ∀ k, step p k u < 2 ^ 64
  | 0 => hu
  | _ + 1 => mulx_lt hp _

theorem syn_lt {p : Nat} (hp : p < 2 ^ 64) (e : Nat) : syn p e < 2 ^ 64 :=
  step_lt hp (by decide) e

theorem synSum_lt {p : Nat} (hp : p < 2 ^ 64) : ∀ E : List Nat, synSum p E < 2 ^ 64
  | [] => two_pow_64_pos
  | e :: E => Nat.xor_lt_two_pow (syn_lt hp e) (synSum_lt hp E)

theorem mulx_xor (p a b : Nat) : mulx p (a ^^^ b) = mulx p a ^^^ mulx p b := by
  have hs : ((a ^^^ b) <<< 1) % 2 ^ 64 = ((a <<< 1) % 2 ^ 64) ^^^ ((b <<< 1) % 2 ^ 64) := by
    rw [Nat.shiftLeft_xor_distrib, Nat.xor_mod_two_pow]
  have hi : (if (a ^^^ b).testBit 63 then p else 0)
      = (if a.testBit 63 then p else 0) ^^^ (if b.testBit 63 then p else 0) := by
    rw [Nat.testBit_xor]
    cases a.testBit 63 <;> cases b.testBit 63 <;> simp
  unfold mulx
  rw [hs, hi]
  -- (A ^ B) ^ (P ^ Q) = (A ^ P) ^ (B ^ Q)
  generalize (a <<< 1) % 2 ^ 64 = A
  generalize (b <<< 1) % 2 ^ 64 = B
  generalize (if a.testBit 63 = true then p else 0) = P
  generalize (if b.testBit 63 = true then p else 0) = Q
  rw [Nat.xor_assoc, Nat.xor_assoc, ← Nat.xor_assoc B P Q, Nat.xor_comm B P,
    Nat.xor_assoc P B Q]

theorem mulx_zero (p : Nat) : mulx p 0 = 0 := by
  simp [mulx]

theorem step_xor (p : Nat) : ∀ k a b, step p k (a ^^^ b) = step p k a ^^^ step p k b
  | 0, _, _ => rfl
  | k + 1, a, b => by simp only [step, step_xor p k a b, mulx_xor]

theorem step_zero (p : Nat) : ∀ k, step p k 0 = 0
  | 0 => rfl
  | k + 1 => by simp only [step, step_zero p k, mulx_zero]

/-- `x^(a+b) u = x^a (x^b u)`. -/
theorem step_add (p : Nat) : ∀ a b u, step p (a + b) u = step p a (step p b u)
  | 0, b, u => by simp [step]
  | a + 1, b, u => by
    rw [Nat.add_right_comm]
    simp only [step, step_add p a b u]

theorem step_one (p u : Nat) : step p 1 u = mulx p u := rfl

theorem syn_zero (p : Nat) : syn p 0 = 1 := rfl

theorem syn_succ (p e : Nat) : syn p (e + 1) = mulx p (syn p e) := rfl

theorem syn_add (p a b : Nat) : syn p (a + b) = step p a (syn p b) := by
  unfold syn; exact step_add p a b 1

/-- Shifting every position of a pattern by `s` multiplies its remainder by `x^s`. -/
theorem synSum_map_add (p s : Nat) :
    ∀ E : List Nat, synSum p (E.map (· + s)) = step p s (synSum p E)
  | [] => by simp [synSum, step_zero]
  | e :: E => by
    simp only [List.map, synSum, synSum_map_add p s E, step_xor]
    rw [Nat.add_comm, syn_add]

/-- For an odd `p`, `x * u ≡ 0 (mod g)` forces `u = 0`: bit 0 of `mulx p u` is the top
bit of `u`, and if that is clear `mulx` is a plain shift. -/
theorem mulx_eq_zero {p u : Nat} (hp : p % 2 = 1) (hu : u < 2 ^ 64) (h : mulx p u = 0) :
    u = 0 := by
  unfold mulx at h
  cases h63 : u.testBit 63
  · -- top bit clear: `mulx p u = (u <<< 1) % 2^64`
    simp only [h63, Bool.false_eq_true, ite_false, Nat.xor_zero] at h
    apply Nat.eq_of_testBit_eq
    intro i
    simp only [Nat.zero_testBit]
    by_cases hi : i < 63
    · have := congrArg (fun v => v.testBit (i + 1)) h
      simp only [Nat.testBit_mod_two_pow, Nat.testBit_shiftLeft, Nat.zero_testBit] at this
      have h1 : i + 1 < 64 := by omega
      have h2 : i + 1 ≥ 1 := by omega
      simp only [h1, h2, decide_true, Bool.true_and, Nat.add_sub_cancel] at this
      exact this
    · by_cases hi63 : i = 63
      · subst hi63; exact h63
      · apply Nat.testBit_lt_two_pow
        exact Nat.lt_of_lt_of_le hu (Nat.pow_le_pow_right (by decide) (by omega))
  · -- top bit set: bit 0 of `mulx p u` is bit 0 of `p`, which is 1
    simp only [h63, ite_true] at h
    have := congrArg (fun v => v.testBit 0) h
    simp only [Nat.testBit_xor, Nat.testBit_mod_two_pow, Nat.testBit_shiftLeft,
      Nat.zero_testBit] at this
    have hp0 : p.testBit 0 = true := Nat.mod_two_eq_one_iff_testBit_zero.mp hp
    simp [hp0] at this

theorem step_eq_zero {p : Nat} (hp : p % 2 = 1) (hp64 : p < 2 ^ 64) :
    ∀ k {u}, u < 2 ^ 64 → step p k u = 0 → u = 0
  | 0, _, _, h => h
  | k + 1, _, hu, h => step_eq_zero hp hp64 k hu (mulx_eq_zero hp (step_lt hp64 hu k) h)

theorem xor_eq_zero {a b : Nat} (h : a ^^^ b = 0) : a = b := by
  apply Nat.eq_of_testBit_eq
  intro i
  have := congrArg (fun v => v.testBit i) h
  simp only [Nat.testBit_xor, Nat.zero_testBit] at this
  cases ha : a.testBit i <;> cases hb : b.testBit i <;> simp_all

/-- `x^k` is injective on remainders when `p` is odd. -/
theorem step_inj {p : Nat} (hp : p % 2 = 1) (hp64 : p < 2 ^ 64) (k : Nat) {a b : Nat}
    (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) (h : step p k a = step p k b) : a = b := by
  apply xor_eq_zero
  apply step_eq_zero hp hp64 k (Nat.xor_lt_two_pow ha hb)
  rw [step_xor, h, Nat.xor_self]

end Checksum
