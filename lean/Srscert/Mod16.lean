/-!
# Every nonconvergent Collatz trajectory meets 6 (mod 16) infinitely often

`col n = n / 2` for even `n`, `3 n + 1` for odd `n`. The theorem `avoid6_mod16` says: if the
trajectory of `n ≥ 1` never reaches 1, then for every time `t` there is a later time `s` with
`col^s n ≡ 6 (mod 16)`. This sharpens Theorem 4.10 of Yolcu–Aaronson–Heule (6 mod 8).

Proof, following the residue graph mod 16 with the class 6 removed (`srscert graph C 4 6`):

* `15 → 14 → {7, 15}` and `7 → 6`: staying on 15 forever would make `2^k ∣ n + 1` for every
  `k` (each round multiplies `n + 1` by `3/2`), so the trajectory leaves through 7 and hits 6
  (`hits6_of_15`). The classes 9, 12, 14 lead only there (`hits6_of_bad`).
* Every other class comes back below its start within at most 8 steps:
  even `n ↦ n/2`; `1, 5, 13 ↦ (3n+1)/4`; `3 ↦ (9n+5)/16`; `11 ↦ (27n+23)/32` or a bad class.
  Strong induction on `n` then reaches 1.
-/

namespace Srscert.Collatz

/-- One Collatz step. -/
def col (n : Nat) : Nat := if n % 2 = 0 then n / 2 else 3 * n + 1

/-- `iter k n` is `col` applied `k` times. -/
def iter : Nat → Nat → Nat
  | 0, n => n
  | k + 1, n => iter k (col n)

theorem col_even {n : Nat} (h : n % 2 = 0) : col n = n / 2 := by simp [col, h]
theorem col_odd {n : Nat} (h : n % 2 = 1) : col n = 3 * n + 1 := by simp [col, h]

theorem iter_add (a b n : Nat) : iter (a + b) n = iter b (iter a n) := by
  induction a generalizing n with
  | zero => simp [iter]
  | succ a ih => rw [Nat.succ_add]; simp only [iter]; exact ih (col n)

theorem col_pos {n : Nat} (h : 1 ≤ n) : 1 ≤ col n := by
  unfold col; split <;> omega

theorem iter_pos (k : Nat) {n : Nat} (h : 1 ≤ n) : 1 ≤ iter k n := by
  induction k generalizing n with
  | zero => exact h
  | succ k ih => exact ih (col_pos h)

/-- The trajectory of `n` meets the class `c` (mod 16) at some time. -/
def Hits (c n : Nat) : Prop := ∃ s, iter s n % 16 = c

/-- The trajectory of `n` reaches 1. -/
def Reaches (n : Nat) : Prop := ∃ s, iter s n = 1

theorem hits_iter {c k n : Nat} (h : Hits c (iter k n)) : Hits c n := by
  obtain ⟨s, hs⟩ := h; exact ⟨k + s, by rw [iter_add]; exact hs⟩

theorem reaches_iter {k n : Nat} (h : Reaches (iter k n)) : Reaches n := by
  obtain ⟨s, hs⟩ := h; exact ⟨k + s, by rw [iter_add]; exact hs⟩

theorem hits_col {c n : Nat} (h : Hits c (col n)) : Hits c n := hits_iter (k := 1) h

theorem reaches_col {n : Nat} (h : Reaches (col n)) : Reaches n := reaches_iter (k := 1) h

theorem hits_self {c n : Nat} (h : n % 16 = c) : Hits c n := ⟨0, h⟩

/-! ## 6 (mod 16) -/

