import Checksum.Fast
import Checksum.Gf
import Checksum.Primes

/-!
# ECMA-182: weights 4 and 6, without a search

Koopman's table stops at "HD = 7, 8: ≥ 32,768" for ECMA-182; the exact entry is 65,470,
and it follows from the factors of `g`, so this file proves it outright (the searches
agree), and so is the HD 5 and 6 entry, 126,701. `g = (x+1)^2 · m₁ · m₃ · m₅ · p₁₇` with
`m₁ = x^15 + x + 1` primitive, `α` a root of `m₁` (order `n = 32767`, `Gf.lean`), `α^3`,
`α^5` roots of `m₃`, `m₅`, and `p₁₇` of degree 17.

1. **Evaluation** (`ev`). A 64-bit remainder can be evaluated at any root `γ` of `g`, in
   any ring where multiplication by `γ` is XOR-linear; evaluation turns `synSum p E = 0`
   into `Σ_{e ∈ E} γ^e = 0` (`ev_synSum`). Kernel computations check that `α`, `α^3`,
   `α^5` are roots (`ev_alpha`), and that `1 + ε` is a root in `GF(2)[ε]/ε²`
   (`ev_dual`), which says `(x+1)^2 | g` and gives `Σ_{e ∈ E} e ≡ 0 (mod 2)`.
2. **BCH algebra** in `GF(2^15)` (`four`, `six`). With `x_i = α^(e_i)`, the power sums
   `S_j = Σ x_i^j` vanish for `j = 1, 3, 5`. Four elements with `S_1 = S_3 = 0`, and six
   with `S_1 = S_3 = S_5 = 0`, fall into equal pairs. For six, the two triples
   `x_1, x_2, x_3` and `x_4, x_5, x_6` have equal `S_1, S_3, S_5`; if the first has no
   repeat, Newton's identities in characteristic 2 give the same elementary symmetric
   functions, the same cubic `(z + x_1)(z + x_2)(z + x_3)`, hence the same roots. The
   polynomial identities are checked by `grind`'s ring normalizer.
3. **Exponents.** `α^a = α^b` with `a < b < 2n` forces `b = a + n`. Weight 6: three pairs
   `(r, r + n)` sum to an odd number, contradicting step 1, so `L_6 ≥ 2n = 65,534`.
4. **Weight 4, up to `126,765`** (`ecma_w4`). Below `4n` paired positions are `kn` apart,
   `k ≤ 3`, so a pattern is `{0, kn, b, b + jn}` with `k + j` even (step 1). Modulo the
   last factor `p₁₇`, where `x` has the prime order `2^17 - 1`, it reads
   `x^b (1 + x^{jn}) = 1 + x^{kn}`, and that fixes `b` modulo `2^17 - 1`: one kernel
   computation per `(k, j)`. The only solution below the bound is the witness
   `{0, n, 28464, 28464 + 3n}`, of degree exactly `126,765`. With the witnesses this
   proves `L_4 = 126,765` and `L_6 = 65,534`, so HD 5 to 8 need no search.
-/

namespace Checksum

/-! ## Evaluating a remainder at a root of `g` -/

/-- `ev m k a = Σ_{i<k} a_i γ^i`, Horner from the low bit, where `m` is multiplication by
`γ` on the representation of the target ring (addition is XOR there). -/
def ev (m : Nat → Nat) : Nat → Nat → Nat
  | 0, _ => 0
  | k + 1, a => (a % 2) ^^^ m (ev m k (a / 2))

/-- `γ^k`. -/
def pw (m : Nat → Nat) : Nat → Nat
  | 0 => 1
  | k + 1 => m (pw m k)

/-- The XOR of `f e` over a list. -/
def xs (f : Nat → Nat) : List Nat → Nat
  | [] => 0
  | e :: E => f e ^^^ xs f E

section
variable {m : Nat → Nat} (hm : ∀ a b, m (a ^^^ b) = m a ^^^ m b) (hm0 : m 0 = 0)
include hm hm0

omit hm in
theorem ev_zero : ∀ k, ev m k 0 = 0
  | 0 => rfl
  | k + 1 => by
    show 0 % 2 ^^^ m (ev m k (0 / 2)) = 0
    rw [Nat.zero_div, ev_zero k, hm0]
    rfl

omit hm0 in
theorem ev_xor : ∀ k a b, ev m k (a ^^^ b) = ev m k a ^^^ ev m k b
  | 0, _, _ => by simp [ev]
  | k + 1, a, b => by
    simp only [ev]
    have h2 : (a ^^^ b) % 2 = a % 2 ^^^ b % 2 := by
      have := @Nat.xor_mod_two_pow a b 1
      simpa using this
    rw [Nat.xor_div_two, ev_xor k, hm, h2]
    ac_rfl

theorem ev_top : ∀ k u, ev m (k + 1) u = ev m k u ^^^ (if u.testBit k then pw m k else 0)
  | 0, u => by
    have h : (if u.testBit 0 then pw m 0 else 0) = u % 2 := by
      rw [Nat.testBit_zero]
      rcases Nat.mod_two_eq_zero_or_one u with h | h <;> simp [h, pw]
    rw [h]
    show u % 2 ^^^ m 0 = 0 ^^^ u % 2
    simp only [hm0, Nat.xor_zero, Nat.zero_xor]
  | k + 1, u => by
    rw [ev, ev_top k (u / 2), hm, Nat.testBit_div_two, ev]
    have : m (if u.testBit (k + 1) then pw m k else 0)
        = (if u.testBit (k + 1) then pw m (k + 1) else 0) := by
      split
      · rfl
      · exact hm0
    rw [this, Nat.xor_assoc]

