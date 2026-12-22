import Checksum.Linear

/-!
# From Hamming distance to minimal multiples

The searches find, for each weight `w`, the smallest degree of a weight-`w` multiple of
`g` with lowest term `x^0`. This file proves that this is exactly what Hamming distance
asks for:

* `hdAtLeast_iff`: `HDAtLeast p n h ↔ ∀ w < h, NoneBelow p w n` when `p` is odd. An
  undetected pattern inside `n` bits can be shifted down until its first position is `0`
  (`x` is a unit), and that makes it a multiple with lowest term `x^0`.
* `entry_of`: searches below `D` for every weight `< h`, plus one witness of degree `D`
  and weight `< h`, determine Koopman's entry: `Entry p h (D - 64)`.
* `entry_le` / `le_entry`: the one-sided versions, for cells known only to an interval;
  `entry_exists` shows the entry exists as soon as a witness does.
* `noneBelow_zero`, `noneBelow_one`: weights 0 and 1 never occur.
-/

namespace Checksum

/-- The first element of a strictly increasing list is at most every element. -/
theorem head_le_of_pairwise {m : Nat} {E : List Nat} (h : (m :: E).Pairwise (· < ·)) :
    ∀ e ∈ m :: E, m ≤ e := by
  intro e he
  cases he with
  | head => exact Nat.le_refl _
  | tail _ he => exact Nat.le_of_lt ((List.pairwise_cons.mp h).1 e he)

theorem hdAtLeast_iff {p : Nat} (hp : p % 2 = 1) (hp64 : p < 2 ^ 64) (n h : Nat) :
    HDAtLeast p n h ↔ ∀ w, w < h → NoneBelow p w n := by
  constructor
  · intro H w hw E hE _ hlen hsum
    apply Classical.byContradiction
    intro hne
    apply H E hE (hlen ▸ hw) _ hsum
    intro e he
    exact Nat.lt_of_not_le (fun hle => hne ⟨e, he, hle⟩)
  · intro H E hE hlen hlt hsum
    obtain ⟨hne, hpw⟩ := hE
    match E, hne, hpw, hlen, hlt, hsum with
    | m :: R, _, hpw, hlen, hlt, hsum =>
      have hge := head_le_of_pairwise hpw
      -- shift the pattern down by its first position `m`
      have hback : ((m :: R).map (· - m)).map (· + m) = m :: R := by
        rw [List.map_map]
        conv => rhs; rw [← List.map_id (m :: R)]
        apply List.map_congr_left
        intro e he
        simp only [Function.comp, id]
        exact Nat.sub_add_cancel (hge e he)
      have hpat : Pattern ((m :: R).map (· - m)) := by
        refine ⟨by simp, ?_⟩
        rw [List.pairwise_map]
        refine List.Pairwise.imp_of_mem ?_ hpw
        intro a b ha hb hab
        have := hge a ha
        have := hge b hb
        omega
      have hhead : ((m :: R).map (· - m)).head? = some 0 := by simp
      have hsum' : synSum p ((m :: R).map (· - m)) = 0 := by
        apply step_eq_zero hp hp64 m (synSum_lt hp64 _)
        rw [← synSum_map_add, hback]
        exact hsum
      obtain ⟨e', he', hle⟩ :=
        H _ (by simpa using hlen) _ hpat hhead (by simp) hsum'
      obtain ⟨e, he, rfl⟩ := List.mem_map.mp he'
      have := hlt e he
      omega

theorem HDAtLeast.mono {p n n' h : Nat} (H : HDAtLeast p n h) (hn : n' ≤ n) :
    HDAtLeast p n' h :=
  fun E hE hl hlt => H E hE hl (fun e he => Nat.lt_of_lt_of_le (hlt e he) hn)

theorem NoneBelow.mono {p w N N' : Nat} (H : NoneBelow p w N) (hN : N' ≤ N) :
    NoneBelow p w N' := by
  intro E hE h0 hl hs
  obtain ⟨e, he, hle⟩ := H E hE h0 hl hs
  exact ⟨e, he, Nat.le_trans hN hle⟩

theorem noneBelow_zero (p N : Nat) : NoneBelow p 0 N := by
  intro E hE _ hl _
  exact absurd (List.eq_nil_of_length_eq_zero hl) hE.1

theorem noneBelow_one (p N : Nat) : NoneBelow p 1 N := by
  intro E _ h0 hl hs
  match E, h0, hl with
  | [e], h0, _ =>
    simp only [List.head?_cons, Option.some.injEq] at h0
    subst h0
    simp [synSum, syn, step] at hs

/-- A witness of weight `w < h` and degree `D` breaks Hamming distance `h` at `D + 1` bits. -/
theorem not_hdAtLeast {p w D h : Nat} (hM : MultipleAt p w D) (hw : w < h) :
    ¬ HDAtLeast p (D + 1) h := by
  intro H
  obtain ⟨E, hE, _, hl, hs, _, hle⟩ := hM
  exact H E hE (hl ▸ hw) (fun e he => Nat.lt_succ_of_le (hle e he)) hs

/-- A search bound never exceeds a witness of the same weight. -/
theorem NoneBelow.le {p w N D : Nat} (H : NoneBelow p w N) (hM : MultipleAt p w D) :
    N ≤ D := by
  obtain ⟨E, hE, h0, hl, hs, _, hle⟩ := hM
  obtain ⟨e, he, hNe⟩ := H E hE h0 hl hs
  exact Nat.le_trans hNe (hle e he)

