import Locarr.Spec

/-!
A checker for (1bar, 2)-locating arrays and its soundness proof.

`check N k v A` computes the row set of every interaction as a bitmask (bit `i` = row `i`),
then asks that no mask is zero (covering) and that the masks are pairwise different
(locating). `check_sound` turns `check N k v A = true` into `IsLA N k v A`, so a concrete
array is proved locating by `decide +kernel` on the checker: the Lean kernel itself runs it.
-/

namespace Locarr

/-- `Shows` as a `Bool`. -/
def showsB (r : List Nat) (t : Inter) : Bool :=
  r.getD t.a 0 == t.u && r.getD t.b 0 == t.w

theorem showsB_iff (r : List Nat) (t : Inter) : showsB r t = true ↔ Shows r t := by
  simp [showsB, Shows]

/-- The row set of `t` in `A` as a bitmask: bit `i` is set iff row `i` shows `t`. -/
def mask : List (List Nat) → Inter → Nat
  | [], _ => 0
  | r :: rs, t => (if showsB r t then 1 else 0) + 2 * mask rs t

/-- Every interaction of `k` columns with `v` symbols each (`a < b`). -/
def inters (k v : Nat) : List Inter :=
  (List.range k).flatMap fun a => (List.range k).flatMap fun b =>
    if a < b then (List.range v).flatMap fun u => (List.range v).map fun w => ⟨a, b, u, w⟩
    else []

/-- The checker: shape, symbols, covering (no zero mask) and locating (distinct masks). -/
def check (N k v : Nat) (A : List (List Nat)) : Bool :=
  A.length == N && A.all (fun r => r.length == k && r.all (· < v)) &&
    ((inters k v).map (mask A)).all (· != 0) && decide ((inters k v).map (mask A)).Nodup

theorem mem_inters {k v : Nat} {t : Inter} (h : t.Valid k v) : t ∈ inters k v := by
  obtain ⟨hab, hbk, hu, hw⟩ := h
  simp only [inters, List.mem_flatMap, List.mem_range]
  refine ⟨t.a, by omega, t.b, hbk, ?_⟩
  simp only [hab, ↓reduceIte, List.mem_flatMap, List.mem_map, List.mem_range]
  exact ⟨t.u, hu, t.w, hw, rfl⟩

/-- A mask is zero when no row shows the interaction. -/
theorem mask_eq_zero {t : Inter} :
    ∀ {A : List (List Nat)}, (∀ i, i < A.length → ¬ Shows (A.getD i []) t) → mask A t = 0
  | [], _ => rfl
  | r :: rs, h => by
    have h0 : showsB r t = false := by
      cases hb : showsB r t with
      | false => rfl
      | true => exact absurd ((showsB_iff r t).1 hb) (by simpa using h 0 (by simp))
    have hrs : mask rs t = 0 :=
      mask_eq_zero (fun i hi => by simpa using h (i + 1) (by simp; omega))
    simp [mask, h0, hrs]

/-- Two interactions shown by the same rows have the same mask. -/
theorem mask_eq_of {t s : Inter} :
    ∀ {A : List (List Nat)},
      (∀ i, i < A.length → (Shows (A.getD i []) t ↔ Shows (A.getD i []) s)) →
      mask A t = mask A s
  | [], _ => rfl
  | r :: rs, h => by
    have h0 : showsB r t = showsB r s := by
      rw [Bool.eq_iff_iff, showsB_iff, showsB_iff]
      simpa using h 0 (by simp)
    have hrs : mask rs t = mask rs s :=
      mask_eq_of (fun i hi => by simpa using h (i + 1) (by simp; omega))
    simp only [mask, h0, hrs]

/-- A function that is injective on a list's image when the mapped list has no duplicates. -/
theorem inj_of_nodup_map {f : Inter → Nat} :
    ∀ {l : List Inter}, (l.map f).Nodup → ∀ {x y : Inter}, x ∈ l → y ∈ l → f x = f y → x = y
  | [], _, _, _, hx, _, _ => by simp at hx
  | z :: l, h, x, y, hx, hy, hxy => by
    rw [List.map_cons, List.nodup_cons] at h
    obtain ⟨hz, hl⟩ := h
    rcases List.mem_cons.1 hx with hxz | hxl <;> rcases List.mem_cons.1 hy with hyz | hyl
    · exact hxz.trans hyz.symm
    · subst hxz
      exact absurd (List.mem_map.2 ⟨y, hyl, hxy.symm⟩) hz
    · subst hyz
      exact absurd (List.mem_map.2 ⟨x, hxl, hxy⟩) hz
    · exact inj_of_nodup_map hl hxl hyl hxy

theorem check_sound {N k v : Nat} {A : List (List Nat)} (h : check N k v A = true) :
    IsLA N k v A := by
  simp only [check, Bool.and_eq_true, beq_iff_eq, List.all_eq_true, decide_eq_true_eq] at h
  obtain ⟨⟨⟨hlen, hrows⟩, hnz⟩, hnd⟩ := h
  have hnz' : ∀ t, t.Valid k v → mask A t ≠ 0 := fun t ht => by
    have := hnz _ (List.mem_map.2 ⟨t, mem_inters ht, rfl⟩)
    simpa using this
  refine ⟨hlen, ?_, ?_⟩
  · intro r hr
    obtain ⟨hk, hv⟩ := hrows r hr
    refine ⟨by simpa using hk, fun c hc => ?_⟩
    have hc' : c < r.length := by omega
    have := hv r[c] (List.getElem_mem hc')
    simpa [List.getD_eq_getElem?_getD, hc'] using this
  · intro T₁ T₂ h₁ h₂ hrho
    have hrho' : ∀ i, i < A.length → (InRho A T₁ i ↔ InRho A T₂ i) :=
      fun i hi => hrho i (hlen ▸ hi)
    cases T₁ with
    | none =>
      cases T₂ with
      | none => rfl
      | some s =>
        exact absurd (mask_eq_zero (fun i hi hs => (hrho' i hi).2 hs)) (hnz' s (h₂ s rfl))
    | some t =>
      cases T₂ with
      | none =>
        exact absurd (mask_eq_zero (fun i hi ht => (hrho' i hi).1 ht)) (hnz' t (h₁ t rfl))
      | some s =>
        have hm : mask A t = mask A s := mask_eq_of (fun i hi => hrho' i hi)
        rw [inj_of_nodup_map hnd (mem_inters (h₁ t rfl)) (mem_inters (h₂ s rfl)) hm]

end Locarr