omit hm hm0 in
theorem ev_mod : ∀ k u, ev m k (u % 2 ^ k) = ev m k u
  | 0, _ => rfl
  | k + 1, u => by
    simp only [ev]
    have h1 : u % 2 ^ (k + 1) % 2 = u % 2 := by
      have := Nat.mod_mod_of_dvd u (Nat.pow_dvd_pow 2 (show 1 ≤ k + 1 by omega))
      simpa using this
    have h2 : u % 2 ^ (k + 1) / 2 = (u / 2) % 2 ^ k := by
      apply Nat.eq_of_testBit_eq
      intro i
      simp only [Nat.testBit_div_two, Nat.testBit_mod_two_pow]
      simp
    rw [h1, h2, ev_mod k (u / 2)]

/-- Multiplying by `x` modulo `g` becomes multiplying by `γ` when `g(γ) = 0`, i.e.
`ev p = γ^64`. -/
theorem ev_mulx {p : Nat} (hp : ev m 64 p = pw m 64) (u : Nat) :
    ev m 64 (mulx p u) = m (ev m 64 u) := by
  unfold mulx
  rw [ev_xor hm]
  have hA : ev m 64 ((u <<< 1) % 2 ^ 64) = m (ev m 63 u) := by
    rw [ev]
    have h1 : (u <<< 1) % 2 ^ 64 % 2 = 0 := by
      rw [Nat.mod_mod_of_dvd _ (by decide : 2 ∣ 2 ^ 64), Nat.shiftLeft_eq]
      simp
    have h2 : (u <<< 1) % 2 ^ 64 / 2 = u % 2 ^ 63 := by
      apply Nat.eq_of_testBit_eq
      intro i
      simp only [Nat.testBit_div_two, Nat.testBit_mod_two_pow, Nat.testBit_shiftLeft]
      by_cases hi : i < 63
      · simp [hi, show i + 1 < 64 by omega]
      · simp [hi, show ¬ i + 1 < 64 by omega]
    rw [h1, h2, ev_mod, Nat.zero_xor]
  have hB : ev m 64 (if u.testBit 63 then p else 0)
      = (if u.testBit 63 then pw m 64 else 0) := by
    split
    · exact hp
    · exact ev_zero hm0 64
  rw [hA, hB, ev_top hm hm0 63 u, hm]
  congr 1
  split
  · rfl
  · exact hm0.symm

theorem ev_syn {p : Nat} (hp : ev m 64 p = pw m 64) : ∀ e, ev m 64 (syn p e) = pw m e
  | 0 => by
    rw [syn_zero]
    show (1 % 2) ^^^ m (ev m 63 (1 / 2)) = 1
    simp [ev_zero hm0, hm0]
  | e + 1 => by rw [syn_succ, ev_mulx hm hm0 hp, ev_syn hp e]; rfl

/-- `synSum p E = 0` evaluated at `γ`: `Σ_{e ∈ E} γ^e`. -/
theorem ev_synSum {p : Nat} (hp : ev m 64 p = pw m 64) :
    ∀ E : List Nat, ev m 64 (synSum p E) = xs (pw m) E
  | [] => ev_zero hm0 64
  | e :: E => by rw [synSum, ev_xor hm, ev_syn hm hm0 hp, ev_synSum hp E]; rfl

end

/-! ## The two rings: `GF(2^15)` at `α^j`, and `GF(2)[ε]/ε²` at `1 + ε` -/

theorem pw_mxs (j : Nat) : ∀ e, pw (Gf.mxs j) e = Gf.X (e * j)
  | 0 => by rw [Nat.zero_mul]; rfl
  | e + 1 => by
    rw [pw, pw_mxs j e, ← Gf.X_add, Nat.succ_mul, Nat.add_comm]

/-- Multiplication by `1 + ε` on `a₀ + a₁ε`, stored as `a₀ + 2a₁`. -/
def dmul (v : Nat) : Nat := v ^^^ ((v % 2) <<< 1)

theorem dmul_xor (a b : Nat) : dmul (a ^^^ b) = dmul a ^^^ dmul b := by
  unfold dmul
  have h2 : (a ^^^ b) % 2 = a % 2 ^^^ b % 2 := by
    have := @Nat.xor_mod_two_pow a b 1
    simpa using this
  rw [h2, Nat.shiftLeft_xor_distrib]
  ac_rfl

theorem dmul_zero : dmul 0 = 0 := rfl

theorem pw_dmul : ∀ e, pw dmul e = if e % 2 = 0 then 1 else 3
  | 0 => rfl
  | e + 1 => by
    rw [pw, pw_dmul e]
    split <;> split <;> first | (exfalso; omega) | decide

