import Srscert.Mod16

/-!
# The map `S` of Yolcu–Aaronson–Heule (Section 4.4) and its two residue theorems

`S` acts on odd numbers: `(3n+1)/2` on `3 (mod 4)`, `(3n+1)/4` on `1 (mod 8)`, `(n−1)/4` on
`5 (mod 8)`. It is an accelerated Collatz map on odd numbers (each value is the next odd
element of the Collatz trajectory, or skips a `4m+1 ↦ m` shortcut), and its only cycle among
the positive odd numbers checked so far is `1`.

* `avoid3_mod4` (their Proposition 4.6): every `S` trajectory of an odd `n` that never
  reaches 1 meets `3 (mod 4)` infinitely often.
* `avoid3_mod8` (new, `srscert graph S 3 3`): the same with `3 (mod 8)`.

Proof of the second, following the residue graph mod 8 without 3: on 1 and 5 (mod 8) the
next value is smaller; on 7 (mod 8) the next value is `3` or `7 (mod 8)`, and staying on 7
forever would make `2^k ∣ n + 1` for every `k` (one step multiplies `n + 1` by `3/2`).
-/

namespace Srscert.SMap

/-- One step of `S` (the value on even numbers is irrelevant and never used). -/
def smap (n : Nat) : Nat :=
  if n % 4 = 3 then (3 * n + 1) / 2
  else if n % 8 = 1 then (3 * n + 1) / 4
  else if n % 8 = 5 then (n - 1) / 4
  else n / 2

/-- `siter k n` is `smap` applied `k` times. -/
def siter : Nat → Nat → Nat
  | 0, n => n
  | k + 1, n => siter k (smap n)

theorem siter_add (a b n : Nat) : siter (a + b) n = siter b (siter a n) := by
  induction a generalizing n with
  | zero => simp [siter]
  | succ a ih => rw [Nat.succ_add]; simp only [siter]; exact ih (smap n)

theorem smap_odd {n : Nat} (h : n % 2 = 1) : smap n % 2 = 1 ∧ 1 ≤ smap n := by
  unfold smap; split
  · omega
  · split
    · omega
    · split <;> omega

theorem siter_odd (k : Nat) {n : Nat} (h : n % 2 = 1) : siter k n % 2 = 1 ∧ 1 ≤ siter k n := by
  induction k generalizing n with
  | zero => show n % 2 = 1 ∧ 1 ≤ n; exact ⟨h, by omega⟩
  | succ k ih => exact ih (smap_odd h).1

/-- The `S` trajectory of `n` meets the class `c` (mod `M`). -/
def Hits (M c n : Nat) : Prop := ∃ s, siter s n % M = c

/-- The `S` trajectory of `n` reaches 1. -/
def Reaches (n : Nat) : Prop := ∃ s, siter s n = 1

theorem hits_smap {M c n : Nat} (h : Hits M c (smap n)) : Hits M c n := by
  obtain ⟨s, hs⟩ := h; exact ⟨s + 1, hs⟩

theorem reaches_smap {n : Nat} (h : Reaches (smap n)) : Reaches n := by
  obtain ⟨s, hs⟩ := h; exact ⟨s + 1, hs⟩

theorem avoid_of_reaches {M c : Nat} (hr : ∀ x, x % 2 = 1 → ¬ Hits M c x → Reaches x)
    (n : Nat) (hodd : n % 2 = 1) (hnc : ∀ t, siter t n ≠ 1) :
    ∀ t, ∃ s, t ≤ s ∧ siter s n % M = c := by
  intro t
  by_cases h : Hits M c (siter t n)
  · obtain ⟨s, hs⟩ := h
    exact ⟨t + s, by omega, by rw [siter_add]; exact hs⟩
  · obtain ⟨s, hs⟩ := hr _ (siter_odd t hodd).1 h
    exact absurd (by rw [siter_add]; exact hs) (hnc (t + s))

/-- On 1 and 5 (mod 8), `S` goes down (for `n > 1`). -/
theorem smap_lt {n : Nat} (h : n % 8 = 1 ∨ n % 8 = 5) (h1 : n ≠ 1) : smap n < n := by
  unfold smap; split
  · omega
  · split
    · omega
    · split <;> omega

/-! ## 3 (mod 4) -/

