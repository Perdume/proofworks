import Checksum.Parity

/-!
# Computing `x^e mod g` fast enough for the kernel

`syn p e` takes `e` steps; the witnesses have exponents up to `1.2 * 10^10` and the order
proofs need `e ≈ 2^64`. This file gives square-and-multiply versions and proves them
equal to the definitions, so a witness is checked by evaluating `synSumFast` in the
kernel (`decide +kernel`).

* `mulmod p a b`: `a * b mod g` by shift-and-add over the bits of `b`; for `a = x^s mod g`
  it is `step p s b` (`mulmod_syn`), which is all the squaring step needs.
* `synPow p e = syn p e` for `e < 2^64` (`synPow_eq`), about `64 * log2 e` `mulx` steps.
* `checkMultiple p w D E = true` proves `MultipleAt p w D` (`multipleAt_of_check`).
-/

namespace Checksum

/-- `mulmodAux p k a b = Σ_{i<k} b_i · (a · x^i mod g)`, reading `b` from its low bit. -/
def mulmodAux (p : Nat) : Nat → Nat → Nat → Nat
  | 0, _, _ => 0
  | k + 1, a, b => (if b % 2 = 1 then a else 0) ^^^ mulmodAux p k (mulx p a) (b / 2)

/-- `a * b mod g` for remainders `a`, `b`. -/
def mulmod (p a b : Nat) : Nat := mulmodAux p 64 a b

theorem xor_halves (b : Nat) : (b % 2) ^^^ ((b / 2) <<< 1) = b := by
  apply Nat.eq_of_testBit_eq
  intro i
  rw [Nat.testBit_xor, Nat.testBit_shiftLeft]
  cases i with
  | zero =>
    simp only [Nat.testBit_zero]
    have := Nat.mod_two_eq_zero_or_one b
    rcases this with h | h <;> simp [h]
  | succ i =>
    have h1 : (b % 2).testBit (i + 1) = false := by
      apply Nat.testBit_lt_two_pow
      have h2 : 2 ≤ 2 ^ (i + 1) := by
        rw [Nat.pow_succ]; have := Nat.two_pow_pos i; omega
      exact Nat.lt_of_lt_of_le (Nat.mod_lt b (by decide)) h2
    rw [h1, Nat.testBit_div_two]
    simp

theorem mulx_of_lt {p u : Nat} (hu : u < 2 ^ 63) : mulx p u = u <<< 1 := by
  unfold mulx
  have hb : u.testBit 63 = false := Nat.testBit_lt_two_pow hu
  have hs : u <<< 1 < 2 ^ 64 := by
    rw [Nat.shiftLeft_eq]
    have : (2 : Nat) ^ 64 = 2 ^ 63 * 2 ^ 1 := by decide
    rw [this]
    exact Nat.mul_lt_mul_of_pos_right hu (by decide)
  simp [hb, Nat.mod_eq_of_lt hs]

theorem mulmodAux_syn (p : Nat) :
    ∀ k, k ≤ 64 → ∀ s b, b < 2 ^ k → mulmodAux p k (syn p s) b = step p s b
  | 0, _, s, b, hb => by
    have : b = 0 := by simpa using hb
    subst this
    simp [mulmodAux, step_zero]
  | k + 1, hk, s, b, hb => by
    have hb2 : b / 2 < 2 ^ k := by
      rw [Nat.pow_succ] at hb
      omega
    simp only [mulmodAux]
    rw [← syn_succ, mulmodAux_syn p k (by omega) (s + 1) (b / 2) hb2, step_add p s 1,
      step_one]
    have hsmall : b / 2 < 2 ^ 63 := by
      have : 2 ^ k ≤ 2 ^ 63 := Nat.pow_le_pow_right (by decide) (by omega)
      omega
    rw [mulx_of_lt hsmall]
    have hite : (if b % 2 = 1 then syn p s else 0) = step p s (b % 2) := by
      rcases Nat.mod_two_eq_zero_or_one b with h | h
      · simp [h, step_zero]
      · simp [h, syn]
    rw [hite, ← step_xor, xor_halves]

