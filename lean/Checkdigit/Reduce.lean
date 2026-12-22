import Checkdigit.Defs

/-!
# From properties of the check function to detection

For the length-4 code `CheckCode f` (words `a b c (f a b c)`) each error type reduces to a
property of `f` alone, one per pair of positions the error can touch. Verhoeff's conditions,
proved here from the definitions in `Checkdigit.Defs`:

* single errors: `f` is injective in each argument (an error in the check digit itself is
  always detected);
* transpositions: `f a b c ≠ f b a c` for `a ≠ b`, `f a b c ≠ f a c b` for `b ≠ c`, and for the
  last pair `f a b (f a b c) ≠ c` whenever `f a b c ≠ c`;
* twin errors: `f a a c ≠ f b b c` and `f a b b ≠ f a c c` for different digits, and for each
  `a b` at most one `c` with `f a b c = c`.

The same conditions give detection for the length-3 codes `Slice f a` (first digit fixed).
-/

namespace Checkdigit

variable {q : Nat}

theorem fin4_cases : ∀ i : Fin 4, i = 0 ∨ i = 1 ∨ i = 2 ∨ i = 3 := by decide

theorem fin3_cases : ∀ i : Fin 3, i = 0 ∨ i = 1 ∨ i = 2 := by decide

theorem adj4_cases : ∀ i j : Fin 4, j.val = i.val + 1 →
    (i = 0 ∧ j = 1) ∨ (i = 1 ∧ j = 2) ∨ (i = 2 ∧ j = 3) := by decide

theorem adj3_cases : ∀ i j : Fin 3, j.val = i.val + 1 → (i = 0 ∧ j = 1) ∨ (i = 1 ∧ j = 2) := by
  decide

section length4

variable {f : Fin q → Fin q → Fin q → Fin q}

