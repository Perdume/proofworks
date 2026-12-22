import Checksum.Fast

/-!
# Weight 2: the order of `x`

A weight-2 multiple `1 + x^e` of `g` is the same as `x^e ≡ 1 (mod g)`, so `L_2` is the
multiplicative order of `x`. The order is pinned down by the classical certificate:
`x^M = 1`, `M` is a product of primes `qs`, and `x^(M/q) ≠ 1` for each of them. Then no
`0 < e < M` has `x^e = 1` (`noneBelow_two`). The exponentiations are kernel computations
(`synPow`), and primality of each `q` is a trial division up to `√q` (`isPrime_of_check`).
-/

namespace Checksum

/-- `q` is prime (core Lean has no `Nat.Prime`). -/
def IsPrime (q : Nat) : Prop := 2 ≤ q ∧ ∀ d, d ∣ q → d = 1 ∨ d = q

/-- Trial division up to `B` with `q < B * B` proves `q` prime. -/
theorem isPrime_of_check {q B : Nat} (h2 : 2 ≤ q) (hB : q < B * B)
    (hc : ∀ d, d < B → 2 ≤ d → d * d ≤ q → q % d ≠ 0) : IsPrime q := by
  refine ⟨h2, ?_⟩
  intro d hd
  apply Classical.byContradiction
  intro hne
  have hne1 : d ≠ 1 := fun h => hne (Or.inl h)
  have hneq : d ≠ q := fun h => hne (Or.inr h)
  obtain ⟨e, he⟩ := hd
  -- `q = d * e` with `2 ≤ d, e < q`
  have hd0 : d ≠ 0 := by intro h; subst h; omega
  have he0 : e ≠ 0 := by intro h; subst h; omega
  have he1 : e ≠ 1 := by intro h; subst h; omega
  have small : ∀ c, 2 ≤ c → c * c ≤ q → c ∣ q → False := by
    intro c hc2 hcc hcq
    have hcB : c < B := by
      apply Classical.byContradiction
      intro hcB
      have := Nat.mul_self_le_mul_self (Nat.le_of_not_lt hcB)
      omega
    exact hc c hcB hc2 hcc (Nat.mod_eq_zero_of_dvd hcq)
  by_cases hdd : d * d ≤ q
  · exact small d (by omega) hdd ⟨e, he⟩
  · -- then `e < d`, so `e * e < d * e = q`
    have hed : e < d := by
      apply Classical.byContradiction
      intro h
      have : d * d ≤ d * e := Nat.mul_le_mul_left d (Nat.le_of_not_lt h)
      omega
    have : e * e ≤ q := by
      have := Nat.mul_le_mul_right e (Nat.le_of_lt hed)
      omega
    exact small e (by omega) this ⟨d, by rw [he, Nat.mul_comm]⟩

/-- `x^b = 1` makes `x^(a+b) = x^a`. -/
theorem syn_add_of_one {p a b : Nat} (hb : syn p b = 1) : syn p (a + b) = syn p a := by
  rw [syn_add, hb]; rfl

theorem syn_mul_of_one {p M : Nat} (hM : syn p M = 1) : ∀ k, syn p (M * k) = 1
  | 0 => rfl
  | k + 1 => by rw [Nat.mul_succ, syn_add_of_one hM, syn_mul_of_one hM k]

theorem syn_dvd_of_one {p d m : Nat} (hd : syn p d = 1) (hdm : d ∣ m) : syn p m = 1 := by
  obtain ⟨k, rfl⟩ := hdm
  exact syn_mul_of_one hd k

theorem syn_mod_of_one {p M : Nat} (hM : syn p M = 1) (e : Nat) : syn p e = syn p (e % M) := by
  conv => lhs; rw [← Nat.mod_add_div e M]
  rw [syn_add, syn_mul_of_one hM]; rfl

/-- `x^a = 1` and `x^b = 1` give `x^gcd(a,b) = 1`. -/
theorem syn_gcd_of_one {p : Nat} : ∀ a b, syn p a = 1 → syn p b = 1 → syn p (Nat.gcd a b) = 1 := by
  intro a b
  induction a, b using Nat.gcd.induction with
  | H0 n => intro _ hn; rw [Nat.gcd_zero_left]; exact hn
  | H1 m n _ ih =>
    intro hm hn
    rw [Nat.gcd_rec]
    exact ih (by rw [← syn_mod_of_one hm]; exact hn) hm

theorem coprime_of_not_dvd {m q : Nat} (hq : IsPrime q) (h : ¬ q ∣ m) : Nat.Coprime m q := by
  rcases hq.2 (Nat.gcd m q) (Nat.gcd_dvd_right m q) with h1 | h1
  · exact h1
  · exact absurd (h1 ▸ Nat.gcd_dvd_left m q) h