theorem reaches_of_not_hits4 : ∀ n, n % 2 = 1 → ¬ Hits 4 3 n → Reaches n := by
  intro n
  induction n using Nat.strongRecOn with
  | _ n ih =>
  intro hodd hn
  by_cases h1 : n = 1
  · exact ⟨0, h1⟩
  have h3 : n % 4 ≠ 3 := fun h => hn ⟨0, h⟩
  have hlt := smap_lt (n := n) (by omega) h1
  exact reaches_smap (ih _ hlt (smap_odd hodd).1 (fun h => hn (hits_smap h)))

/-- **Theorem** (Yolcu–Aaronson–Heule, Prop. 4.6). Every `S` trajectory of an odd `n` that
never reaches 1 meets `3 (mod 4)` infinitely often. -/
theorem avoid3_mod4 (n : Nat) (hodd : n % 2 = 1) (hnc : ∀ t, siter t n ≠ 1) :
    ∀ t, ∃ s, t ≤ s ∧ siter s n % 4 = 3 :=
  avoid_of_reaches reaches_of_not_hits4 n hodd hnc

/-! ## 3 (mod 8) -/

/-- The cycle `7 → 7 (mod 8)` of the 2-adic integer −1. -/
theorem pin7 (k : Nat) : ∀ n, n % 8 = 7 → ¬ Hits 8 3 n → 2 ^ k ∣ n + 1 := by
  induction k with
  | zero => intro n _ _; exact Nat.one_dvd _
  | succ k ih =>
    intro n h7 hn
    have hs : smap n = (3 * n + 1) / 2 := by unfold smap; simp [show n % 4 = 3 by omega]
    have hnx : ¬ Hits 8 3 ((3 * n + 1) / 2) := fun h => hn (hits_smap (by rw [hs]; exact h))
    have hx : ((3 * n + 1) / 2) % 8 = 3 ∨ ((3 * n + 1) / 2) % 8 = 7 := by omega
    rcases hx with h3 | h7'
    · exact absurd ⟨0, h3⟩ hnx
    · have hd := ih _ h7' hnx
      have he : (3 * n + 1) / 2 + 1 = 3 * ((n + 1) / 2) := by omega
      rw [he] at hd
      have hc : (2 ^ k).Coprime 3 := Nat.Coprime.pow_left k (by decide)
      obtain ⟨c, hc'⟩ := Nat.Coprime.dvd_of_dvd_mul_left hc hd
      have e3 : n + 1 = 2 * ((n + 1) / 2) := by omega
      exact ⟨c, by rw [e3, hc', Nat.pow_succ, Nat.mul_comm (2 ^ k) 2, Nat.mul_assoc]⟩

theorem hits7 {n : Nat} (h : n % 8 = 7) : Hits 8 3 n := by
  apply Classical.byContradiction
  intro hn
  have := Nat.le_of_dvd (by omega) (pin7 (n + 1) n h hn)
  have := @Nat.lt_two_pow_self (n + 1)
  omega

theorem reaches_of_not_hits8 : ∀ n, n % 2 = 1 → ¬ Hits 8 3 n → Reaches n := by
  intro n
  induction n using Nat.strongRecOn with
  | _ n ih =>
  intro hodd hn
  by_cases h1 : n = 1
  · exact ⟨0, h1⟩
  have h3 : n % 8 ≠ 3 := fun h => hn ⟨0, h⟩
  have h7 : n % 8 ≠ 7 := fun h => hn (hits7 h)
  have hlt := smap_lt (n := n) (by omega) h1
  exact reaches_smap (ih _ hlt (smap_odd hodd).1 (fun h => hn (hits_smap h)))

/-- **Theorem.** Every `S` trajectory of an odd `n` that never reaches 1 meets `3 (mod 8)`
infinitely often. -/
theorem avoid3_mod8 (n : Nat) (hodd : n % 2 = 1) (hnc : ∀ t, siter t n ≠ 1) :
    ∀ t, ∃ s, t ≤ s ∧ siter s n % 8 = 3 :=
  avoid_of_reaches reaches_of_not_hits8 n hodd hnc

/-- info: 'Srscert.SMap.avoid3_mod4' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms avoid3_mod4

/-- info: 'Srscert.SMap.avoid3_mod8' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms avoid3_mod8

end Srscert.SMap