/-- The weighted parity: bit 1 of `Σ (1 + ε)^e` is the parity of `Σ e`. -/
theorem xs_dmul_testBit : ∀ E : List Nat, (xs (pw dmul) E).testBit 1 = decide (E.sum % 2 = 1)
  | [] => rfl
  | e :: E => by
    rw [xs, Nat.testBit_xor, xs_dmul_testBit E, pw_dmul, List.sum_cons]
    have key : (if e % 2 = 0 then 1 else 3 : Nat).testBit 1 = decide (e % 2 = 1) := by
      split
      · rename_i h; rw [show (1 : Nat).testBit 1 = false by decide]; simp; omega
      · rename_i h; rw [show (3 : Nat).testBit 1 = true by decide]; simp; omega
    rw [key]
    rcases Nat.mod_two_eq_zero_or_one e with h | h <;>
      rcases Nat.mod_two_eq_zero_or_one E.sum with h' | h' <;>
      simp [h, h', Nat.add_mod]

/-! ## Algebra in `GF(2^15)` -/

namespace Gf.F

theorem pow_one (a : F) : a ^ 1 = a := by grind

theorem idD (a b c : F) :
    (a + b) * (b + c) * (c + a) = (a + b + c) ^ 3 + (a ^ 3 + b ^ 3 + c ^ 3) := by grind

theorem idS2 (a b c : F) : (a * b + b * c + c * a) * ((a + b) * (b + c) * (c + a))
    = (a ^ 5 + b ^ 5 + c ^ 5) + (a + b + c) ^ 2 * (a ^ 3 + b ^ 3 + c ^ 3) := by grind

theorem idS3 (a b c : F) : a * b * c
    = (a ^ 3 + b ^ 3 + c ^ 3) + (a + b + c) ^ 3 + (a + b + c) * (a * b + b * c + c * a) := by
  grind

theorem idL (a b c z : F) : (z + a) * (z + b) * (z + c)
    = z ^ 3 + (a + b + c) * z ^ 2 + (a * b + b * c + c * a) * z + a * b * c := by grind

theorem eq_or_of_mul3 {a b c : F} (h : a * b * c = 0) : a = 0 ∨ b = 0 ∨ c = 0 := by
  rcases mul_eq_zero h with h | h
  · rcases mul_eq_zero h with h | h
    · exact Or.inl h
    · exact Or.inr (Or.inl h)
  · exact Or.inr (Or.inr h)

/-- Three elements whose pairwise sums multiply to `0` have a repeat. -/
theorem repeat3 {a b c : F} (h : (a + b) * (b + c) * (c + a) = 0) :
    a = b ∨ b = c ∨ a = c := by
  rcases eq_or_of_mul3 h with h | h | h
  · exact Or.inl (eq_of_add_eq_zero h)
  · exact Or.inr (Or.inl (eq_of_add_eq_zero h))
  · exact Or.inr (Or.inr (eq_of_add_eq_zero h).symm)

/-- A root of `(z + a)(z + b)(z + c)` is one of `a, b, c`. -/
theorem root3 {a b c z : F} (h : (z + a) * (z + b) * (z + c) = 0) : z = a ∨ z = b ∨ z = c := by
  rcases eq_or_of_mul3 h with h | h | h
  · exact Or.inl (eq_of_add_eq_zero h)
  · exact Or.inr (Or.inl (eq_of_add_eq_zero h))
  · exact Or.inr (Or.inr (eq_of_add_eq_zero h))

/-- Four elements with `S₁ = S₃ = 0` fall into two equal pairs. -/
theorem four {x1 x2 x3 x4 : F} (h1 : x1 + x2 + x3 + x4 = 0)
    (h3 : x1 ^ 3 + x2 ^ 3 + x3 ^ 3 + x4 ^ 3 = 0) :
    (x1 = x2 ∧ x3 = x4) ∨ (x2 = x3 ∧ x1 = x4) ∨ (x1 = x3 ∧ x2 = x4) := by
  have e4 : x4 = x1 + x2 + x3 := by grind
  subst e4
  have hD : (x1 + x2) * (x2 + x3) * (x3 + x1) = 0 := by rw [idD]; grind
  rcases repeat3 hD with h | h | h
  · exact Or.inl ⟨h, by grind⟩
  · exact Or.inr (Or.inl ⟨h, by grind⟩)
  · exact Or.inr (Or.inr ⟨h, by grind⟩)

/-- Six elements with `S₁ = S₃ = S₅ = 0` fall into three equal pairs: either each of
`x1, x2, x3` equals one of `x4, x5, x6`, or each triple has a repeat and the remaining
two elements are equal. -/
theorem six {x1 x2 x3 x4 x5 x6 : F} (h1 : x1 + x2 + x3 + x4 + x5 + x6 = 0)
    (h3 : x1 ^ 3 + x2 ^ 3 + x3 ^ 3 + x4 ^ 3 + x5 ^ 3 + x6 ^ 3 = 0)
    (h5 : x1 ^ 5 + x2 ^ 5 + x3 ^ 5 + x4 ^ 5 + x5 ^ 5 + x6 ^ 5 = 0) :
    ((x1 = x4 ∨ x1 = x5 ∨ x1 = x6) ∧ (x2 = x4 ∨ x2 = x5 ∨ x2 = x6) ∧
        (x3 = x4 ∨ x3 = x5 ∨ x3 = x6)) ∨
      ((x1 = x2 ∧ x4 = x5 ∧ x3 = x6) ∨ (x1 = x2 ∧ x5 = x6 ∧ x3 = x4) ∨
        (x1 = x2 ∧ x4 = x6 ∧ x3 = x5) ∨ (x2 = x3 ∧ x4 = x5 ∧ x1 = x6) ∨
        (x2 = x3 ∧ x5 = x6 ∧ x1 = x4) ∨ (x2 = x3 ∧ x4 = x6 ∧ x1 = x5) ∨
        (x1 = x3 ∧ x4 = x5 ∧ x2 = x6) ∨ (x1 = x3 ∧ x5 = x6 ∧ x2 = x4) ∨
        (x1 = x3 ∧ x4 = x6 ∧ x2 = x5)) := by
  have e1 : x1 + x2 + x3 = x4 + x5 + x6 := by grind
  have e3 : x1 ^ 3 + x2 ^ 3 + x3 ^ 3 = x4 ^ 3 + x5 ^ 3 + x6 ^ 3 := by grind
  have e5 : x1 ^ 5 + x2 ^ 5 + x3 ^ 5 = x4 ^ 5 + x5 ^ 5 + x6 ^ 5 := by grind
  have eD : (x1 + x2) * (x2 + x3) * (x3 + x1) = (x4 + x5) * (x5 + x6) * (x6 + x4) := by
    rw [idD, idD x4, e1, e3]
  by_cases hD : (x1 + x2) * (x2 + x3) * (x3 + x1) = 0
  · right
    have hD' : (x4 + x5) * (x5 + x6) * (x6 + x4) = 0 := eD ▸ hD
    rcases repeat3 hD with ha | ha | ha <;> rcases repeat3 hD' with hb | hb | hb
    · exact Or.inl ⟨ha, hb, by grind⟩
    · exact Or.inr (Or.inl ⟨ha, hb, by grind⟩)
    · exact Or.inr (Or.inr (Or.inl ⟨ha, hb, by grind⟩))
    · exact Or.inr (Or.inr (Or.inr (Or.inl ⟨ha, hb, by grind⟩)))
    · exact Or.inr (Or.inr (Or.inr (Or.inr (Or.inl ⟨ha, hb, by grind⟩))))
    · exact Or.inr (Or.inr (Or.inr (Or.inr (Or.inr (Or.inl ⟨ha, hb, by grind⟩)))))
    · exact Or.inr (Or.inr (Or.inr (Or.inr (Or.inr (Or.inr (Or.inl ⟨ha, hb, by grind⟩))))))
    · exact Or.inr (Or.inr (Or.inr (Or.inr (Or.inr (Or.inr (Or.inr
        (Or.inl ⟨ha, hb, by grind⟩)))))))
    · exact Or.inr (Or.inr (Or.inr (Or.inr (Or.inr (Or.inr (Or.inr
        (Or.inr ⟨ha, hb, by grind⟩)))))))
  · left
    -- equal `S₁, S₃, S₅` and `D ≠ 0` give equal elementary symmetric functions
    have k := idS2 x1 x2 x3
    rw [e1, e3, e5, ← idS2 x4 x5 x6, ← eD] at k
    have hs2 : x1 * x2 + x2 * x3 + x3 * x1 = x4 * x5 + x5 * x6 + x6 * x4 := by
      have h0 : ((x1 + x2) * (x2 + x3) * (x3 + x1)) *
          ((x1 * x2 + x2 * x3 + x3 * x1) + (x4 * x5 + x5 * x6 + x6 * x4)) = 0 := by grind
      rcases mul_eq_zero h0 with h | h
      · exact absurd h hD
      · exact eq_of_add_eq_zero h
    have hs3 : x1 * x2 * x3 = x4 * x5 * x6 := by
      rw [idS3, idS3 x4 x5 x6, e1, e3, hs2]
    have hL : ∀ z, (z + x1) * (z + x2) * (z + x3) = (z + x4) * (z + x5) * (z + x6) := by
      intro z
      rw [idL, idL x4 x5 x6, e1, hs2, hs3]
    have r1 := hL x1
    have r2 := hL x2
    have r3 := hL x3
    have z1 : (x1 + x1) * (x1 + x2) * (x1 + x3) = 0 := by grind
    have z2 : (x2 + x1) * (x2 + x2) * (x2 + x3) = 0 := by grind
    have z3 : (x3 + x1) * (x3 + x2) * (x3 + x3) = 0 := by grind
    exact ⟨root3 (r1 ▸ z1), root3 (r2 ▸ z2), root3 (r3 ▸ z3)⟩

end Gf.F

/-! ## ECMA-182 -/

namespace Bch

/-- ECMA-182's `p` (the number `Checksum.Ecma.p`). -/
def ecma : Nat := 0x42f0e1eba9ea3693

theorem ecma_lt : ecma < 2 ^ 64 := by decide

/-- `α`, `α^3`, `α^5` are roots of `g` (kernel computations in `GF(2^15)`). -/
theorem ev_alpha1 : ev (Gf.mxs 1) 64 ecma = pw (Gf.mxs 1) 64 := by decide +kernel
theorem ev_alpha3 : ev (Gf.mxs 3) 64 ecma = pw (Gf.mxs 3) 64 := by decide +kernel
theorem ev_alpha5 : ev (Gf.mxs 5) 64 ecma = pw (Gf.mxs 5) 64 := by decide +kernel

/-- `1 + ε` is a root of `g` in `GF(2)[ε]/ε²`: `(x + 1)^2` divides `g`. -/
theorem ev_dual : ev dmul 64 ecma = pw dmul 64 := by decide +kernel

/-- An undetected pattern has an even sum of positions. -/
theorem sum_even {E : List Nat} (hs : synSum ecma E = 0) : E.sum % 2 = 0 := by
  have h := ev_synSum dmul_xor dmul_zero ev_dual E
  rw [hs, ev_zero dmul_zero] at h
  have := xs_dmul_testBit E
  rw [← h] at this
  simp at this
  omega

/-- An undetected pattern, evaluated at `α^j`: `Σ_{e ∈ E} α^(e·j) = 0`. -/
theorem sum_alpha {j : Nat} (hj : ev (Gf.mxs j) 64 ecma = pw (Gf.mxs j) 64) {E : List Nat}
    (hs : synSum ecma E = 0) : xs (fun e => Gf.X (e * j)) E = 0 := by
  have h := ev_synSum (Gf.mxs_xor j) (Gf.mxs_zero j) hj E
  rw [hs, ev_zero (Gf.mxs_zero j)] at h
  have hf : pw (Gf.mxs j) = fun e => Gf.X (e * j) := funext (pw_mxs j)
  rw [hf] at h
  exact h.symm

open Gf.F in
theorem sum4 {j e1 e2 e3 e4 : Nat}
    (h : xs (fun e => Gf.X (e * j)) [e1, e2, e3, e4] = 0) :
    A e1 ^ j + A e2 ^ j + A e3 ^ j + A e4 ^ j = 0 := by
  apply ext
  simp only [xs, Nat.xor_zero] at h
  simp only [val_add, A_pow, A_val, val_zero, Nat.xor_assoc]
  exact h

open Gf.F in
theorem sum6 {j e1 e2 e3 e4 e5 e6 : Nat}
    (h : xs (fun e => Gf.X (e * j)) [e1, e2, e3, e4, e5, e6] = 0) :
    A e1 ^ j + A e2 ^ j + A e3 ^ j + A e4 ^ j + A e5 ^ j + A e6 ^ j = 0 := by
  apply ext
  simp only [xs, Nat.xor_zero] at h
  simp only [val_add, A_pow, A_val, val_zero, Nat.xor_assoc]
  exact h

theorem ordered4 {e1 e2 e3 e4 : Nat} (h : [e1, e2, e3, e4].Pairwise (· < ·)) :
    e1 < e2 ∧ e2 < e3 ∧ e3 < e4 := by
  simp only [List.pairwise_cons, List.mem_cons, forall_eq_or_imp, List.not_mem_nil,
    List.Pairwise.nil] at h
  omega

theorem ordered6 {e1 e2 e3 e4 e5 e6 : Nat} (h : [e1, e2, e3, e4, e5, e6].Pairwise (· < ·)) :
    e1 < e2 ∧ e2 < e3 ∧ e3 < e4 ∧ e4 < e5 ∧ e5 < e6 := by
  simp only [List.pairwise_cons, List.mem_cons, forall_eq_or_imp, List.not_mem_nil,
    List.Pairwise.nil] at h
  omega

theorem A_eq {a b : Nat} : Gf.F.A a = Gf.F.A b ↔ a % 32767 = b % 32767 := Gf.F.A_eq_iff a b

/-- Two positions below `2n` with the same power of `α` are `n` apart. -/
theorem A_pair {a b : Nat} (h : Gf.F.A a = Gf.F.A b) (hab : a < b) (hb : b < 65534) :
    b = a + 32767 := by
  rw [A_eq] at h
  omega

/-! ## Weight 4 below `126,765`: the factor `p₁₇`

Below `4n` the pairs that `Gf.F.four` finds are `kn` apart, `k = 1, 2, 3`, so a weight-4
pattern is `{0, kn, b, b + jn}`. Its parity (`sum_even`) makes `k + j` even. The rest of
`g` is `p₁₇`, of degree 17, modulo which `x` has the prime order `N = 131,071`; there the
pattern reads `x^b (1 + x^{jn}) = 1 + x^{kn}`, which fixes `b` modulo `N` (`solve`). For
`k = j` that is `b = 0`; for `k = 1, j = 3` it is `b = 28,464`, the witness of degree
`126,765`; for `k = 3, j = 1` it is `b = 102,607`, of degree `135,374`. -/

/-- Multiplication by `x` modulo `p₁₇ = x^17 + 0x5f39`, ECMA-182's factor of degree 17. -/
def m17 (u : Nat) : Nat := ((u <<< 1) % 2 ^ 17) ^^^ (if u.testBit 16 then 0x5f39 else 0)

theorem m17_lt (u : Nat) : m17 u < 2 ^ 17 := by
  unfold m17
  apply Nat.xor_lt_two_pow (Nat.mod_lt _ (by decide))
  split
  · decide
  · decide

theorem m17_xor (a b : Nat) : m17 (a ^^^ b) = m17 a ^^^ m17 b := by
  have hs : ((a ^^^ b) <<< 1) % 2 ^ 17 = ((a <<< 1) % 2 ^ 17) ^^^ ((b <<< 1) % 2 ^ 17) := by
    rw [Nat.shiftLeft_xor_distrib, Nat.xor_mod_two_pow]
  have hi : (if (a ^^^ b).testBit 16 then 0x5f39 else 0)
      = (if a.testBit 16 then 0x5f39 else 0) ^^^ (if b.testBit 16 then 0x5f39 else 0) := by
    rw [Nat.testBit_xor]
    cases a.testBit 16 <;> cases b.testBit 16 <;> decide
  unfold m17
  rw [hs, hi]
  generalize (a <<< 1) % 2 ^ 17 = A
  generalize (b <<< 1) % 2 ^ 17 = B
  generalize (if a.testBit 16 = true then 0x5f39 else 0) = P
  generalize (if b.testBit 16 = true then 0x5f39 else 0) = Q
  rw [Nat.xor_assoc, Nat.xor_assoc, ← Nat.xor_assoc B P Q, Nat.xor_comm B P,
    Nat.xor_assoc P B Q]

theorem m17_zero : m17 0 = 0 := by decide

theorem m17_eq_zero {u : Nat} (hu : u < 2 ^ 17) (h : m17 u = 0) : u = 0 := by
  unfold m17 at h
  cases h16 : u.testBit 16
  · simp only [h16, Bool.false_eq_true, ite_false, Nat.xor_zero] at h
    apply Nat.eq_of_testBit_eq
    intro i
    simp only [Nat.zero_testBit]
    by_cases hi : i < 16
    · have := congrArg (fun v => v.testBit (i + 1)) h
      simp only [Nat.testBit_mod_two_pow, Nat.testBit_shiftLeft, Nat.zero_testBit] at this
      have h1 : i + 1 < 17 := by omega
      have h2 : i + 1 ≥ 1 := by omega
      simp only [h1, h2, decide_true, Bool.true_and, Nat.add_sub_cancel] at this
      exact this
    · by_cases hi16 : i = 16
      · subst hi16; exact h16
      · apply Nat.testBit_lt_two_pow
        exact Nat.lt_of_lt_of_le hu (Nat.pow_le_pow_right (by decide) (by omega))
  · simp only [h16, ite_true] at h
    have := congrArg (fun v => v.testBit 0) h
    simp only [Nat.testBit_xor, Nat.testBit_mod_two_pow, Nat.testBit_shiftLeft,
      Nat.zero_testBit] at this
    simp at this

/-- `x^k · u` modulo `p₁₇`. -/
def it : Nat → Nat → Nat
  | 0, u => u
  | k + 1, u => m17 (it k u)

theorem it_lt {u : Nat} (hu : u < 2 ^ 17) : ∀ k, it k u < 2 ^ 17
  | 0 => hu
  | _ + 1 => m17_lt _

theorem it_xor (a b : Nat) : ∀ k, it k (a ^^^ b) = it k a ^^^ it k b
  | 0 => rfl
  | k + 1 => by rw [it, it_xor a b k, m17_xor]; rfl

theorem it_add (u : Nat) : ∀ a b, it (a + b) u = it a (it b u)
  | 0, b => by rw [Nat.zero_add]; rfl
  | a + 1, b => by rw [Nat.add_right_comm, it, it_add u a b]; rfl

theorem it_eq_zero : ∀ k {u}, u < 2 ^ 17 → it k u = 0 → u = 0
  | 0, _, _, h => h
  | k + 1, _, hu, h => it_eq_zero k hu (m17_eq_zero (it_lt hu k) h)

theorem xor_eq_zero {a b : Nat} (h : a ^^^ b = 0) : a = b := by
  have := congrArg (· ^^^ b) h
  simpa [Nat.xor_assoc] using this

theorem it_inj {k u v : Nat} (hu : u < 2 ^ 17) (hv : v < 2 ^ 17) (h : it k u = it k v) :
    u = v :=
  xor_eq_zero (it_eq_zero k (Nat.xor_lt_two_pow hu hv) (by rw [it_xor, h, Nat.xor_self]))

theorem pw_it : ∀ k, pw m17 k = it k 1
  | 0 => rfl
  | k + 1 => by rw [pw, pw_it k]; rfl

theorem pw17_add (a b : Nat) : pw m17 (a + b) = it a (pw m17 b) := by
  rw [pw_it, pw_it, it_add]

theorem pw17_lt (e : Nat) : pw m17 e < 2 ^ 17 := by
  rw [pw_it]
  exact it_lt (by decide) e

/-- `p₁₇` divides `g`: `g(β) = 0` for a root `β` of `p₁₇`. -/
theorem ev17 : ev m17 64 ecma = pw m17 64 := by decide +kernel

/-- `x^e mod p₁₇` from `x^e mod g`, computed by square-and-multiply. -/
theorem pw17_fast {e : Nat} (he : e < 2 ^ 64) : pw m17 e = ev m17 64 (synPow ecma e) := by
  rw [synPow_eq ecma_lt he, ev_syn m17_xor m17_zero ev17]

/-- `x^N = 1` modulo `p₁₇`, `N = 2^17 - 1 = 131,071`. -/
theorem pw17_N : pw m17 131071 = 1 := by
  rw [pw17_fast (e := 131071) (by decide)]
  decide +kernel

theorem it_N_pw (e : Nat) : it 131071 (pw m17 e) = pw m17 e := by
  rw [← pw17_add, Nat.add_comm, pw17_add, pw17_N, ← pw_it]

/-- The orbit of `w` under multiplication by `x`: its periods are closed under `gcd`. -/
theorem it_mul_fix {d w : Nat} (h : it d w = w) : ∀ q, it (d * q) w = w
  | 0 => by rw [Nat.mul_zero]; rfl
  | q + 1 => by rw [Nat.mul_succ, it_add, h, it_mul_fix h q]

theorem it_mod_fix {a b w : Nat} (ha : it a w = w) (hb : it b w = w) : it (a % b) w = w := by
  have h := it_add w (a % b) (b * (a / b))
  rw [Nat.mod_add_div, it_mul_fix hb] at h
  rw [← h, ha]

theorem it_gcd_fix {w : Nat} : ∀ a b, it a w = w → it b w = w → it (Nat.gcd a b) w = w := by
  intro a b
  induction a, b using Nat.gcd.induction with
  | H0 n => intro _ hn; rw [Nat.gcd_zero_left]; exact hn
  | H1 m n _ ih =>
    intro hm hn
    rw [Nat.gcd_rec]
    exact ih (it_mod_fix hn hm) hm

/-- `N` is prime, so a `w` that `x` moves has no period below `N`. -/
theorem fix_lt {w d : Nat} (hN : it 131071 w = w) (h1 : m17 w ≠ w) (h : it d w = w)
    (hd0 : 0 < d) (hd : d < 131071) : False := by
  have hc : Nat.gcd d 131071 = 1 :=
    coprime_of_not_dvd isPrime_131071 fun h' => absurd (Nat.le_of_dvd hd0 h') (by omega)
  have := it_gcd_fix d 131071 h hN
  rw [hc] at this
  exact h1 this