/-- A divisor `m > 1` of a product of primes is divisible by one of them. -/
theorem exists_prime_dvd {m : Nat} : ∀ qs : List Nat, (∀ q ∈ qs, IsPrime q) →
    m ∣ qs.foldr (· * ·) 1 → 1 < m → ∃ q ∈ qs, q ∣ m := by
  intro qs hpr hdvd hm
  apply Classical.byContradiction
  intro hno
  have hcop : ∀ rs : List Nat, (∀ q ∈ rs, q ∈ qs) → Nat.Coprime m (rs.foldr (· * ·) 1) := by
    intro rs
    induction rs with
    | nil => intro _; exact Nat.coprime_one_right m
    | cons r rs ih =>
      intro hsub
      have hr := hsub r List.mem_cons_self
      exact Nat.Coprime.mul_right
        (coprime_of_not_dvd (hpr r hr) (fun hd => hno ⟨r, hr, hd⟩))
        (ih (fun q hq => hsub q (List.mem_cons_of_mem r hq)))
  have := hcop qs (fun q hq => hq)
  have hg : Nat.gcd m (qs.foldr (· * ·) 1) = m := Nat.gcd_eq_left hdvd
  rw [Nat.Coprime, hg] at this
  omega

/-- The order certificate: if `x^M = 1`, `M = ∏ qs` with every `q` prime, and
`x^(M/q) ≠ 1` for each `q`, then `x^e ≠ 1` for `0 < e < M`. -/
theorem noneBelow_two {p M : Nat} (qs : List Nat) (hpr : ∀ q ∈ qs, IsPrime q)
    (hprod : qs.foldr (· * ·) 1 = M) (hM : syn p M = 1)
    (hq : ∀ q ∈ qs, syn p (M / q) ≠ 1) : NoneBelow p 2 M := by
  intro E hE h0 hl hs
  match E, hE, h0, hl, hs with
  | [a, e], hE, h0, _, hs =>
    simp only [List.head?_cons, Option.some.injEq] at h0
    subst h0
    refine ⟨e, List.mem_cons_of_mem 0 List.mem_cons_self, ?_⟩
    have he0 : 0 < e := (List.pairwise_cons.mp hE.2).1 e List.mem_cons_self
    have hse : syn p e = 1 := by
      simp only [synSum, Nat.xor_zero] at hs
      exact (xor_eq_zero hs).symm
    apply Classical.byContradiction
    intro hlt
    have hlt : e < M := Nat.lt_of_not_le hlt
    -- d = gcd(e, M) is a proper divisor of M with x^d = 1
    have hd1 : syn p (Nat.gcd e M) = 1 := syn_gcd_of_one e M hse hM
    have hdM : Nat.gcd e M ∣ M := Nat.gcd_dvd_right e M
    have hdle : Nat.gcd e M ≤ e := Nat.gcd_le_left M he0
    have hdpos : 0 < Nat.gcd e M := Nat.gcd_pos_of_pos_left M he0
    generalize Nat.gcd e M = d at hd1 hdM hdle hdpos
    obtain ⟨m, hm⟩ := hdM
    have hm1 : 1 < m := by
      apply Classical.byContradiction
      intro h
      have : m ≤ 1 := Nat.le_of_not_lt h
      have : d * m ≤ d := by
        have := Nat.mul_le_mul_left d this
        omega
      omega
    have hmdvd : m ∣ qs.foldr (· * ·) 1 := by
      rw [hprod, hm]; exact Nat.dvd_mul_left m _
    obtain ⟨q, hqs, hqm⟩ := exists_prime_dvd qs hpr hmdvd hm1
    obtain ⟨t, ht⟩ := hqm
    have hq0 : 0 < q := by have := (hpr q hqs).1; omega
    have hMq : M / q = d * t := by
      rw [hm, ht, ← Nat.mul_assoc, Nat.mul_comm d q, Nat.mul_assoc,
        Nat.mul_div_cancel_left _ hq0]
    exact hq q hqs (syn_dvd_of_one hd1 ⟨t, hMq⟩)

/-- `MultipleAt p 2 M` from `x^M = 1`: the pattern `[0, M]`. -/
theorem multipleAt_two {p M : Nat} (h0 : 0 < M) (hM : syn p M = 1) : MultipleAt p 2 M := by
  refine ⟨[0, M], ⟨by simp, ?_⟩, rfl, rfl, ?_, by simp, ?_⟩
  · simp [h0]
  · simp [synSum, hM, syn_zero]
  · intro e he
    simp at he
    omega

/-- The whole order certificate as one kernel computation (`orderCheck_sound`). -/
def orderCheck (p M : Nat) (qs : List Nat) : Bool :=
  decide (p < 2 ^ 64) && decide (M < 2 ^ 64) && decide (0 < M) && synPow p M == 1 &&
    qs.all (fun q => synPow p (M / q) != 1) && qs.foldr (· * ·) 1 == M

theorem orderCheck_sound {p M : Nat} {qs : List Nat} (hpr : ∀ q ∈ qs, IsPrime q)
    (h : orderCheck p M qs = true) : NoneBelow p 2 M ∧ MultipleAt p 2 M := by
  simp only [orderCheck, Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq, List.all_eq_true,
    bne_iff_ne, ne_eq] at h
  obtain ⟨⟨⟨⟨⟨hp, hM64⟩, hM0⟩, hM⟩, hq⟩, hprod⟩ := h
  rw [synPow_eq hp hM64] at hM
  refine ⟨noneBelow_two qs hpr hprod hM ?_, multipleAt_two hM0 hM⟩
  intro q hqs
  have := hq q hqs
  rw [synPow_eq hp (Nat.lt_of_le_of_lt (Nat.div_le_self M q) hM64)] at this
  exact this

end Checksum
