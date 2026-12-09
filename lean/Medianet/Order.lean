import Medianet.Program

/-!
# Ranks, sorting, and the 0-1 principle

`α` is any type with a decidable linear order whose `min` and `max` are lawful (core's
`Std.IsLinearOrder`, `Std.LawfulOrderMin`, `Std.LawfulOrderMax`; `Nat`, `Int`, the fixed-width
integer types and others have instances).

* `IsRank xs r m`: at most `r` inputs are below `m` and at most `n - 1 - r` are above it.
* `IsRank.eq_sort`: then `m` is element `r` of the sorted input (`sort xs`, core's
  `List.mergeSort`).
* `rank_of_bool` (the 0-1 principle, per input vector): if a program gives the right answer on
  every *monotone 0-1 image* `xs.map f` of the input, it gives the right answer on `xs`.
-/

namespace Medianet

/-- `sort xs`: the input in ascending order (core's stable merge sort). -/
def sort {α : Type} [LE α] [DecidableLE α] (xs : List α) : List α :=
  xs.mergeSort (fun a b => decide (a ≤ b))

/-- What a 0-1 vector `bs` of `n` entries must produce for the given ranks: output rank `r`
is `true` iff at least `n - r` entries are `true`. -/
def want01 (n : Nat) (ranks : List Nat) (bs : List Bool) : List Bool :=
  ranks.map (fun r => decide (n - r ≤ bs.count true))

/-- `&&` and `||`: min and max on `Bool` (`false < true`). -/
def runBool (p : Program) (bs : List Bool) (d : Bool) : List Bool :=
  run (· && ·) (· || ·) p bs d

section Counting
variable {β : Type}

theorem le_countP_of_prefix (p : β → Bool) :
    ∀ (l : List β) (k : Nat), k ≤ l.length →
      (∀ j (hj : j < l.length), j < k → p l[j] = true) → k ≤ l.countP p
  | [], k, hk, _ => by simp at hk; omega
  | a :: l, 0, _, _ => Nat.zero_le _
  | a :: l, k + 1, hk, h => by
    have ha : p a = true := h 0 (by simp) (by omega)
    have := le_countP_of_prefix p l k (by simp at hk; omega)
      (fun j hj hjk => h (j + 1) (by simp; omega) (by omega))
    simp [ha]; omega

theorem le_countP_of_suffix (p : β → Bool) :
    ∀ (l : List β) (k : Nat),
      (∀ j (hj : j < l.length), k ≤ j → p l[j] = true) → l.length - k ≤ l.countP p
  | [], _, _ => by simp
  | a :: l, 0, h => by
    have ha : p a = true := h 0 (by simp) (by omega)
    have := le_countP_of_suffix p l 0 (fun j hj _ => h (j + 1) (by simp; omega) (by omega))
    simp [ha]; omega
  | a :: l, k + 1, h => by
    have := le_countP_of_suffix p l k (fun j hj hkj => h (j + 1) (by simp; omega) (by omega))
    have h2 : l.countP p ≤ (a :: l).countP p := by
      simp [List.countP_cons]
    simp; omega

end Counting

theorem count_true_map {α : Type} (f : α → Bool) (xs : List α) :
    (xs.map f).count true = xs.countP f := by
  simp only [List.count_eq_countP, List.countP_map]
  apply List.countP_congr; intro x _; simp

section Order
variable {α : Type} [LE α] [Std.IsLinearOrder α]

theorem le_refl' (a : α) : a ≤ a := Std.IsPreorder.le_refl a
theorem le_trans' {a b c : α} : a ≤ b → b ≤ c → a ≤ c := Std.IsPreorder.le_trans a b c
theorem le_antisymm' {a b : α} : a ≤ b → b ≤ a → a = b := Std.IsPartialOrder.le_antisymm a b
theorem le_total' (a b : α) : a ≤ b ∨ b ≤ a := Std.IsLinearPreorder.le_total a b

section MinMax
variable [Min α] [Max α] [Std.LawfulOrderMin α] [Std.LawfulOrderMax α]

omit [Max α] [Std.LawfulOrderMax α] in
theorem min_le_left' (a b : α) : min a b ≤ a :=
  ((Std.LawfulOrderInf.le_min_iff (min a b) a b).1 (le_refl' _)).1
omit [Max α] [Std.LawfulOrderMax α] in
theorem min_le_right' (a b : α) : min a b ≤ b :=
  ((Std.LawfulOrderInf.le_min_iff (min a b) a b).1 (le_refl' _)).2
omit [Min α] [Std.LawfulOrderMin α] in
theorem le_max_left' (a b : α) : a ≤ max a b :=
  ((Std.LawfulOrderSup.max_le_iff a b (max a b)).1 (le_refl' _)).1
omit [Min α] [Std.LawfulOrderMin α] in
theorem le_max_right' (a b : α) : b ≤ max a b :=
  ((Std.LawfulOrderSup.max_le_iff a b (max a b)).1 (le_refl' _)).2

end MinMax

/-- A monotone map to `Bool` (`false < true`). -/
def Mono (f : α → Bool) : Prop := ∀ a b, a ≤ b → f a = true → f b = true

section MinMax
variable [Min α] [Max α] [Std.LawfulOrderMin α] [Std.LawfulOrderMax α]

omit [Max α] [Std.LawfulOrderMax α] in
theorem Mono.map_min {f : α → Bool} (hf : Mono f) (a b : α) : f (min a b) = (f a && f b) := by
  rcases Std.MinEqOr.min_eq_or a b with h | h
  · rw [h]
    cases hfa : f a
    · rfl
    · have : a ≤ b := h ▸ min_le_right' a b
      simp [hf a b this hfa]
  · rw [h]
    cases hfb : f b
    · simp
    · have : b ≤ a := h ▸ min_le_left' a b
      simp [hf b a this hfb]

omit [Min α] [Std.LawfulOrderMin α] in
theorem Mono.map_max {f : α → Bool} (hf : Mono f) (a b : α) : f (max a b) = (f a || f b) := by
  rcases Std.MaxEqOr.max_eq_or a b with h | h
  · rw [h]
    cases hfb : f b
    · simp
    · have : b ≤ a := h ▸ le_max_right' a b
      simp [hf b a this hfb]
  · rw [h]
    cases hfa : f a
    · simp
    · have : a ≤ b := h ▸ le_max_left' a b
      simp [hf a b this hfa]

/-- A min/max program commutes with every monotone map to `Bool`. -/
theorem Mono.run {f : α → Bool} (hf : Mono f) (p : Program) (xs : List α) (d : α) :
    (run min max p xs d).map f = runBool p (xs.map f) (f d) :=
  run_map f hf.map_min hf.map_max p xs d

end MinMax

variable [DecidableLE α]

/-- `m` has rank `r` in `xs`: at most `r` entries are below `m` and at most
`xs.length - 1 - r` are above it. -/
def IsRank (xs : List α) (r : Nat) (m : α) : Prop :=
  xs.countP (fun x => !decide (m ≤ x)) ≤ r ∧
    xs.countP (fun x => !decide (x ≤ m)) + r + 1 ≤ xs.length

omit [Std.IsLinearOrder α] in
theorem IsRank.perm {xs ys : List α} (h : xs.Perm ys) {r : Nat} {m : α} (hr : IsRank xs r m) :
    IsRank ys r m := by
  unfold IsRank at *
  rw [← h.countP_eq, ← h.countP_eq, ← h.length_eq]
  exact hr

omit [Std.IsLinearOrder α] in
theorem length_sort (xs : List α) : (sort xs).length = xs.length := by
  simp [sort]

omit [Std.IsLinearOrder α] in
theorem sort_perm (xs : List α) : (sort xs).Perm xs := List.mergeSort_perm _ _

theorem sort_pairwise (xs : List α) : (sort xs).Pairwise (fun a b => decide (a ≤ b) = true) :=
  List.pairwise_mergeSort
    (fun a b c hab hbc => by simp at *; exact le_trans' hab hbc)
    (fun a b => by rcases le_total' a b with h | h <;> simp [h])
    xs

/-- A rank-`r` element is element `r` of the sorted input. -/
theorem IsRank.eq_sort {xs : List α} {r : Nat} {m : α} (h : IsRank xs r m)
    (hr : r < xs.length) : (sort xs)[r]'(by rw [length_sort]; exact hr) = m := by
  have hl := length_sort xs
  have hperm := sort_perm xs
  have hsorted := List.pairwise_iff_getElem.1 (sort_pairwise xs)
  have hr' : r < (sort xs).length := by rw [hl]; exact hr
  generalize hy : (sort xs)[r]'hr' = y
  -- at least `r + 1` entries are `≤ y`, at least `n - r` are `≥ y`
  have hle : r + 1 ≤ (sort xs).countP (fun x => decide (x ≤ y)) := by
    apply le_countP_of_prefix _ _ _ (by omega)
    intro j hj hjr
    rw [← hy]
    by_cases hjr' : j = r
    · subst hjr'; simp
    · exact hsorted j r hj hr' (by omega)
  have hge : (sort xs).length - r ≤ (sort xs).countP (fun x => decide (y ≤ x)) := by
    apply le_countP_of_suffix
    intro j hj hrj
    rw [← hy]
    by_cases hjr' : j = r
    · subst hjr'; simp
    · exact hsorted r j hr' hj (by omega)
  rw [hperm.countP_eq] at hle hge
  rw [hl] at hge
  apply le_antisymm'
  · -- y ≤ m: otherwise every `x ≥ y` lies above `m`
    apply Classical.byContradiction
    intro hym
    have : xs.countP (fun x => decide (y ≤ x)) ≤ xs.countP (fun x => !decide (x ≤ m)) := by
      apply List.countP_mono_left
      intro x _ hx
      simp only [decide_eq_true_eq, Bool.not_eq_eq_eq_not, Bool.not_true,
        decide_eq_false_iff_not] at hx ⊢
      exact fun hxm => hym (le_trans' hx hxm)
    have := h.2
    omega
  · -- m ≤ y: otherwise every `x ≤ y` lies below `m`
    apply Classical.byContradiction
    intro hmy
    have : xs.countP (fun x => decide (x ≤ y)) ≤ xs.countP (fun x => !decide (m ≤ x)) := by
      apply List.countP_mono_left
      intro x _ hx
      simp only [decide_eq_true_eq, Bool.not_eq_eq_eq_not, Bool.not_true,
        decide_eq_false_iff_not] at hx ⊢
      exact fun hmx => hmy (le_trans' hmx hx)
    have := h.1
    omega

section MinMax
variable [Min α] [Max α] [Std.LawfulOrderMin α] [Std.LawfulOrderMax α]

/-- **The 0-1 principle**, for one input vector. If the program returns `want01` on every
monotone 0-1 image of `xs`, then output `i` has rank `ranks[i]` in `xs`. -/
theorem rank_of_bool (p : Program) (ranks : List Nat) (xs : List α) (d : α)
    (hB : ∀ f : α → Bool, Mono f →
      runBool p (xs.map f) (f d) = want01 xs.length ranks (xs.map f)) :
    (run min max p xs d).length = ranks.length ∧
      ∀ i (hi : i < (run min max p xs d).length) (hr : i < ranks.length),
        IsRank xs ranks[i] (run min max p xs d)[i] := by
  have hlen : (run min max p xs d).length = ranks.length := by
    have h1 := hB (fun _ => true) (fun _ _ _ h => h)
    have h2 := congrArg List.length h1
    simp only [runBool, length_run, want01, List.length_map] at h2
    rw [length_run]; exact h2
  refine ⟨hlen, ?_⟩
  intro i hi hr
  generalize hm : (run min max p xs d)[i] = m
  -- f = (m ≤ ·): `f m = true`, so at least `n - r` entries are `≥ m`
  have hf : Mono (fun v => decide (m ≤ v)) := by
    intro a b hab ha; simp at ha ⊢; exact le_trans' ha hab
  have e1 := congrArg (fun l => l[i]?) ((hf.run p xs d).trans (hB _ hf))
  simp only [List.getElem?_map, want01, List.getElem?_eq_getElem hi,
    List.getElem?_eq_getElem hr, hm, le_refl', decide_true, Option.map_some,
    Option.some.injEq] at e1
  rw [count_true_map] at e1
  have e1 := of_decide_eq_true e1.symm
  -- g = (m < ·): `g m = false`, so fewer than `n - r` entries are `> m`
  have hg : Mono (fun v => !decide (v ≤ m)) := by
    intro a b hab ha
    simp only [Bool.not_eq_eq_eq_not, Bool.not_true, decide_eq_false_iff_not] at ha ⊢
    exact fun hbm => ha (le_trans' hab hbm)
  have e2 := congrArg (fun l => l[i]?) ((hg.run p xs d).trans (hB _ hg))
  simp only [List.getElem?_map, want01, List.getElem?_eq_getElem hi,
    List.getElem?_eq_getElem hr, hm, le_refl', decide_true, Bool.not_true, Option.map_some,
    Option.some.injEq] at e2
  rw [count_true_map] at e2
  have e2 : ¬ (xs.length - ranks[i] ≤ xs.countP (fun v => !decide (v ≤ m))) :=
    of_decide_eq_false e2.symm
  have hsplit := List.length_eq_countP_add_countP (fun v => decide (m ≤ v)) (l := xs)
  have hneg : xs.countP (fun a => ¬ (decide (m ≤ a)) = true) =
      xs.countP (fun x => !decide (m ≤ x)) := by
    apply List.countP_congr; intro x _; simp
  constructor <;> omega

end MinMax

end Order

end Medianet