theorem mulmod_syn (p s : Nat) {b : Nat} (hb : b < 2 ^ 64) :
    mulmod p (syn p s) b = step p s b :=
  mulmodAux_syn p 64 (Nat.le_refl _) s b hb

/-- Square-and-multiply for `x^e mod g`, with fuel `f` (enough when `e < 2^f`). -/
def synPowAux (p : Nat) : Nat → Nat → Nat
  | 0, _ => 1
  | f + 1, e =>
    if e = 0 then 1 else
      let r := synPowAux p f (e / 2)
      let r2 := mulmod p r r
      if e % 2 = 1 then mulx p r2 else r2

/-- `x^e mod g`, fast; equal to `syn p e` for `e < 2^64` (`synPow_eq`). -/
def synPow (p e : Nat) : Nat := synPowAux p 64 e

theorem synPowAux_eq {p : Nat} (hp64 : p < 2 ^ 64) :
    ∀ f e, e < 2 ^ f → synPowAux p f e = syn p e
  | 0, e, he => by
    have : e = 0 := by simpa using he
    subst this; rfl
  | f + 1, e, he => by
    simp only [synPowAux]
    by_cases h0 : e = 0
    · subst h0; rfl
    · rw [ite_eq_right h0]
      have he2 : e / 2 < 2 ^ f := by
        rw [Nat.pow_succ] at he
        omega
      rw [synPowAux_eq hp64 f (e / 2) he2, mulmod_syn p (e / 2) (syn_lt hp64 _), ← syn_add]
      rcases Nat.mod_two_eq_zero_or_one e with h | h
      · rw [ite_eq_right (by omega)]
        congr 1
        omega
      · rw [ite_eq_left h, ← syn_succ]
        congr 1
        omega

theorem synPow_eq {p e : Nat} (hp64 : p < 2 ^ 64) (he : e < 2 ^ 64) : synPow p e = syn p e :=
  synPowAux_eq hp64 64 e he

/-- `synSum` with `synPow`. -/
def synSumFast (p : Nat) : List Nat → Nat
  | [] => 0
  | e :: E => synPow p e ^^^ synSumFast p E

theorem synSumFast_eq {p : Nat} (hp64 : p < 2 ^ 64) :
    ∀ E : List Nat, (∀ e ∈ E, e < 2 ^ 64) → synSumFast p E = synSum p E
  | [], _ => rfl
  | e :: E, h => by
    simp only [synSumFast, synSum]
    rw [synPow_eq hp64 (h e List.mem_cons_self),
      synSumFast_eq hp64 E (fun x hx => h x (List.mem_cons_of_mem e hx))]

instance (E : List Nat) : Decidable (Pattern E) :=
  inferInstanceAs (Decidable (E ≠ [] ∧ E.Pairwise (· < ·)))

/-- Everything `MultipleAt p w D` asks of the explicit pattern `E`, as one computation. -/
def checkMultiple (p w D : Nat) (E : List Nat) : Bool :=
  decide (p < 2 ^ 64) && decide (Pattern E) && decide (E.head? = some 0) &&
    decide (E.length = w) && decide (D ∈ E) && decide (∀ e ∈ E, e ≤ D) &&
    decide (D < 2 ^ 64) && synSumFast p E == 0

theorem multipleAt_of_check {p w D : Nat} (E : List Nat) (h : checkMultiple p w D E = true) :
    MultipleAt p w D := by
  simp only [checkMultiple, Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq] at h
  obtain ⟨⟨⟨⟨⟨⟨⟨hp, hpat⟩, h0⟩, hl⟩, hD⟩, hle⟩, hD64⟩, hs⟩ := h
  refine ⟨E, hpat, h0, hl, ?_, hD, hle⟩
  rw [← synSumFast_eq hp E (fun e he => Nat.lt_of_le_of_lt (hle e he) hD64)]
  exact hs

end Checksum
