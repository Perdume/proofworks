import Covarr.Spec
import Covarr.Swar

/-!
A fast covering-array checker and its proof of soundness.

`check t levels A` turns every (column, symbol) pair into a bitmask over rows
(`rowMask`) and walks the increasing column selections depth-first (`cov`),
AND-ing one mask per chosen column: every leaf must keep a set bit, i.e. a row
that shows the chosen symbols in the chosen columns. The last column of a
selection is not walked: `allMeet` (Covarr/Swar.lean) tests the prefix mask
against every remaining (column, symbol) mask at once. The masks are natural
numbers, so the kernel evaluates the AND, add and multiply steps with GMP and
`decide +kernel` runs the whole check inside the kernel.

`check_sound : check t levels A = true → IsCA t levels A` is the only fact the
catalog theorems use.
-/

namespace Covarr

/-! ### The checker -/

/-- Bit `i` is set iff row `i` of `A` holds symbol `s` in column `c`. -/
def rowMask (c s : Nat) : List (List Nat) → Nat
  | [] => 0
  | r :: rs => (if r.getD c 0 = s then 1 else 0) + 2 * rowMask c s rs

/-- For column `c0 + j` with `v_j` symbols, the masks of symbols `0 .. v_j - 1`. -/
def colMasksFrom (A : List (List Nat)) : Nat → List Nat → List (List Nat)
  | _, [] => []
  | c, v :: vs => ((List.range v).map fun s => rowMask c s A) :: colMasksFrom A (c + 1) vs

/-- Column-major copy of rows of length `k`: entry `c` is column `c`. -/
def transpose (k : Nat) : List (List Nat) → List (List Nat)
  | [] => List.replicate k []
  | r :: rs => List.zipWith List.cons r (transpose k rs)

/-- Bit `i` is set iff entry `i` of `col` is `s`. -/
def symMask (s : Nat) : List Nat → Nat
  | [] => 0
  | x :: xs => (if x = s then 1 else 0) + 2 * symMask s xs

/-- The symbol masks of each column, given the columns. -/
def masksOfCols : List Nat → List (List Nat) → List (List Nat)
  | v :: vs, col :: cols => ((List.range v).map fun s => symMask s col) :: masksOfCols vs cols
  | _, _ => []

/-- Every column's list of symbol masks (equal to `colMasksFrom A 0 levels`, see
`colMasks_eq`; computed through `transpose` because indexing into a row costs
the kernel one step per column). -/
def colMasks (levels : List Nat) (A : List (List Nat)) : List (List Nat) :=
  masksOfCols levels (transpose levels.length A)

/-- `cov N M t m`: for every increasing choice of `t` columns of `M` and every
choice of one symbol mask per chosen column, `m` AND the chosen masks is not 0.
Masks are below `2 ^ N`. -/
def cov (N : Nat) : List (List Nat) → Nat → Nat → Bool
  | _, 0, m => m != 0
  | M, 1, m => allMeet N M.flatten m
  | [], _ + 2, _ => true
  | col :: rest, t + 2, m =>
    col.all (fun mc => cov N rest (t + 1) (m &&& mc)) && cov N rest (t + 2) m

/-- A row has one symbol per column, each below that column's alphabet size. -/
def rowOk : List Nat → List Nat → Bool
  | [], [] => true
  | x :: xs, v :: vs => decide (x < v) && rowOk xs vs
  | _, _ => false

/-- The checker. -/
def check (t : Nat) (levels : List Nat) (A : List (List Nat)) : Bool :=
  A.all (fun r => rowOk r levels) && cov A.length (colMasks levels A) t (2 ^ A.length - 1)

/-! ### Soundness -/

theorem getD_eq_getElem' {α : Type} {l : List α} {i : Nat} (d : α) (h : i < l.length) :
    l.getD i d = l[i] := by
  simp [List.getD_eq_getElem?_getD, h]