/-- Searches below `k + 64` for every weight `< h` and a witness of degree `k + 64`:
the entry for Hamming distance `h` is exactly `k`. -/
theorem entry_of {p h k w : Nat} (hp : p % 2 = 1) (hp64 : p < 2 ^ 64)
    (hlow : ∀ v, v < h → NoneBelow p v (k + 64)) (hM : MultipleAt p w (k + 64))
    (hw : w < h) : Entry p h k :=
  ⟨(hdAtLeast_iff hp hp64 _ _).mpr hlow, not_hdAtLeast hM hw⟩

/-- Upper bound from a witness alone: the entry is at most `D - 64`. -/
theorem entry_le {p h k w D : Nat} (hM : MultipleAt p w D) (hw : w < h)
    (hE : Entry p h k) : k + 64 ≤ D := by
  apply Classical.byContradiction
  intro hlt
  exact not_hdAtLeast hM hw (hE.1.mono (by omega))

/-- Lower bound: if Hamming distance `h` holds at `n` bits, the entry is at least `n - 64`. -/
theorem le_entry {p h k n : Nat} (H : HDAtLeast p n h) (hE : Entry p h k) : n ≤ k + 64 := by
  apply Classical.byContradiction
  intro hlt
  exact hE.2 (H.mono (by omega))

/-- A table cell known to an interval: the entry exists and lies in `[lo, hi]`. -/
def EntryIn (p h lo hi : Nat) : Prop :=
  (∃ k, Entry p h k) ∧ ∀ k, Entry p h k → lo ≤ k ∧ k ≤ hi

theorem entry_unique {p h k k' : Nat} (hE : Entry p h k) (hE' : Entry p h k') : k = k' := by
  have h1 := le_entry hE.1 hE'
  have h2 := le_entry hE'.1 hE
  omega

/-! ## Short codewords: below 64 bits every error is detected -/

theorem syn_small (p : Nat) : ∀ e, e < 64 → syn p e = 2 ^ e
  | 0, _ => rfl
  | e + 1, he => by
    rw [syn_succ, syn_small p e (by omega)]
    unfold mulx
    have hb : (2 ^ e).testBit 63 = false := by
      rw [Nat.testBit_two_pow]; simp; omega
    have hs : (2 ^ e <<< 1) % 2 ^ 64 = 2 ^ (e + 1) := by
      rw [Nat.shiftLeft_eq, ← Nat.pow_succ]
      exact Nat.mod_eq_of_lt (Nat.pow_lt_pow_right (by decide) (by omega))
    simp [hb, hs]

theorem synSum_small_testBit (p : Nat) : ∀ E : List Nat, E.Pairwise (· < ·) →
    (∀ e ∈ E, e < 64) → ∀ i, (synSum p E).testBit i = decide (i ∈ E)
  | [], _, _, i => by simp [synSum]
  | e :: R, hpw, hlt, i => by
    have ih := synSum_small_testBit p R (List.pairwise_cons.mp hpw).2
      (fun x hx => hlt x (List.mem_cons_of_mem e hx)) i
    simp only [synSum, Nat.testBit_xor, ih, syn_small p e (hlt e (List.mem_cons_self))]
    rw [Nat.testBit_two_pow]
    by_cases hie : i = e
    · subst hie
      have : i ∉ R := fun hm => Nat.lt_irrefl _ ((List.pairwise_cons.mp hpw).1 i hm)
      simp [this]
    · have : e ≠ i := fun h => hie h.symm
      simp [this, hie]

/-- Every error inside a codeword of at most 64 bits is detected. -/
theorem hdAtLeast_64 (p h : Nat) : HDAtLeast p 64 h := by
  intro E hE _ hlt hs
  obtain ⟨hne, hpw⟩ := hE
  match E, hne, hpw, hlt, hs with
  | e :: R, _, hpw, hlt, hs =>
    have := synSum_small_testBit p (e :: R) hpw hlt e
    rw [hs] at this
    simp at this

/-- Once a witness exists, Koopman's entry exists (and is unique, `entry_unique`). -/
theorem entry_exists {p w D h : Nat} (hM : MultipleAt p w D) (hw : w < h) :
    ∃ k, Entry p h k := by
  -- the property holds at 64 bits and fails at `D + 1`; find where it switches
  have key : ∀ j, HDAtLeast p (64 + j) h → (∃ k, Entry p h k) ∨ HDAtLeast p (64 + j + 1) h := by
    intro j H
    by_cases H' : HDAtLeast p (64 + j + 1) h
    · exact Or.inr H'
    · refine Or.inl ⟨j, ?_, ?_⟩
      · rw [Nat.add_comm]; exact H
      · rw [show j + 65 = 64 + j + 1 by omega]; exact H'
  have hD : 64 ≤ D := by
    apply Classical.byContradiction
    intro hlt
    exact not_hdAtLeast hM hw ((hdAtLeast_64 p h).mono (by omega))
  have walk : ∀ j, (∃ k, Entry p h k) ∨ HDAtLeast p (64 + j) h := by
    intro j
    induction j with
    | zero => exact Or.inr (hdAtLeast_64 p h)
    | succ j ih =>
      rcases ih with hk | H
      · exact Or.inl hk
      · rcases key j H with hk | H'
        · exact Or.inl hk
        · exact Or.inr H'
  rcases walk (D + 1 - 64) with hk | H
  · exact hk
  · exact absurd (H.mono (by omega)) (not_hdAtLeast hM hw)

end Checksum