/-- Below `N`, `x^b · w` determines `b`. -/
theorem it_unique {w b r : Nat} (hw : w < 2 ^ 17) (hN : it 131071 w = w) (h1 : m17 w ≠ w)
    (hb : b < 131071) (hr : r < 131071) (h : it b w = it r w) : b = r := by
  rcases Nat.lt_trichotomy b r with hlt | heq | hgt
  · have e : it b (it (r - b) w) = it b w := by rw [← it_add, Nat.add_sub_of_le (Nat.le_of_lt hlt), h]
    exact absurd (fix_lt hN h1 (it_inj (it_lt hw _) hw e) (by omega) (by omega)) id
  · exact heq
  · have e : it r (it (b - r) w) = it r w := by rw [← it_add, Nat.add_sub_of_le (Nat.le_of_lt hgt), h]
    exact absurd (fix_lt hN h1 (it_inj (it_lt hw _) hw e) (by omega) (by omega)) id

/-- `1 + x^{jn}` modulo `p₁₇`. -/
def w17 (j : Nat) : Nat := 1 ^^^ pw m17 (j * 32767)

theorem w17_lt (j : Nat) : w17 j < 2 ^ 17 := Nat.xor_lt_two_pow (by decide) (pw17_lt _)

theorem it_w17 (j b : Nat) : it b (w17 j) = pw m17 b ^^^ pw m17 (b + j * 32767) := by
  rw [w17, it_xor, ← pw_it, ← pw17_add]