/-- The 2-adic pinning of the expanding cycle `15 → 14 → 15` (fixed point −1). -/
theorem pow_dvd_of_15_avoid6 (k : Nat) : ∀ n, n % 16 = 15 → ¬ Hits 6 n → 2 ^ k ∣ n + 1 := by
  induction k with
  | zero => intro n _ _; exact Nat.one_dvd _
  | succ k ih =>
    intro n h15 hn
    have h1 : col n = 3 * n + 1 := col_odd (by omega)
    have h2 : col (3 * n + 1) = (3 * n + 1) / 2 := col_even (by omega)
    have hx : ((3 * n + 1) / 2) % 16 = 7 ∨ ((3 * n + 1) / 2) % 16 = 15 := by omega
    have hnx : ¬ Hits 6 ((3 * n + 1) / 2) := fun h => hn (hits_col (by rw [h1]; exact hits_col (by rw [h2]; exact h)))
    rcases hx with h7 | h15'
    · have e : col ((3 * n + 1) / 2) = 3 * ((3 * n + 1) / 2) + 1 := col_odd (by omega)
      exact absurd (hits_col (by rw [e]; exact hits_self (by omega))) hnx
    · have hd := ih _ h15' hnx
      have he : (3 * n + 1) / 2 + 1 = 3 * ((n + 1) / 2) := by omega
      rw [he] at hd
      have hc : (2 ^ k).Coprime 3 := Nat.Coprime.pow_left k (by decide)
      have hd' : 2 ^ k ∣ (n + 1) / 2 := Nat.Coprime.dvd_of_dvd_mul_left hc hd
      obtain ⟨c, hc'⟩ := hd'
      have e2 : n + 1 = 2 * ((n + 1) / 2) := by omega
      exact ⟨c, by rw [e2, hc', Nat.pow_succ, Nat.mul_comm (2 ^ k) 2, Nat.mul_assoc]⟩

theorem hits6_of_15 {n : Nat} (h : n % 16 = 15) : Hits 6 n := by
  apply Classical.byContradiction
  intro hn
  have hd := pow_dvd_of_15_avoid6 (n + 1) n h hn
  have := Nat.le_of_dvd (by omega) hd
  have := @Nat.lt_two_pow_self (n + 1)
  omega

theorem hits6_of_bad {n : Nat} (h : n % 16 = 7 ∨ n % 16 = 9 ∨ n % 16 = 12 ∨ n % 16 = 14 ∨ n % 16 = 15) :
    Hits 6 n := by
  have c7 : ∀ m, m % 16 = 7 → Hits 6 m := fun m hm =>
    hits_col (by rw [col_odd (by omega)]; exact hits_self (by omega))
  have c14 : ∀ m, m % 16 = 14 → Hits 6 m := fun m hm => by
    apply hits_col; rw [col_even (by omega)]
    have : (m / 2) % 16 = 7 ∨ (m / 2) % 16 = 15 := by omega
    rcases this with h | h
    · exact c7 _ h
    · exact hits6_of_15 h
  have c12 : ∀ m, m % 16 = 12 → Hits 6 m := fun m hm => by
    apply hits_col; rw [col_even (by omega)]
    have : (m / 2) % 16 = 6 ∨ (m / 2) % 16 = 14 := by omega
    rcases this with h | h
    · exact hits_self h
    · exact c14 _ h
  rcases h with h | h | h | h | h
  · exact c7 n h
  · exact hits_col (by rw [col_odd (by omega)]; exact c12 _ (by omega))
  · exact c12 n h
  · exact c14 n h
  · exact hits6_of_15 h

/-- Odd `n` in 1, 5 or 13 (mod 16): three steps give `(3n+1)/4`. -/
theorem iter3_of_quarter {n : Nat} (h : n % 16 = 1 ∨ n % 16 = 5 ∨ n % 16 = 13) :
    iter 3 n = (3 * n + 1) / 4 := by
  show col (col (col n)) = _
  simp only [col]
  repeat' split
  all_goals omega

/-- If the trajectory of `n ≥ 1` never meets 6 (mod 16), it reaches 1. -/
theorem reaches_of_not_hits6 : ∀ n, 1 ≤ n → ¬ Hits 6 n → Reaches n := by
  intro n
  induction n using Nat.strongRecOn with
  | _ n ih =>
  intro hpos hn
  -- descend: a later element below `n` that also avoids 6 (mod 16)
  have down : ∀ k, iter k n < n → Reaches n := fun k hk =>
    reaches_iter (ih _ hk (iter_pos k hpos) (fun h => hn (hits_iter h)))
  by_cases h1 : n = 1
  · exact ⟨0, h1⟩
  have hr : n % 2 = 0 ∨ n % 16 = 1 ∨ n % 16 = 3 ∨ n % 16 = 5 ∨ n % 16 = 7 ∨ n % 16 = 9 ∨
      n % 16 = 11 ∨ n % 16 = 13 ∨ n % 16 = 15 := by omega
  rcases hr with h | h | h | h | h | h | h | h | h
  · -- even: one halving
    exact down 1 (show col n < n by rw [col_even h]; omega)
  · exact down 3 (by rw [iter3_of_quarter (by omega)]; omega)
  · -- 3 (mod 16): 3n+1, /2 (≡ 5 mod 8), 3x+1, /2, /2, /2
    refine down 6 ?_
    show col (col (col (col (col (col n))))) < n
    simp only [col]
    repeat' split
    all_goals omega
  · exact down 3 (by rw [iter3_of_quarter (by omega)]; omega)
  · exact absurd (hits6_of_bad (by omega)) hn
  · exact absurd (hits6_of_bad (by omega)) hn
  · -- 11 (mod 16): x = (3n+1)/2 ≡ 1 or 9; y = (3x+1)/4 ≡ 1 (mod 4); then (3y+1)/4 < n
    have hx : iter 2 n = (3 * n + 1) / 2 := by
      show col (col n) = _
      simp only [col]
      repeat' split
      all_goals omega
    have hx' : ((3 * n + 1) / 2) % 16 = 1 ∨ ((3 * n + 1) / 2) % 16 = 9 := by omega
    rcases hx' with hx1 | hx9
    · have hy : iter 5 n = (3 * ((3 * n + 1) / 2) + 1) / 4 := by
        rw [show 5 = 2 + 3 from rfl, iter_add, hx, iter3_of_quarter (by omega)]
      have hy' : ((3 * ((3 * n + 1) / 2) + 1) / 4) % 16 = 1 ∨
          ((3 * ((3 * n + 1) / 2) + 1) / 4) % 16 = 5 ∨
          ((3 * ((3 * n + 1) / 2) + 1) / 4) % 16 = 9 ∨
          ((3 * ((3 * n + 1) / 2) + 1) / 4) % 16 = 13 := by omega
      rcases hy' with hy1 | hy1 | hy9 | hy1
      · exact down 8 (by rw [show 8 = 5 + 3 from rfl, iter_add, hy, iter3_of_quarter (by omega)]; omega)
      · exact down 8 (by rw [show 8 = 5 + 3 from rfl, iter_add, hy, iter3_of_quarter (by omega)]; omega)
      · exact absurd (hits_iter (k := 5) (by rw [hy]; exact hits6_of_bad (by omega))) hn
      · exact down 8 (by rw [show 8 = 5 + 3 from rfl, iter_add, hy, iter3_of_quarter (by omega)]; omega)
    · exact absurd (hits_iter (k := 2) (by rw [hx]; exact hits6_of_bad (by omega))) hn
  · exact down 3 (by rw [iter3_of_quarter (by omega)]; omega)
  · exact absurd (hits6_of_bad (by omega)) hn

/-- **Theorem.** Every Collatz trajectory that never reaches 1 meets the class 6 (mod 16)
infinitely often. -/
theorem avoid6_mod16 (n : Nat) (hn : 1 ≤ n) (hnc : ∀ t, iter t n ≠ 1) :
    ∀ t, ∃ s, t ≤ s ∧ iter s n % 16 = 6 := by
  intro t
  have hm := iter_pos t hn
  by_cases h : Hits 6 (iter t n)
  · obtain ⟨s, hs⟩ := h
    exact ⟨t + s, by omega, by rw [iter_add]; exact hs⟩
  · obtain ⟨s, hs⟩ := reaches_of_not_hits6 _ hm h
    exact absurd (by rw [iter_add]; exact hs) (hnc (t + s))

/-- info: 'Srscert.Collatz.avoid6_mod16' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms avoid6_mod16

/-! ## 12 (mod 16)

The residue graph mod 16 without 12 has one expanding cycle, `15 → 14 → 15`, and it is
isolated: nothing outside `{14, 15}` leads into it, and it leaves only through 7. Every other
edge `r → r'` decreases the weighted size `w12 r · n` once `n ≥ 13` (even edges need
`w12 r' < 2 · w12 r`, odd edges `3 · w12 r' < w12 r`); the weights come from a Bellman–Ford
style fixpoint (`research/collatz/srs/lean_weights.py`). The numbers below 13 are checked
directly.
-/

/-- Weights of the potential for the graph mod 16 without 12. -/
def w12 : Nat → Nat
  | 0 => 2
  | 1 => 13
  | 2 => 7
  | 3 => 19
  | 4 => 4
  | 5 => 7
  | 6 => 12
  | 7 => 37
  | 8 => 3
  | 9 => 1
  | 10 => 6
  | 11 => 22
  | 13 => 10
  | _ => 1

/-- Outside `{14, 15}`, a trajectory that never meets 12 (mod 16) reaches 1. -/
theorem reach12 : ∀ m n, w12 (n % 16) * n = m → 1 ≤ n → n % 16 ≠ 14 → n % 16 ≠ 15 →
    ¬ Hits 12 n → Reaches n := by
  intro m
  induction m using Nat.strongRecOn with
  | _ m ih =>
  intro n hm hpos h14 h15 hn
  have step : ∀ n', col n = n' → 1 ≤ n' → n' % 16 ≠ 14 → n' % 16 ≠ 15 →
      w12 (n' % 16) * n' < m → Reaches n := by
    intro n' hc hp a b hl
    subst hc
    exact reaches_col (ih _ hl (col n) rfl hp a b (fun h => hn (hits_col h)))
  by_cases hs : n < 13
  · have : n = 1 ∨ n = 2 ∨ n = 3 ∨ n = 4 ∨ n = 5 ∨ n = 6 ∨ n = 7 ∨ n = 8 ∨ n = 9 ∨ n = 10 ∨
        n = 11 ∨ n = 12 := by omega
    rcases this with rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl
    · exact ⟨0, by decide⟩
    · exact ⟨1, by decide⟩
    · exact ⟨7, by decide⟩
    · exact ⟨2, by decide⟩
    · exact ⟨5, by decide⟩
    · exact ⟨8, by decide⟩
    · exact ⟨16, by decide⟩
    · exact ⟨3, by decide⟩
    · exact ⟨19, by decide⟩
    · exact ⟨6, by decide⟩
    · exact ⟨14, by decide⟩
    · exact absurd (hits_self (by decide)) hn
  have h12 : n % 16 ≠ 12 := fun h => hn (hits_self h)
  have hr : n % 16 = 0 ∨ n % 16 = 1 ∨ n % 16 = 2 ∨ n % 16 = 3 ∨ n % 16 = 4 ∨ n % 16 = 5 ∨
      n % 16 = 6 ∨ n % 16 = 7 ∨ n % 16 = 8 ∨ n % 16 = 9 ∨ n % 16 = 10 ∨ n % 16 = 11 ∨
      n % 16 = 13 := by omega
  rcases hr with h | h | h | h | h | h | h | h | h | h | h | h | h
  · -- 0 (mod 16)
    have hc : col n = n / 2 := col_even (by omega)
    have h' : (n / 2) % 16 = 0 ∨ (n / 2) % 16 = 8 := by omega
    rcases h' with h' | h'
    · exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
    · exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
  · -- 1 (mod 16)
    have hc : col n = 3 * n + 1 := col_odd (by omega)
    have h' : (3 * n + 1) % 16 = 4 := by omega
    exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
  · -- 2 (mod 16)
    have hc : col n = n / 2 := col_even (by omega)
    have h' : (n / 2) % 16 = 1 ∨ (n / 2) % 16 = 9 := by omega
    rcases h' with h' | h'
    · exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
    · exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
  · -- 3 (mod 16)
    have hc : col n = 3 * n + 1 := col_odd (by omega)
    have h' : (3 * n + 1) % 16 = 10 := by omega
    exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
  · -- 4 (mod 16)
    have hc : col n = n / 2 := col_even (by omega)
    have h' : (n / 2) % 16 = 2 ∨ (n / 2) % 16 = 10 := by omega
    rcases h' with h' | h'
    · exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
    · exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
  · -- 5 (mod 16)
    have hc : col n = 3 * n + 1 := col_odd (by omega)
    have h' : (3 * n + 1) % 16 = 0 := by omega
    exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
  · -- 6 (mod 16)
    have hc : col n = n / 2 := col_even (by omega)
    have h' : (n / 2) % 16 = 3 ∨ (n / 2) % 16 = 11 := by omega
    rcases h' with h' | h'
    · exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
    · exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
  · -- 7 (mod 16)
    have hc : col n = 3 * n + 1 := col_odd (by omega)
    have h' : (3 * n + 1) % 16 = 6 := by omega
    exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
  · -- 8 (mod 16)
    have hc : col n = n / 2 := col_even (by omega)
    have h' : (n / 2) % 16 = 4 ∨ (n / 2) % 16 = 12 := by omega
    rcases h' with h' | h'
    · exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
    · exact absurd (hits_col (by rw [hc]; exact hits_self h')) hn
  · -- 9 (mod 16)
    have hc : col n = 3 * n + 1 := col_odd (by omega)
    have h' : (3 * n + 1) % 16 = 12 := by omega
    exact absurd (hits_col (by rw [hc]; exact hits_self h')) hn
  · -- 10 (mod 16)
    have hc : col n = n / 2 := col_even (by omega)
    have h' : (n / 2) % 16 = 5 ∨ (n / 2) % 16 = 13 := by omega
    rcases h' with h' | h'
    · exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
    · exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
  · -- 11 (mod 16)
    have hc : col n = 3 * n + 1 := col_odd (by omega)
    have h' : (3 * n + 1) % 16 = 2 := by omega
    exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
  · -- 13 (mod 16)
    have hc : col n = 3 * n + 1 := col_odd (by omega)
    have h' : (3 * n + 1) % 16 = 8 := by omega
    exact step _ hc (by omega) (by omega) (by omega) (by rw [← hm, h, h']; simp only [w12]; omega)
/-- The isolated expanding cycle `15 → 14 → 15`: following it forever would make
`2^k ∣ n + 1` for every `k`. -/
theorem pow_dvd_of_15_avoid12 (k : Nat) :
    ∀ n, n % 16 = 15 → ¬ Hits 12 n → ¬ Reaches n → 2 ^ k ∣ n + 1 := by
  induction k with
  | zero => intro n _ _ _; exact Nat.one_dvd _
  | succ k ih =>
    intro n h15 hn hr
    have h1 : col n = 3 * n + 1 := col_odd (by omega)
    have h2 : col (3 * n + 1) = (3 * n + 1) / 2 := col_even (by omega)
    have e2 : iter 2 n = (3 * n + 1) / 2 := by show col (col n) = _; rw [h1, h2]
    have hnx : ¬ Hits 12 ((3 * n + 1) / 2) := fun h =>
      hn (hits_iter (k := 2) (by rw [e2]; exact h))
    have hrx : ¬ Reaches ((3 * n + 1) / 2) := fun h =>
      hr (reaches_iter (k := 2) (by rw [e2]; exact h))
    have hx : ((3 * n + 1) / 2) % 16 = 7 ∨ ((3 * n + 1) / 2) % 16 = 15 := by omega
    rcases hx with h7 | h15'
    · exact absurd (reach12 _ _ rfl (by omega) (by omega) (by omega) hnx) hrx
    · have hd := ih _ h15' hnx hrx
      have he : (3 * n + 1) / 2 + 1 = 3 * ((n + 1) / 2) := by omega
      rw [he] at hd
      have hc : (2 ^ k).Coprime 3 := Nat.Coprime.pow_left k (by decide)
      have hd' : 2 ^ k ∣ (n + 1) / 2 := Nat.Coprime.dvd_of_dvd_mul_left hc hd
      obtain ⟨c, hc'⟩ := hd'
      have e3 : n + 1 = 2 * ((n + 1) / 2) := by omega
      exact ⟨c, by rw [e3, hc', Nat.pow_succ, Nat.mul_comm (2 ^ k) 2, Nat.mul_assoc]⟩

/-- A trajectory of `n ≥ 1` that never meets 12 (mod 16) reaches 1. -/
theorem reaches_of_not_hits12 (n : Nat) (hpos : 1 ≤ n) (hn : ¬ Hits 12 n) : Reaches n := by
  have of15 : ∀ m, m % 16 = 15 → ¬ Hits 12 m → Reaches m := fun m h15 hm => by
    apply Classical.byContradiction
    intro hr
    have hd := pow_dvd_of_15_avoid12 (m + 1) m h15 hm hr
    have := Nat.le_of_dvd (by omega) hd
    have := @Nat.lt_two_pow_self (m + 1)
    omega
  by_cases h15 : n % 16 = 15
  · exact of15 n h15 hn
  by_cases h14 : n % 16 = 14
  · have hc : col n = n / 2 := col_even (by omega)
    have hn' : ¬ Hits 12 (n / 2) := fun h => hn (hits_col (by rw [hc]; exact h))
    apply reaches_col
    rw [hc]
    have : (n / 2) % 16 = 7 ∨ (n / 2) % 16 = 15 := by omega
    rcases this with h | h
    · exact reach12 _ _ rfl (by omega) (by omega) (by omega) hn'
    · exact of15 _ h hn'
  · exact reach12 _ n rfl hpos h14 h15 hn

/-- **Theorem.** Every Collatz trajectory that never reaches 1 meets the class 12 (mod 16)
infinitely often. -/
theorem avoid12_mod16 (n : Nat) (hn : 1 ≤ n) (hnc : ∀ t, iter t n ≠ 1) :
    ∀ t, ∃ s, t ≤ s ∧ iter s n % 16 = 12 := by
  intro t
  have hm := iter_pos t hn
  by_cases h : Hits 12 (iter t n)
  · obtain ⟨s, hs⟩ := h
    exact ⟨t + s, by omega, by rw [iter_add]; exact hs⟩
  · obtain ⟨s, hs⟩ := reaches_of_not_hits12 _ hm h
    exact absurd (by rw [iter_add]; exact hs) (hnc (t + s))

/-- info: 'Srscert.Collatz.avoid12_mod16' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms avoid12_mod16

end Srscert.Collatz
