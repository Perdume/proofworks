import Medianet.Proofs

/-!
# The median filters

Readable consequences of `Medianet.Proofs`, for any lawfully ordered type `α` (for instance
`UInt8`, `UInt16`, `Int16`, `UInt32`, `Int32`, `Nat`, `Int`):

* the median networks return element `n / 2` of the sorted window (`median9_eq`, ...),
* the column sorts sort (`sort7_eq`, ...),
* **the separable filters** (`Method::Auto` for 3x3, 5x5 and 7x7: sort every column of the
  window, then run the selection kernel on the sorted columns) return the median of the whole
  window, for every window (`separable3x3_eq`, `separable5x5_eq`, `separable7x7_eq`).

`d` is the value the non-input registers start with; the results do not depend on it.
-/

namespace Medianet

section
variable {α : Type} [LE α] [DecidableLE α] [Min α] [Max α] [Std.IsLinearOrder α]
  [Std.LawfulOrderMin α] [Std.LawfulOrderMax α]

omit [LE α] [DecidableLE α] [Min α] [Max α] [Std.IsLinearOrder α] [Std.LawfulOrderMin α]
  [Std.LawfulOrderMax α] in
theorem map_range_getD (l : List α) (d : α) :
    (List.range l.length).map (fun r => l.getD r d) = l := by
  apply List.ext_getElem
  · simp
  · intro i h1 h2
    simp [List.getD_eq_getElem?_getD, h2]

omit [Min α] [Max α] [Std.LawfulOrderMin α] [Std.LawfulOrderMax α] [Std.IsLinearOrder α] in
theorem flatten_map_sort_perm : ∀ cols : List (List α),
    (cols.map sort).flatten.Perm cols.flatten
  | [] => List.Perm.refl _
  | col :: cols => by
    simp only [List.map_cons, List.flatten_cons]
    exact (sort_perm col).append (flatten_map_sort_perm cols)

/-- A sorting network returns the sorted input. -/
theorem run_eq_sort {p : Program} {k : Nat} (h : checkProgram p k = true)
    (hspec : p.spec = .sort) (hpre : p.pre = .none) (xs : List α) (hlen : xs.length = p.n)
    (d : α) : run min max p xs d = sort xs := by
  have := correct_of_check h α xs hlen (by rw [hpre]; trivial) d
  rw [this, hspec, Spec.ranks?, ← hlen, ← length_sort xs, map_range_getD]

/-- A median network returns element `n / 2` of the sorted input. -/
theorem run_eq_median {p : Program} {k : Nat} (h : checkProgram p k = true)
    (hspec : p.spec = .median) (xs : List α) (hlen : xs.length = p.n) (hpre : p.pre.Holds xs)
    (d : α) : run min max p xs d = [(sort xs).getD (p.n / 2) d] := by
  have := correct_of_check h α xs hlen hpre d
  rw [this, hspec, Spec.ranks?]
  rfl

/-- One output of the separable filter: sort each column of the window with `colSort`, then
run `sel` on the sorted columns (column-major). -/
def separable (colSort sel : Program) (cols : List (List α)) (d : α) : List α :=
  run min max sel (cols.map (fun col => run min max colSort col d)).flatten d