theorem it_N_w17 (j : Nat) : it 131071 (w17 j) = w17 j := by
  rw [w17, it_xor, it_N_pw, ← pw_it, pw17_N]

/-- `x^b (1 + x^{jn}) = 1 + x^{kn}` modulo `p₁₇` has no solution below `N` but `r`. -/
theorem solve {j k r b : Nat} (h1 : m17 (w17 j) ≠ w17 j)
    (hr : pw m17 r ^^^ pw m17 (r + j * 32767) = 1 ^^^ pw m17 (k * 32767))
    (hrN : r < 131071) (hbN : b < 131071)
    (hb : pw m17 b ^^^ pw m17 (b + j * 32767) = 1 ^^^ pw m17 (k * 32767)) : b = r := by
  apply it_unique (w17_lt j) (it_N_w17 j) h1 hbN hrN
  rw [it_w17, it_w17, hb, hr]

theorem moves1 : m17 (w17 1) ≠ w17 1 := by
  rw [w17, pw17_fast (e := 1 * 32767) (by decide)]
  decide +kernel

theorem moves2 : m17 (w17 2) ≠ w17 2 := by
  rw [w17, pw17_fast (e := 2 * 32767) (by decide)]
  decide +kernel

theorem moves3 : m17 (w17 3) ≠ w17 3 := by
  rw [w17, pw17_fast (e := 3 * 32767) (by decide)]
  decide +kernel