theorem detects_single
    (h0 : ∀ a a' b c, a ≠ a' → f a b c ≠ f a' b c)
    (h1 : ∀ a b b' c, b ≠ b' → f a b c ≠ f a b' c)
    (h2 : ∀ a b c c', c ≠ c' → f a b c ≠ f a b c') :
    Detects (CheckCode f) SingleError := by
  intro w w' hw hw' ⟨i, hne, hsame⟩
  unfold CheckCode at hw hw'
  rcases fin4_cases i with rfl | rfl | rfl | rfl
  · rw [hsame 1 (by decide), hsame 2 (by decide), hsame 3 (by decide)] at hw'
    exact h0 _ _ _ _ (Ne.symm hne) (hw.symm.trans hw')
  · rw [hsame 0 (by decide), hsame 2 (by decide), hsame 3 (by decide)] at hw'
    exact h1 _ _ _ _ (Ne.symm hne) (hw.symm.trans hw')
  · rw [hsame 0 (by decide), hsame 1 (by decide), hsame 3 (by decide)] at hw'
    exact h2 _ _ _ _ (Ne.symm hne) (hw.symm.trans hw')
  · rw [hsame 0 (by decide), hsame 1 (by decide), hsame 2 (by decide)] at hw'
    exact hne (hw'.trans hw.symm)

theorem detects_transposition
    (h01 : ∀ a b c, a ≠ b → f a b c ≠ f b a c)
    (h12 : ∀ a b c, b ≠ c → f a b c ≠ f a c b)
    (h23 : ∀ a b c, f a b c ≠ c → f a b (f a b c) ≠ c) :
    Detects (CheckCode f) Transposition := by
  intro w w' hw hw' ⟨i, j, hij, hneq, hi, hj, hrest⟩
  unfold CheckCode at hw hw'
  rcases adj4_cases i j hij with ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩
  · rw [hi, hj, hrest 2 (by decide) (by decide), hrest 3 (by decide) (by decide)] at hw'
    exact h01 _ _ _ hneq (hw.symm.trans hw')
  · rw [hi, hj, hrest 0 (by decide) (by decide), hrest 3 (by decide) (by decide)] at hw'
    exact h12 _ _ _ hneq (hw.symm.trans hw')
  · rw [hj, hi, hrest 0 (by decide) (by decide), hrest 1 (by decide) (by decide)] at hw'
    have hc : f (w 0) (w 1) (w 2) ≠ w 2 := by
      rw [← hw]; exact Ne.symm hneq
    exact h23 _ _ _ hc (by rw [← hw]; exact hw'.symm)

theorem detects_twin
    (h01 : ∀ a b c, a ≠ b → f a a c ≠ f b b c)
    (h12 : ∀ a b c, b ≠ c → f a b b ≠ f a c c)
    (h23 : ∀ a b c d, f a b c = c → f a b d = d → c = d) :
    Detects (CheckCode f) TwinError := by
  intro w w' hw hw' ⟨i, j, hij, htw, htw', hne, hrest⟩
  unfold CheckCode at hw hw'
  rcases adj4_cases i j hij with ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩
  · rw [← htw] at hw
    rw [← htw', hrest 2 (by decide) (by decide), hrest 3 (by decide) (by decide)] at hw'
    exact h01 _ _ _ (Ne.symm hne) (hw.symm.trans hw')
  · rw [← htw] at hw
    rw [← htw', hrest 0 (by decide) (by decide), hrest 3 (by decide) (by decide)] at hw'
    exact h12 _ _ _ (Ne.symm hne) (hw.symm.trans hw')
  · rw [hrest 0 (by decide) (by decide), hrest 1 (by decide) (by decide)] at hw'
    exact hne (h23 _ _ _ _ (hw.symm.trans htw.symm) (hw'.symm.trans htw'.symm)).symm

end length4

section slices

variable {f : Fin q → Fin q → Fin q → Fin q} (a : Fin q)

theorem slice_detects_single
    (h1 : ∀ a b b' c, b ≠ b' → f a b c ≠ f a b' c)
    (h2 : ∀ a b c c', c ≠ c' → f a b c ≠ f a b c') :
    Detects (Slice f a) SingleError := by
  intro v v' hv hv' ⟨i, hne, hsame⟩
  unfold Slice at hv hv'
  rcases fin3_cases i with rfl | rfl | rfl
  · rw [hsame 1 (by decide), hsame 2 (by decide)] at hv'
    exact h1 _ _ _ _ (Ne.symm hne) (hv.symm.trans hv')
  · rw [hsame 0 (by decide), hsame 2 (by decide)] at hv'
    exact h2 _ _ _ _ (Ne.symm hne) (hv.symm.trans hv')
  · rw [hsame 0 (by decide), hsame 1 (by decide)] at hv'
    exact hne (hv'.trans hv.symm)

theorem slice_detects_transposition
    (h12 : ∀ a b c, b ≠ c → f a b c ≠ f a c b)
    (h23 : ∀ a b c, f a b c ≠ c → f a b (f a b c) ≠ c) :
    Detects (Slice f a) Transposition := by
  intro v v' hv hv' ⟨i, j, hij, hneq, hi, hj, hrest⟩
  unfold Slice at hv hv'
  rcases adj3_cases i j hij with ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩
  · rw [hi, hj, hrest 2 (by decide) (by decide)] at hv'
    exact h12 _ _ _ hneq (hv.symm.trans hv')
  · rw [hj, hi, hrest 0 (by decide) (by decide)] at hv'
    have hc : f a (v 0) (v 1) ≠ v 1 := by
      rw [← hv]; exact Ne.symm hneq
    exact h23 _ _ _ hc (by rw [← hv]; exact hv'.symm)

theorem slice_detects_twin
    (h12 : ∀ a b c, b ≠ c → f a b b ≠ f a c c)
    (h23 : ∀ a b c d, f a b c = c → f a b d = d → c = d) :
    Detects (Slice f a) TwinError := by
  intro v v' hv hv' ⟨i, j, hij, htw, htw', hne, hrest⟩
  unfold Slice at hv hv'
  rcases adj3_cases i j hij with ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩
  · rw [← htw] at hv
    rw [← htw', hrest 2 (by decide) (by decide)] at hv'
    exact h12 _ _ _ (Ne.symm hne) (hv.symm.trans hv')
  · rw [hrest 0 (by decide) (by decide)] at hv'
    exact hne (h23 _ _ _ _ (hv.symm.trans htw.symm) (hv'.symm.trans htw'.symm)).symm

/-- Slices for different first digits share no word. -/
theorem slices_disjoint (h0 : ∀ a a' b c, a ≠ a' → f a b c ≠ f a' b c) :
    ∀ a a' (v : Word q 3), Slice f a v → Slice f a' v → a = a' := by
  intro a a' v hv hv'
  unfold Slice at hv hv'
  match decEq a a' with
  | isTrue h => exact h
  | isFalse hne => exact absurd (hv.symm.trans hv') (h0 _ _ _ _ hne)

/-- If every check digit occurs for every `b c`, the slices cover all words of length 3. -/
theorem slices_cover (hs : ∀ b c d, ∃ a, f a b c = d) : ∀ v : Word q 3, ∃ a, Slice f a v := by
  intro v
  obtain ⟨a, ha⟩ := hs (v 0) (v 1) (v 2)
  exact ⟨a, ha.symm⟩

end slices

end Checkdigit