/-- The separable filter returns the median of the whole window. -/
theorem separable_eq {colSort sel : Program} {kc ks c h : Nat}
    (hcs : checkProgram colSort kc = true) (hsel : checkProgram sel ks = true)
    (hcspec : colSort.spec = .sort) (hcpre : colSort.pre = .none) (hcn : colSort.n = h)
    (hsspec : sel.spec = .median) (hspre : sel.pre = .cols c h) (hsn : sel.n = c * h)
    (cols : List (List α)) (hC : cols.length = c) (hH : ∀ col ∈ cols, col.length = h)
    (d : α) :
    separable colSort sel cols d = [(sort cols.flatten).getD (sel.n / 2) d] := by
  have hcols : cols.map (fun col => run min max colSort col d) = cols.map sort := by
    apply List.map_congr_left
    intro col hcol
    exact run_eq_sort hcs hcspec hcpre col (by rw [hH col hcol, hcn]) d
  unfold separable
  rw [hcols]
  have hys : ∀ col ∈ cols.map sort, col.length = h ∧ col.Pairwise (· ≤ ·) := by
    intro col hcol
    simp only [List.mem_map] at hcol
    obtain ⟨col', hcol', rfl⟩ := hcol
    exact ⟨by rw [length_sort, hH col' hcol'],
      (sort_pairwise col').imp (fun hab => of_decide_eq_true hab)⟩
  have hlen : (cols.map sort).flatten.length = sel.n := by
    rw [length_flatten_const h _ (fun col hcol => (hys col hcol).1), List.length_map, hC, hsn]
  have hpre : sel.pre.Holds (cols.map sort).flatten := by
    rw [hspre]; exact ⟨cols.map sort, rfl, hys⟩
  obtain ⟨hl, hr⟩ := rank_of_check hsel _ hlen hpre d
  have hranks := ranks_lt_of_check hsel
  rw [hsspec, Spec.ranks?] at hl hr hranks
  have hlt : sel.n / 2 < cols.flatten.length := by
    have := hranks (sel.n / 2) (by simp)
    rw [← (flatten_map_sort_perm cols).length_eq, hlen]; exact this
  match hrun : run min max sel (cols.map sort).flatten d, hl with
  | [m], _ =>
    have hrank := hr 0 (by simp [hrun]) (by simp)
    simp only [hrun, List.getElem_cons_zero] at hrank
    have := (hrank.perm (flatten_map_sort_perm cols)).eq_sort hlt
    rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (by rw [length_sort]; exact hlt),
      Option.getD_some, this]

end

open Kernels

section
variable {α : Type} [LE α] [DecidableLE α] [Min α] [Max α] [Std.IsLinearOrder α]
  [Std.LawfulOrderMin α] [Std.LawfulOrderMax α]

theorem sort3_eq (xs : List α) (h : xs.length = 3) (d : α) : run min max sort3 xs d = sort xs :=
  run_eq_sort sort3_check rfl rfl xs h d
theorem sort5_eq (xs : List α) (h : xs.length = 5) (d : α) : run min max sort5 xs d = sort xs :=
  run_eq_sort sort5_check rfl rfl xs h d
theorem sort7_eq (xs : List α) (h : xs.length = 7) (d : α) : run min max sort7 xs d = sort xs :=
  run_eq_sort sort7_check rfl rfl xs h d