/-- `k = 1, j = 3`: `b = 28,464` (the witness `{0, n, 28464, 28464 + 3n}`). -/
theorem sol13 : pw m17 28464 ^^^ pw m17 (28464 + 3 * 32767) = 1 ^^^ pw m17 (1 * 32767) := by
  rw [pw17_fast (e := 28464) (by decide), pw17_fast (e := 28464 + 3 * 32767) (by decide),
    pw17_fast (e := 1 * 32767) (by decide)]
  decide +kernel

/-- `k = 3, j = 1`: `b = 102,607`. -/
theorem sol31 : pw m17 102607 ^^^ pw m17 (102607 + 1 * 32767) = 1 ^^^ pw m17 (3 * 32767) := by
  rw [pw17_fast (e := 102607) (by decide), pw17_fast (e := 102607 + 1 * 32767) (by decide),
    pw17_fast (e := 3 * 32767) (by decide)]
  decide +kernel

theorem triv (j : Nat) : pw m17 0 ^^^ pw m17 (0 + j * 32767) = 1 ^^^ pw m17 (j * 32767) := by
  rw [Nat.zero_add]
  rfl

/-- No pattern `{0, kn, b, b + jn}` below degree `126,765`. -/
theorem p17_case {k j b : Nat} (hk : k = 1 ∨ k = 2 ∨ k = 3) (hj : j = 1 ∨ j = 2 ∨ j = 3)
    (hpar : (k * 32767 + 2 * b + j * 32767) % 2 = 0) (hb1 : 1 ≤ b) (hbd : b + j * 32767 < 126765)
    (hs : pw m17 b ^^^ pw m17 (b + j * 32767) = 1 ^^^ pw m17 (k * 32767)) : False := by
  -- `omega` stalls on `% 2` with a variable times `32767`: split `k`, `j` first
  rcases hk with rfl | rfl | rfl <;> rcases hj with rfl | rfl | rfl <;>
    have hbN : b < 131071 := (by clear hs hpar; omega)
  · have := solve moves1 (triv 1) (by decide) hbN hs; omega
  · omega
  · have := solve moves3 sol13 (by decide) hbN hs; omega
  · omega
  · have := solve moves2 (triv 2) (by decide) hbN hs; omega
  · omega
  · have := solve moves1 sol31 (by decide) hbN hs; omega
  · omega
  · have := solve moves3 (triv 3) (by decide) hbN hs; omega