theorem getD_mem {α : Type} {l : List α} {i : Nat} (d : α) (h : i < l.length) : l.getD i d ∈ l := by
  rw [getD_eq_getElem' d h]
  exact List.getElem_mem h

theorem rowOk_spec : ∀ (r levels : List Nat), rowOk r levels = true →
    r.length = levels.length ∧ ∀ c, c < levels.length → r.getD c 0 < levels.getD c 0
  | [], [], _ => ⟨rfl, fun c h => absurd h (Nat.not_lt_zero c)⟩
  | x :: xs, v :: vs, h => by
    simp only [rowOk, Bool.and_eq_true, decide_eq_true_eq] at h
    obtain ⟨hlen, hlt⟩ := rowOk_spec xs vs h.2
    refine ⟨by simp [hlen], fun c hc => ?_⟩
    cases c with
    | zero => simpa using h.1
    | succ c => simpa using hlt c (by simpa using hc)
  | [], _ :: _, h => by simp [rowOk] at h
  | _ :: _, [], h => by simp [rowOk] at h

theorem testBit_rowMask (c s : Nat) : ∀ (A : List (List Nat)) (i : Nat),
    (rowMask c s A).testBit i = true → i < A.length ∧ (A.getD i []).getD c 0 = s
  | [], i, h => by simp [rowMask] at h
  | r :: rs, 0, h => by
    refine ⟨by simp, ?_⟩
    simp only [rowMask, Nat.testBit_zero, decide_eq_true_eq] at h
    simp only [List.getD_cons_zero]
    by_cases hr : r.getD c 0 = s
    · exact hr
    · simp only [hr, ↓reduceIte] at h
      omega
  | r :: rs, i + 1, h => by
    simp only [rowMask, Nat.testBit_add_one] at h
    have hdiv : ((if r.getD c 0 = s then 1 else 0) + 2 * rowMask c s rs) / 2 = rowMask c s rs := by
      split <;> omega
    rw [hdiv] at h
    obtain ⟨h1, h2⟩ := testBit_rowMask c s rs i h
    exact ⟨by simp; omega, by simpa using h2⟩

theorem rowMask_lt (c s : Nat) : ∀ A : List (List Nat), rowMask c s A < 2 ^ A.length
  | [] => by simp [rowMask]
  | r :: rs => by
    have := rowMask_lt c s rs
    simp only [rowMask, List.length_cons, Nat.pow_succ]
    split <;> omega

theorem colMasksFrom_lt (A : List (List Nat)) : ∀ (c0 : Nat) (levels : List Nat),
    ∀ col ∈ colMasksFrom A c0 levels, ∀ b ∈ col, b < 2 ^ A.length
  | _, [] => by simp [colMasksFrom]
  | c0, v :: vs => by
    intro col hcol b hb
    simp only [colMasksFrom, List.mem_cons] at hcol
    rcases hcol with rfl | hcol
    · simp only [List.mem_map] at hb
      obtain ⟨s, _, rfl⟩ := hb
      exact rowMask_lt _ _ _
    · exact colMasksFrom_lt A (c0 + 1) vs col hcol b hb

theorem colMasksFrom_length (A : List (List Nat)) : ∀ (c0 : Nat) (levels : List Nat),
    (colMasksFrom A c0 levels).length = levels.length
  | _, [] => rfl
  | c0, _ :: vs => by simp [colMasksFrom, colMasksFrom_length A (c0 + 1) vs]

theorem colMasksFrom_getD (A : List (List Nat)) : ∀ (c0 : Nat) (levels : List Nat) (c : Nat),
    c < levels.length →
    (colMasksFrom A c0 levels).getD c [] =
      (List.range (levels.getD c 0)).map fun s => rowMask (c0 + c) s A
  | _, [], c, h => absurd h (Nat.not_lt_zero c)
  | c0, v :: vs, 0, _ => by simp [colMasksFrom]
  | c0, v :: vs, c + 1, h => by
    simp only [colMasksFrom, List.getD_cons_succ, List.length_cons] at h ⊢
    rw [colMasksFrom_getD A (c0 + 1) vs c (by omega)]
    simp [Nat.add_assoc, Nat.add_comm 1 c]

theorem symMask_column (c s : Nat) : ∀ A : List (List Nat),
    symMask s (A.map (·.getD c 0)) = rowMask c s A
  | [] => rfl
  | r :: rs => by
    rw [List.map_cons, symMask, rowMask, symMask_column c s rs]

theorem transpose_eq (k : Nat) : ∀ A : List (List Nat), (∀ r ∈ A, r.length = k) →
    transpose k A = (List.range k).map fun c => A.map (·.getD c 0)
  | [], _ => by
    apply List.ext_getElem <;> simp [transpose]
  | r :: rs, h => by
    have hr : r.length = k := h r (by simp)
    rw [transpose, transpose_eq k rs (fun r' hr' => h r' (by simp [hr']))]
    apply List.ext_getElem
    · simp [hr]
    · intro i h1 h2
      simp only [List.getElem_zipWith, List.getElem_map, List.getElem_range, List.map_cons]
      rw [getD_eq_getElem' _ (by simp [hr] at h1; omega)]

theorem masksOfCols_eq (A : List (List Nat)) : ∀ (levels : List Nat) (c0 : Nat),
    masksOfCols levels ((List.range' c0 levels.length).map fun c => A.map (·.getD c 0)) =
      colMasksFrom A c0 levels
  | [], _ => by simp [masksOfCols, colMasksFrom]
  | v :: vs, c0 => by
    simp only [List.length_cons, List.range'_succ, List.map_cons, masksOfCols, colMasksFrom,
      symMask_column]
    rw [masksOfCols_eq A vs (c0 + 1)]

theorem colMasks_eq (levels : List Nat) (A : List (List Nat))
    (h : ∀ r ∈ A, r.length = levels.length) : colMasks levels A = colMasksFrom A 0 levels := by
  rw [colMasks, transpose_eq _ A h, List.range_eq_range', masksOfCols_eq]

/-- The last column of a selection: `allMeet` covers every (column, symbol) at once. -/
theorem cov_one (N : Nat) (M : List (List Nat)) (m off c s : Nat)
    (hm : m < 2 ^ N) (hM : ∀ col ∈ M, ∀ b ∈ col, b < 2 ^ N)
    (h : allMeet N M.flatten m = true) (hc : off ≤ c ∧ c < off + M.length)
    (hs : s < (M.getD (c - off) []).length) :
    ∃ i, m.testBit i = true ∧ ((M.getD (c - off) []).getD s 0).testBit i = true := by
  have hcol : M.getD (c - off) [] ∈ M := getD_mem _ (by omega)
  have hb : (M.getD (c - off) []).getD s 0 ∈ M.flatten :=
    List.mem_flatten.mpr ⟨_, hcol, getD_mem _ hs⟩
  have hne := allMeet_sound N M.flatten m hm
    (fun b hb' => by
      obtain ⟨col, hc', hb''⟩ := List.mem_flatten.mp hb'
      exact hM col hc' b hb'') h _ hb
  obtain ⟨i, hi⟩ := Nat.exists_testBit_of_ne_zero hne
  rw [Nat.testBit_and, Bool.and_eq_true] at hi
  exact ⟨i, hi.1, hi.2⟩

/-- The heart of the proof: what `cov` establishes about one column selection. -/
theorem cov_sound (N : Nat) : ∀ (M : List (List Nat)) (t m off : Nat) (cols x : List Nat),
    m < 2 ^ N → (∀ col ∈ M, ∀ b ∈ col, b < 2 ^ N) →
    cov N M t m = true → cols.length = t → cols.Pairwise (· < ·) →
    (∀ c ∈ cols, off ≤ c ∧ c < off + M.length) → x.length = t →
    (∀ j, j < t → x.getD j 0 < (M.getD (cols.getD j 0 - off) []).length) →
    ∃ i, m.testBit i = true ∧ ∀ j, j < t →
      ((M.getD (cols.getD j 0 - off) []).getD (x.getD j 0) 0).testBit i = true := by
  intro M
  induction M with
  | nil =>
    intro t m off cols x hm _ hcov hcl _ hcols _ _
    match t, cols, hcl with
    | 0, _, _ =>
      simp only [cov, bne_iff_ne, ne_eq] at hcov
      obtain ⟨i, hi⟩ := Nat.exists_testBit_of_ne_zero hcov
      exact ⟨i, hi, fun j hj => absurd hj (Nat.not_lt_zero j)⟩
    | _ + 1, c :: _, _ =>
      have := hcols c (by simp)
      simp at this
      omega
  | cons col rest ih =>
    intro t m off cols x hm hM hcov hcl hpw hcols hxl hx
    match t, cols, hcl, x, hxl with
    | 0, _, _, _, _ =>
      simp only [cov, bne_iff_ne, ne_eq] at hcov
      obtain ⟨i, hi⟩ := Nat.exists_testBit_of_ne_zero hcov
      exact ⟨i, hi, fun j hj => absurd hj (Nat.not_lt_zero j)⟩
    | 1, [c], _, [s], _ =>
      simp only [cov] at hcov
      obtain ⟨i, hi, hb⟩ := cov_one N (col :: rest) m off c s hm hM hcov (hcols c (by simp))
        (by simpa using hx 0 (by omega))
      refine ⟨i, hi, fun j hj => ?_⟩
      have : j = 0 := by omega
      subst this
      simpa using hb
    | t + 2, c :: cs, hcl, s :: xs, hxl =>
      simp only [cov, Bool.and_eq_true, List.all_eq_true] at hcov
      obtain ⟨hall, hskip⟩ := hcov
      have hM' : ∀ col' ∈ rest, ∀ b ∈ col', b < 2 ^ N := fun col' h' => hM col' (by simp [h'])
      simp only [List.pairwise_cons] at hpw
      have hc := hcols c (by simp)
      by_cases hco : c = off
      · -- column `c` is the head of `M`: take its mask for symbol `s`
        subst hco
        have hs : s < col.length := by simpa using hx 0 (by omega)
        have hmem : col[s] ∈ col := List.getElem_mem hs
        have hrec := hall _ hmem
        have hm' : (m &&& col[s]) < 2 ^ N := Nat.lt_of_le_of_lt Nat.and_le_left hm
        obtain ⟨i, hi, hj⟩ := ih (t + 1) (m &&& col[s]) (c + 1) cs xs hm' hM' hrec
          (by simpa using hcl) hpw.2
          (fun c' hc' => by
            have h1 := hpw.1 c' hc'
            have h2 := (hcols c' (by simp [hc'])).2
            simp at h2
            omega)
          (by simpa using hxl)
          (fun j hjt => by
            have h := hx (j + 1) (by omega)
            have hcj : c < cs.getD j 0 := hpw.1 _ (getD_mem _ (by simp at hcl; omega))
            simp only [List.getD_cons_succ] at h
            have : cs.getD j 0 - c = (cs.getD j 0 - (c + 1)) + 1 := by omega
            rw [this, List.getD_cons_succ] at h
            exact h)
        refine ⟨i, ?_, ?_⟩
        · rw [Nat.testBit_and] at hi
          exact (Bool.and_eq_true _ _ ▸ hi).1
        · intro j hjt
          cases j with
          | zero =>
            rw [Nat.testBit_and] at hi
            simp only [List.getD_cons_zero, Nat.sub_self, List.getD_cons_zero]
            rw [getD_eq_getElem' _ hs]
            exact (Bool.and_eq_true _ _ ▸ hi).2
          | succ j =>
            have h := hj j (by omega)
            have hcj : c < cs.getD j 0 := hpw.1 _ (getD_mem _ (by simp at hcl; omega))
            simp only [List.getD_cons_succ]
            have : cs.getD j 0 - c = (cs.getD j 0 - (c + 1)) + 1 := by omega
            rw [this, List.getD_cons_succ]
            exact h
      · -- column `c` lies further right: skip the head of `M`
        have hlt : off < c := by omega
        obtain ⟨i, hi, hj⟩ := ih (t + 2) m (off + 1) (c :: cs) (s :: xs) hm hM' hskip hcl
          (List.pairwise_cons.mpr hpw)
          (fun c' hc' => by
            have h2 := hcols c' hc'
            have h3 : c ≤ c' := by
              simp at hc'
              rcases hc' with h | h
              · omega
              · exact Nat.le_of_lt (hpw.1 c' h)
            simp at h2
            omega)
          hxl
          (fun j hjt => by
            have h := hx j hjt
            have hge : c ≤ (c :: cs).getD j 0 := by
              cases j with
              | zero => simp
              | succ j =>
                simp only [List.getD_cons_succ]
                exact Nat.le_of_lt (hpw.1 _ (getD_mem _ (by simp at hcl; omega)))
            have : (c :: cs).getD j 0 - off = ((c :: cs).getD j 0 - (off + 1)) + 1 := by omega
            rw [this, List.getD_cons_succ] at h
            exact h)
        refine ⟨i, hi, fun j hjt => ?_⟩
        have h := hj j hjt
        have hge : c ≤ (c :: cs).getD j 0 := by
          cases j with
          | zero => simp
          | succ j =>
            simp only [List.getD_cons_succ]
            exact Nat.le_of_lt (hpw.1 _ (getD_mem _ (by simp at hcl; omega)))
        have : (c :: cs).getD j 0 - off = ((c :: cs).getD j 0 - (off + 1)) + 1 := by omega
        rw [this, List.getD_cons_succ]
        exact h

theorem check_sound (t : Nat) (levels : List Nat) (A : List (List Nat)) :
    check t levels A = true → IsCA t levels A := by
  intro h
  simp only [check, Bool.and_eq_true, List.all_eq_true] at h
  obtain ⟨hrows, hcov⟩ := h
  refine ⟨fun r hr => rowOk_spec r levels (hrows r hr), ?_⟩
  rw [colMasks_eq levels A (fun r hr => (rowOk_spec r levels (hrows r hr)).1)] at hcov
  intro cols x hcl hpw hcols hxl hx
  have hM : (colMasksFrom A 0 levels).length = levels.length := colMasksFrom_length A 0 levels
  have hcolj : ∀ j, j < t → cols.getD j 0 < levels.length := fun j hj => hcols _ (getD_mem _ (by omega))
  obtain ⟨i, hi, hj⟩ := cov_sound A.length (colMasksFrom A 0 levels) t (2 ^ A.length - 1) 0 cols x
    (Nat.sub_lt (Nat.two_pow_pos _) (by decide)) (colMasksFrom_lt A 0 levels) hcov hcl hpw
    (fun c hc => ⟨Nat.zero_le c, by rw [hM]; simpa using hcols c hc⟩) hxl
    (fun j hjt => by
      rw [Nat.sub_zero, colMasksFrom_getD A 0 levels _ (hcolj j hjt)]
      simpa using hx j hjt)
  rw [Nat.testBit_two_pow_sub_one, decide_eq_true_eq] at hi
  refine ⟨A.getD i [], ?_, fun j hjt => ?_⟩
  · exact getD_mem _ hi
  · have h := hj j hjt
    rw [Nat.sub_zero, colMasksFrom_getD A 0 levels _ (hcolj j hjt),
      getD_eq_getElem' _ (by simpa using hx j hjt)] at h
    simp only [List.getElem_map, List.getElem_range, Nat.zero_add] at h
    exact (testBit_rowMask _ _ A i h).2

/-- `check` plus the number of rows. -/
def checkN (N t : Nat) (levels : List Nat) (A : List (List Nat)) : Bool :=
  A.length == N && check t levels A

theorem checkN_sound (N t : Nat) (levels : List Nat) (A : List (List Nat)) :
    checkN N t levels A = true → A.length = N ∧ IsCA t levels A := by
  intro h
  simp only [checkN, Bool.and_eq_true, beq_iff_eq] at h
  exact ⟨h.1, check_sound t levels A h.2⟩

theorem checkN_uniform_sound (N t k v : Nat) (A : List (List Nat)) :
    checkN N t (List.replicate k v) A = true → IsUniformCA N t k v A :=
  checkN_sound N t _ A

end Covarr

/-- info: 'Covarr.check_sound' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Covarr.check_sound