theorem median3_eq (xs : List α) (h : xs.length = 3) (d : α) :
    run min max median3 xs d = [(sort xs)[1]'(by simp [length_sort, h])] := by
  rw [run_eq_median median3_check rfl xs h trivial d]
  rw [show median3.n = 3 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, h]
theorem median5_eq (xs : List α) (h : xs.length = 5) (d : α) :
    run min max median5 xs d = [(sort xs)[2]'(by simp [length_sort, h])] := by
  rw [run_eq_median median5_check rfl xs h trivial d]
  rw [show median5.n = 5 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, h]
theorem median5_exact_eq (xs : List α) (h : xs.length = 5) (d : α) :
    run min max median5_exact xs d = [(sort xs)[2]'(by simp [length_sort, h])] := by
  rw [run_eq_median median5_exact_check rfl xs h trivial d]
  rw [show median5_exact.n = 5 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, h]
theorem median7_eq (xs : List α) (h : xs.length = 7) (d : α) :
    run min max median7 xs d = [(sort xs)[3]'(by simp [length_sort, h])] := by
  rw [run_eq_median median7_check rfl xs h trivial d]
  rw [show median7.n = 7 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, h]
/-- `Method::Direct`, 3x3: the median of the 9 window values. -/
theorem median9_eq (xs : List α) (h : xs.length = 9) (d : α) :
    run min max median9 xs d = [(sort xs)[4]'(by simp [length_sort, h])] := by
  rw [run_eq_median median9_check rfl xs h trivial d]
  rw [show median9.n = 9 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, h]
/-- `Method::Direct`, 5x5: the median of the 25 window values. -/
theorem median25_eq (xs : List α) (h : xs.length = 25) (d : α) :
    run min max median25 xs d = [(sort xs)[12]'(by simp [length_sort, h])] := by
  rw [run_eq_median median25_check rfl xs h trivial d]
  rw [show median25.n = 25 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, h]

/-- The 3x3 selection kernel returns the median of 3 sorted columns of 3. -/
theorem sel3x3_eq (xs : List α) (h : xs.length = 9) (hs : ColsSorted 3 xs) (d : α) :
    run min max sel3x3 xs d = [(sort xs)[4]'(by simp [length_sort, h])] := by
  rw [run_eq_median sel3x3_check rfl xs h hs d]
  rw [show sel3x3.n = 9 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, h]
/-- The 5x5 selection kernel returns the median of 5 sorted columns of 5. -/
theorem sel5x5_eq (xs : List α) (h : xs.length = 25) (hs : ColsSorted 5 xs) (d : α) :
    run min max sel5x5 xs d = [(sort xs)[12]'(by simp [length_sort, h])] := by
  rw [run_eq_median sel5x5_check rfl xs h hs d]
  rw [show sel5x5.n = 25 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, h]
/-- The 7x7 selection kernel returns the median of 7 sorted columns of 7. -/
theorem sel7x7_eq (xs : List α) (h : xs.length = 49) (hs : ColsSorted 7 xs) (d : α) :
    run min max sel7x7 xs d = [(sort xs)[24]'(by simp [length_sort, h])] := by
  rw [run_eq_median sel7x7_check rfl xs h hs d]
  rw [show sel7x7.n = 49 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, h]

/-- **3x3 median filter** (`sort3` on each column, then `sel3x3`): the median of the window. -/
theorem separable3x3_eq (cols : List (List α)) (hC : cols.length = 3)
    (hH : ∀ col ∈ cols, col.length = 3) (d : α) :
    separable sort3 sel3x3 cols d =
      [(sort cols.flatten)[4]'(by
        rw [length_sort, length_flatten_const 3 cols hH, hC]; decide)] := by
  rw [separable_eq sort3_check sel3x3_check rfl rfl rfl rfl rfl rfl cols hC hH d]
  have : cols.flatten.length = 9 := by rw [length_flatten_const 3 cols hH, hC]
  rw [show sel3x3.n = 9 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, this]

/-- **5x5 median filter** (`sort5` on each column, then `sel5x5`): the median of the window. -/
theorem separable5x5_eq (cols : List (List α)) (hC : cols.length = 5)
    (hH : ∀ col ∈ cols, col.length = 5) (d : α) :
    separable sort5 sel5x5 cols d =
      [(sort cols.flatten)[12]'(by
        rw [length_sort, length_flatten_const 5 cols hH, hC]; decide)] := by
  rw [separable_eq sort5_check sel5x5_check rfl rfl rfl rfl rfl rfl cols hC hH d]
  have : cols.flatten.length = 25 := by rw [length_flatten_const 5 cols hH, hC]
  rw [show sel5x5.n = 25 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, this]

/-- **7x7 median filter** (`sort7` on each column, then `sel7x7`): the median of the window. -/
theorem separable7x7_eq (cols : List (List α)) (hC : cols.length = 7)
    (hH : ∀ col ∈ cols, col.length = 7) (d : α) :
    separable sort7 sel7x7 cols d =
      [(sort cols.flatten)[24]'(by
        rw [length_sort, length_flatten_const 7 cols hH, hC]; decide)] := by
  rw [separable_eq sort7_check sel7x7_check rfl rfl rfl rfl rfl rfl cols hC hH d]
  have : cols.flatten.length = 49 := by rw [length_flatten_const 7 cols hH, hC]
  rw [show sel7x7.n = 49 from rfl]
  simp [List.getD_eq_getElem?_getD, length_sort, this]

end

end Medianet