/-- Two positions below `4n` with the same power of `α` are `n`, `2n` or `3n` apart. -/
theorem A_pair3 {a b : Nat} (h : Gf.F.A a = Gf.F.A b) (hab : a < b) (hb : b < 131068) :
    ∃ k, (k = 1 ∨ k = 2 ∨ k = 3) ∧ b = a + k * 32767 := by
  rw [A_eq] at h
  have : b = a + 1 * 32767 ∨ b = a + 2 * 32767 ∨ b = a + 3 * 32767 := by omega
  rcases this with h | h | h
  · exact ⟨1, Or.inl rfl, h⟩
  · exact ⟨2, Or.inr (Or.inl rfl), h⟩
  · exact ⟨3, Or.inr (Or.inr rfl), h⟩

theorem xor4 {a b c d : Nat} (h : a ^^^ (b ^^^ (c ^^^ (d ^^^ 0))) = 0) :
    c ^^^ d = a ^^^ b ∧ b ^^^ c = a ^^^ d ∧ b ^^^ d = a ^^^ c := by
  refine ⟨xor_eq_zero ?_, xor_eq_zero ?_, xor_eq_zero ?_⟩ <;>
  · rw [← h, Nat.xor_zero]
    ac_rfl

/-- **No weight-4 multiple of ECMA-182's `g` below degree `126,765`.** -/
theorem ecma_w4 : NoneBelow ecma 4 126765 := by
  intro E hpat h0 hlen hs
  apply Classical.byContradiction
  intro hno
  have hlt : ∀ e ∈ E, e < 126765 := fun e he => Nat.lt_of_not_le (fun h => hno ⟨e, he, h⟩)
  clear hno
  match E, hpat, h0, hlen, hs, hlt with
  | [e1, e2, e3, e4], hpat, h0, _, hs, hlt =>
    have he1 : e1 = 0 := by simpa using h0
    subst he1
    obtain ⟨o12, o23, o34⟩ := ordered4 hpat.2
    have b4 : e4 < 126765 := hlt e4 (by simp)
    have hsum := sum_even hs
    simp only [List.sum_cons, List.sum_nil] at hsum
    have hx := ev_synSum m17_xor m17_zero ev17 [0, e2, e3, e4]
    rw [hs, ev_zero m17_zero] at hx
    simp only [xs] at hx
    obtain ⟨x12, x14, x13⟩ := xor4 hx.symm
    have h1 := sum4 (sum_alpha ev_alpha1 hs)
    have h3 := sum4 (sum_alpha ev_alpha3 hs)
    simp only [Gf.F.pow_one] at h1
    have hfour := Gf.F.four h1 h3
    clear h1 h3 hlt hpat h0 hs hx
    -- `omega` stalls on `% 2` with a variable times `32767`: keep `hsum` out of its way
    revert hsum x12 x14 x13
    rcases hfour with ⟨a, b⟩ | ⟨a, b⟩ | ⟨a, b⟩
    · -- pairs `(0, e₂)`, `(e₃, e₄)`
      obtain ⟨k, hk, rfl⟩ := A_pair3 a o12 (by omega)
      obtain ⟨j, hj, rfl⟩ := A_pair3 b o34 (by omega)
      intro hsum x12 x14 x13
      clear x14 x13
      exact p17_case (b := e3) hk hj (Eq.trans (congrArg (· % 2) (by clear hsum x12; omega)) hsum)
        (by clear hsum x12; omega) b4 (by rw [x12, Nat.zero_add]; rfl)
    · -- pairs `(e₂, e₃)`, `(0, e₄)`
      obtain ⟨j, hj, rfl⟩ := A_pair3 a o23 (by omega)
      obtain ⟨k, hk, rfl⟩ := A_pair3 b (by omega) (by omega)
      intro hsum x12 x14 x13
      clear x12 x13
      exact p17_case (b := e2) hk hj (Eq.trans (congrArg (· % 2) (by clear hsum x14; omega)) hsum)
        (by clear hsum x14; omega) (by clear hsum x14; omega) (by rw [x14, Nat.zero_add]; rfl)
    · -- pairs `(0, e₃)`, `(e₂, e₄)`
      obtain ⟨k, hk, rfl⟩ := A_pair3 a (by omega) (by omega)
      obtain ⟨j, hj, rfl⟩ := A_pair3 b (by omega) (by omega)
      intro hsum x12 x14 x13
      clear x12 x14
      exact p17_case (b := e2) hk hj (Eq.trans (congrArg (· % 2) (by clear hsum x13; omega)) hsum)
        (by clear hsum x13; omega) b4 (by rw [x13, Nat.zero_add]; rfl)
