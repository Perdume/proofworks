import Checksum.Fast
import Checksum.Gf

/-!
# ECMA-182: no multiple of weight 4 or 6 below `2 · 32767`, without a search

Koopman's table stops at "HD = 7, 8: ≥ 32,768" for ECMA-182; the exact entry is 65,470,
and it follows from the factors of `g`, so this file proves it outright (the searches
agree). `g = (x+1)^2 · m₁ · m₃ · m₅ · p₁₇` with `m₁ = x^15 + x + 1` primitive, `α` a root
of `m₁` (order `n = 32767`, `Gf.lean`), and `α^3`, `α^5` roots of `m₃`, `m₅`.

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
   `(r, r + n)` sum to an odd number, contradicting step 1. Weight 4: the only shape
   left is `{0, b, n, n + b}`, and a kernel computation over all `0 < b < n` shows that
   none of those is a multiple (`shape_ok`).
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

/-- `withLit n k = k n`. The match makes the kernel evaluate `n` to a literal before
handing it to `k`. Without it the loop below would pass the growing terms
`mulx p (mulx p (…))`; their 32-bit expression hashes collide by bad luck for some
constant names (`Checksum.Bch.ecma` is one), and the kernel check then takes minutes
instead of seconds. -/
def withLit {α : Type} (n : Nat) (k : Nat → α) : α :=
  match n with
  | 0 => k 0
  | m + 1 => k (m + 1)

theorem withLit_eq {α : Type} (n : Nat) (k : Nat → α) : withLit n k = k n := by
  cases n <;> rfl

/-- Walk `b = 1 .. n - 1` with `u = x^b`, `v = x^(n+b)` and test
`1 + x^b + x^n + x^(n+b) ≢ 0 (mod g)`. -/
def shapeLoop (p sn : Nat) : Nat → Nat → Nat → Bool
  | 0, _, _ => true
  | f + 1, u, v => (1 ^^^ u ^^^ sn ^^^ v != 0) &&
      withLit (mulx p u) fun u' => withLit (mulx p v) fun v' => shapeLoop p sn f u' v'

theorem shapeLoop_sound (p sn : Nat) : ∀ f u v, shapeLoop p sn f u v = true →
    ∀ i, i < f → 1 ^^^ step p i u ^^^ sn ^^^ step p i v ≠ 0
  | 0, _, _, _, i, hi => absurd hi (by omega)
  | f + 1, u, v, h, i, hi => by
    simp only [shapeLoop, withLit_eq, Bool.and_eq_true, bne_iff_ne, ne_eq] at h
    cases i with
    | zero => exact h.1
    | succ i =>
      have := shapeLoop_sound p sn f _ _ h.2 i (by omega)
      rwa [← step_one p u, ← step_one p v, ← step_add, ← step_add] at this

theorem shape_ok : shapeLoop ecma (synPow ecma 32767) 32766 (synPow ecma 1)
    (synPow ecma 32768) = true := by decide +kernel

/-- No multiple `1 + x^b + x^n + x^(n+b)` with `0 < b < n`. -/
theorem shape {b : Nat} (h0 : 0 < b) (hb : b < 32767) :
    synSum ecma [0, b, 32767, b + 32767] ≠ 0 := by
  have h := shapeLoop_sound _ _ _ _ _ shape_ok (b - 1) (by omega)
  rw [synPow_eq ecma_lt (by decide), synPow_eq ecma_lt (by decide),
    synPow_eq ecma_lt (by decide), ← syn_add, ← syn_add,
    show b - 1 + 1 = b by omega, show b - 1 + 32768 = b + 32767 by omega] at h
  simp only [synSum, syn_zero, Nat.xor_zero]
  rwa [Nat.xor_assoc, Nat.xor_assoc] at h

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

/-- **No weight-4 multiple of ECMA-182's `g` below degree `65,534`.** -/
theorem ecma_w4 : NoneBelow ecma 4 65534 := by
  intro E hpat h0 hlen hs
  apply Classical.byContradiction
  intro hno
  have hlt : ∀ e ∈ E, e < 65534 := fun e he => Nat.lt_of_not_le (fun h => hno ⟨e, he, h⟩)
  match E, hpat, h0, hlen, hs, hlt with
  | [e1, e2, e3, e4], hpat, h0, _, hs, hlt =>
    have he1 : e1 = 0 := by simpa using h0
    obtain ⟨o12, o23, o34⟩ := ordered4 hpat.2
    have b4 : e4 < 65534 := hlt e4 (by simp)
    have b3 := Nat.lt_trans o34 b4
    have b2 := Nat.lt_trans o23 b3
    have o13 := Nat.lt_trans o12 o23
    have o14 := Nat.lt_trans o13 o34
    have o24 := Nat.lt_trans o23 o34
    have h1 := sum4 (sum_alpha ev_alpha1 hs)
    have h3 := sum4 (sum_alpha ev_alpha3 hs)
    simp only [Gf.F.pow_one] at h1
    have hfour := Gf.F.four h1 h3
    clear h1 h3 hlt hpat h0
    rcases hfour with ⟨a, b⟩ | ⟨a, b⟩ | ⟨a, b⟩ <;>
      replace a := A_pair a (by assumption) (by assumption) <;>
      replace b := A_pair b (by assumption) (by assumption)
    · omega
    · omega
    · obtain rfl : e1 = 0 := he1
      obtain rfl : e3 = 32767 := by omega
      obtain rfl : e4 = e2 + 32767 := by omega
      exact shape (b := e2) (by omega) (by omega) hs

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
