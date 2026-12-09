import Covarr.Lower.Normal

/-!
Monotonicity of covering arrays, used to turn single SAT results into exact values.

* more rows: a CA(M; t, k, v) padded with copies of a row is a CA(N; t, k, v) for `N ≥ M`;
* fewer columns: dropping the last columns of a CA(N; t, k, v) leaves a CA(N; t, k', v)
  for `k' ≤ k`;
* `canNumberIs_of`: an array with `N` rows plus "no array with `N - 1` rows" is
  `CANumberIs t k v N`.
-/

namespace Covarr

/-- A covering array with `t ≤ k` and at least one symbol has a row. -/
theorem ne_nil_of_isCA {t k v : Nat} {A : List (List Nat)} (hA : IsCA t (List.replicate k v) A)
    (htk : t ≤ k) (hv : 0 < v) : A ≠ [] := by
  intro hnil
  obtain ⟨r, hr, _⟩ := hA.2 (List.range t) (List.replicate t 0) (by simp)
    List.pairwise_lt_range (fun c hc => by simp at hc ⊢; omega) (by simp)
    (fun j hj => by
      rw [getD_replicate_of_lt t 0 0 hj, getD_replicate_of_lt k v 0 (by
        rw [getD_map_range' j t hj]; omega)]
      exact hv)
  simp [hnil] at hr
where
  getD_map_range' (j t : Nat) (hj : j < t) : (List.range t).getD j 0 = j := by
    simp [List.getD_eq_getElem?_getD, hj]

/-- Padding with copies of an existing row keeps a covering array. -/
theorem caExists_of_le {M N t k v : Nat} (h : CAExists M t k v) (hMN : M ≤ N) (htk : t ≤ k)
    (hv : 0 < v) : CAExists N t k v := by
  obtain ⟨A, hlen, hA⟩ := h
  have hne := ne_nil_of_isCA hA htk hv
  obtain ⟨r0, rs, rfl⟩ : ∃ r0 rs, A = r0 :: rs := by
    cases A with
    | nil => exact absurd rfl hne
    | cons r0 rs => exact ⟨r0, rs, rfl⟩
  refine ⟨(r0 :: rs) ++ List.replicate (N - M) r0, by simp at hlen ⊢; omega, ?_, ?_⟩
  · intro r hr
    simp only [List.mem_append, List.mem_replicate] at hr
    rcases hr with hr | ⟨_, hr⟩
    · exact hA.1 r hr
    · subst hr
      exact hA.1 _ List.mem_cons_self
  · intro cols x h1 h2 h3 h4 h5
    obtain ⟨r, hr, hm⟩ := hA.2 cols x h1 h2 h3 h4 h5
    exact ⟨r, List.mem_append_left _ hr, hm⟩

/-- Dropping the last column keeps a covering array. -/
theorem caExists_drop {N t k v : Nat} (h : CAExists N t (k + 1) v) : CAExists N t k v := by
  obtain ⟨A, hlen, hrows, hcov⟩ := h
  have hrowk : ∀ r ∈ A, r.length = k + 1 := fun r hr => by simpa using (hrows r hr).1
  have htake : ∀ r ∈ A, ∀ c, c < k → (r.take k).getD c 0 = r.getD c 0 := by
    intro r _ c hc
    simp [List.getD_eq_getElem?_getD, hc]
  refine ⟨A.map (·.take k), by simp [hlen], ?_, ?_⟩
  · intro r' hr'
    simp only [List.mem_map] at hr'
    obtain ⟨r, hr, rfl⟩ := hr'
    refine ⟨by simp [hrowk r hr], fun c hc => ?_⟩
    simp only [List.length_replicate] at hc
    rw [htake r hr c hc, getD_replicate_of_lt k v 0 hc]
    have := (hrows r hr).2 c (by simp; omega)
    rwa [getD_replicate_of_lt (k + 1) v 0 (by omega)] at this
  · intro cols x hcl hpw hcols hxl hx
    simp only [List.length_replicate] at hcols
    have hcj : ∀ j, j < t → cols.getD j 0 < k := fun j hj => hcols _ (getD_mem' _ (by omega))
    obtain ⟨r, hr, hm⟩ := hcov cols x hcl hpw (fun c hc => by simp; have := hcols c hc; omega) hxl
      (fun j hj => by
        have := hx j hj
        rw [getD_replicate_of_lt k v 0 (hcj j hj)] at this
        rw [getD_replicate_of_lt (k + 1) v 0 (by have := hcj j hj; omega)]
        exact this)
    refine ⟨r.take k, List.mem_map.mpr ⟨r, hr, rfl⟩, fun j hj => ?_⟩
    rw [htake r hr _ (hcj j hj)]
    exact hm j hj

/-- Dropping columns keeps a covering array. -/
theorem caExists_of_ge_cols {N t k k' v : Nat} (h : CAExists N t k v) (hk : k' ≤ k) :
    CAExists N t k' v := by
  obtain ⟨d, rfl⟩ := Nat.exists_eq_add_of_le hk
  induction d with
  | zero => exact h
  | succ d ih => exact ih (caExists_drop h) (Nat.le_add_right _ _)

/-- An array with `N` rows and none with `N - 1` rows: `CAN(t, k, v) = N`. -/
theorem canNumberIs_of {N t k v : Nat} (hex : CAExists N t k v) (hno : ¬ CAExists (N - 1) t k v)
    (htk : t ≤ k) (hv : 0 < v) : CANumberIs t k v N := by
  refine ⟨hex, fun M A hA => ?_⟩
  apply Classical.byContradiction
  intro hlt
  exact hno (caExists_of_le ⟨A, hA⟩ (by omega) htk hv)

end Covarr