/-- **No weight-6 multiple of ECMA-182's `g` below degree `65,534`.** -/
theorem ecma_w6 : NoneBelow ecma 6 65534 := by
  intro E hpat h0 hlen hs
  apply Classical.byContradiction
  intro hno
  have hlt : ∀ e ∈ E, e < 65534 := fun e he => Nat.lt_of_not_le (fun h => hno ⟨e, he, h⟩)
  match E, hpat, h0, hlen, hs, hlt with
  | [e1, e2, e3, e4, e5, e6], hpat, h0, _, hs, hlt =>
    obtain ⟨o12, o23, o34, o45, o56⟩ := ordered6 hpat.2
    have b6 : e6 < 65534 := hlt e6 (by simp)
    have b5 := Nat.lt_trans o56 b6
    have b4 := Nat.lt_trans o45 b5
    have b3 := Nat.lt_trans o34 b4
    have b2 := Nat.lt_trans o23 b3
    have o13 := Nat.lt_trans o12 o23
    have o14 := Nat.lt_trans o13 o34
    have o15 := Nat.lt_trans o14 o45
    have o16 := Nat.lt_trans o15 o56
    have o24 := Nat.lt_trans o23 o34
    have o25 := Nat.lt_trans o24 o45
    have o26 := Nat.lt_trans o25 o56
    have o35 := Nat.lt_trans o34 o45
    have o36 := Nat.lt_trans o35 o56
    have o46 := Nat.lt_trans o45 o56
    have hsum := sum_even hs
    simp only [List.sum_cons, List.sum_nil] at hsum
    have h1 := sum6 (sum_alpha ev_alpha1 hs)
    have h3 := sum6 (sum_alpha ev_alpha3 hs)
    have h5 := sum6 (sum_alpha ev_alpha5 hs)
    simp only [Gf.F.pow_one] at h1
    have hsix := Gf.F.six h1 h3 h5
    clear h1 h3 h5 hs hlt hpat h0
    -- Every case pairs positions `n` apart (odd sum) or makes two positions equal.
    rcases hsix with
      ⟨a | a | a, b | b | b, c | c | c⟩ |
        (⟨a, b, c⟩ | ⟨a, b, c⟩ | ⟨a, b, c⟩ | ⟨a, b, c⟩ | ⟨a, b, c⟩ | ⟨a, b, c⟩ |
          ⟨a, b, c⟩ | ⟨a, b, c⟩ | ⟨a, b, c⟩) <;>
      replace a := A_pair a (by assumption) (by assumption) <;>
      replace b := A_pair b (by assumption) (by assumption) <;>
      replace c := A_pair c (by assumption) (by assumption) <;>
      omega

end Bch

end Checksum
