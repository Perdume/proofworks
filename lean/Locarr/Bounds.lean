import Locarr.Spec

/-!
Monotonicity of locating arrays, used to turn one array and one non-existence result into
exact values.

* more rows: appending any well-formed row to an LA(N; k, v) gives an LA(N + 1; k, v), so an
  array with `M` rows gives one with `N ≥ M` rows (`laExists_of_le`);
* fewer columns: keeping the first `k'` columns of an LA(N; k, v) gives an LA(N; k', v)
  (`isLA_take`);
* `laNumberIs_of`: an LA(N; k, v) plus "no LA(N - 1; k, v)" is `LANumberIs k v N`.
-/

namespace Locarr

theorem getD_append_of_lt {A : List (List Nat)} {r : List Nat} {i : Nat} (hi : i < A.length) :
    (A ++ [r]).getD i [] = A.getD i [] := by
  simp [List.getD_eq_getElem?_getD, List.getElem?_append_left hi]

/-- Appending a well-formed row keeps a locating array. -/
theorem isLA_append {N k v : Nat} {A : List (List Nat)} {r : List Nat} (hA : IsLA N k v A)
    (hr : r.length = k ∧ ∀ c, c < k → r.getD c 0 < v) : IsLA (N + 1) k v (A ++ [r]) := by
  obtain ⟨hlen, hrows, hloc⟩ := hA
  refine ⟨by simp [hlen], ?_, ?_⟩
  · intro r' hr'
    rcases List.mem_append.1 hr' with h | h
    · exact hrows r' h
    · simp only [List.mem_singleton] at h
      exact h ▸ hr
  · intro T₁ T₂ h₁ h₂ hrho
    refine hloc T₁ T₂ h₁ h₂ (fun i hi => ?_)
    have hi' : i < A.length := hlen ▸ hi
    have key : ∀ T, InRho (A ++ [r]) T i ↔ InRho A T i := fun T => by
      cases T with
      | none => exact Iff.rfl
      | some t => simp only [InRho, getD_append_of_lt hi']
    rw [← key T₁, ← key T₂]
    exact hrho i (by omega)

/-- Padding with all-zero rows keeps a locating array. -/
theorem laExists_add {M k v : Nat} (h : LAExists M k v) (hv : 0 < v) :
    ∀ d, LAExists (M + d) k v
  | 0 => h
  | d + 1 => by
    obtain ⟨B, hB⟩ := laExists_add h hv d
    refine ⟨B ++ [List.replicate k 0], isLA_append hB ⟨by simp, fun c hc => ?_⟩⟩
    simp [List.getD_eq_getElem?_getD, hc, hv]

/-- An array with `M` rows gives one with any `N ≥ M` rows. -/
theorem laExists_of_le {M N k v : Nat} (h : LAExists M k v) (hMN : M ≤ N) (hv : 0 < v) :
    LAExists N k v := by
  obtain ⟨d, rfl⟩ := Nat.exists_eq_add_of_le hMN
  exact laExists_add h hv d

theorem getD_take_of_lt {r : List Nat} {c k' : Nat} (hc : c < k') :
    (r.take k').getD c 0 = r.getD c 0 := by
  simp [List.getD_eq_getElem?_getD, hc]

theorem getD_map_take {A : List (List Nat)} {k' i : Nat} :
    (A.map (·.take k')).getD i [] = (A.getD i []).take k' := by
  simp only [List.getD_eq_getElem?_getD, List.getElem?_map]
  cases A[i]? <;> simp

/-- Keeping the first `k'` columns keeps a locating array. -/
theorem isLA_take {N k k' v : Nat} {A : List (List Nat)} (hA : IsLA N k v A) (hk : k' ≤ k) :
    IsLA N k' v (A.map (·.take k')) := by
  obtain ⟨hlen, hrows, hloc⟩ := hA
  refine ⟨by simp [hlen], ?_, ?_⟩
  · intro r' hr'
    obtain ⟨r, hr, rfl⟩ := List.mem_map.1 hr'
    obtain ⟨hrk, hrv⟩ := hrows r hr
    refine ⟨by simp [hrk]; omega, fun c hc => ?_⟩
    rw [getD_take_of_lt hc]
    exact hrv c (by omega)
  · intro T₁ T₂ h₁ h₂ hrho
    have lift : ∀ T : Option Inter, (∀ t, T = some t → t.Valid k' v) →
        (∀ t, T = some t → t.Valid k v) := fun T hT t ht => by
      obtain ⟨h1, h2, h3, h4⟩ := hT t ht
      exact ⟨h1, by omega, h3, h4⟩
    have same : ∀ T : Option Inter, (∀ t, T = some t → t.Valid k' v) → ∀ i,
        (InRho (A.map (·.take k')) T i ↔ InRho A T i) := fun T hT i => by
      cases T with
      | none => simp [InRho]
      | some t =>
        obtain ⟨h1, h2, _, _⟩ := hT t rfl
        simp only [InRho, Shows, getD_map_take, getD_take_of_lt (show t.a < k' by omega),
          getD_take_of_lt h2]
    refine hloc T₁ T₂ (lift T₁ h₁) (lift T₂ h₂) (fun i hi => ?_)
    rw [← same T₁ h₁ i, ← same T₂ h₂ i]
    exact hrho i hi

theorem laExists_take {N k k' v : Nat} (h : LAExists N k v) (hk : k' ≤ k) :
    LAExists N k' v := by
  obtain ⟨_, hA⟩ := h
  exact ⟨_, isLA_take hA hk⟩

/-- One array with `N` rows and the absence of arrays with `N - 1` rows pin down the
locating array number. -/
theorem laNumberIs_of {N k v : Nat} (hex : LAExists N k v) (hno : ¬ LAExists (N - 1) k v)
    (hv : 0 < v) : LANumberIs k v N := by
  refine ⟨hex, fun M A hA => ?_⟩
  refine Nat.le_of_not_lt (fun hM => hno ?_)
  exact laExists_of_le ⟨A, hA⟩ (by omega) hv

end Locarr
