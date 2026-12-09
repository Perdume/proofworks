import Covarr.Spec

/-!
Symmetry breaking for lower bounds: if a CA(N; t, k, v) exists, one exists whose
row 0 is all zeros and whose rows are sorted.

Two symmetries of covering arrays are used, both proved here rather than
assumed:

* renaming the symbols of one column (`relabel` swaps `0` with row 0's symbol in
  every column, which turns row 0 into zeros), and
* reordering rows (`List.mergeSort`).

Rows are compared through their order bits (`rowBits`): symbol `a` of a column
with `v` symbols is written `[a ≥ 1, a ≥ 2, …, a ≥ v - 1]`. These are exactly
the variables of the SAT encoding (`Covarr.Lower.Encode`), so "sorted" here is
the same statement the CNF's lexicographic-order clauses make.
-/

namespace Covarr

/-! ### Order bits and their lexicographic order -/

/-- Order encoding of symbol `a` out of `v`: `[a ≥ 1, a ≥ 2, …, a ≥ v - 1]`. -/
def ordBits (v a : Nat) : List Bool := (List.range (v - 1)).map fun s => decide (s + 1 ≤ a)

/-- The order bits of a row, column after column. -/
def rowBits (v : Nat) (r : List Nat) : List Bool := r.flatMap (ordBits v)

/-- Lexicographic `≤` on bit lists, `false < true`; a prefix is smaller. -/
def lexLe : List Bool → List Bool → Bool
  | [], _ => true
  | _ :: _, [] => false
  | a :: as, b :: bs => (!a && b) || (a == b && lexLe as bs)

theorem lexLe_refl : ∀ a : List Bool, lexLe a a = true
  | [] => rfl
  | x :: xs => by simp [lexLe, lexLe_refl xs]

theorem lexLe_trans : ∀ a b c : List Bool,
    lexLe a b = true → lexLe b c = true → lexLe a c = true
  | [], _, _, _, _ => rfl
  | _ :: _, [], _, h, _ => by simp [lexLe] at h
  | _ :: _, _ :: _, [], _, h => by simp [lexLe] at h
  | x :: xs, y :: ys, z :: zs, h1, h2 => by
    have ih := lexLe_trans xs ys zs
    cases x <;> cases y <;> cases z <;> simp_all [lexLe]

theorem lexLe_total : ∀ a b : List Bool, (lexLe a b || lexLe b a) = true
  | [], _ => by simp [lexLe]
  | _ :: _, [] => by simp [lexLe]
  | x :: xs, y :: ys => by
    have ih := lexLe_total xs ys
    cases x <;> cases y <;> simp_all [lexLe]

/-- A list that is `≤` an all-`false` list of at least its length is all `false`. -/
theorem all_false_of_lexLe : ∀ xs ys : List Bool, lexLe xs ys = true →
    (∀ b ∈ ys, b = false) → xs.length ≤ ys.length → ∀ b ∈ xs, b = false
  | [], _, _, _, _ => by simp
  | _ :: _, [], _, _, hl => by simp at hl
  | x :: xs, y :: ys, h, hy, hl => by
    have hy0 : y = false := hy y (by simp)
    subst hy0
    have hx : x = false ∧ lexLe xs ys = true := by cases x <;> simp_all [lexLe]
    intro b hb
    simp only [List.mem_cons] at hb
    rcases hb with rfl | hb
    · exact hx.1
    · exact all_false_of_lexLe xs ys hx.2 (fun b hb => hy b (by simp [hb]))
        (by simpa using hl) b hb

theorem length_ordBits (v a : Nat) : (ordBits v a).length = v - 1 := by simp [ordBits]

theorem length_rowBits (v : Nat) : ∀ r : List Nat, (rowBits v r).length = r.length * (v - 1)
  | [] => by simp [rowBits]
  | a :: r => by
    have := length_rowBits v r
    simp only [rowBits, List.flatMap_cons, List.length_append, List.length_cons] at *
    rw [this, length_ordBits, Nat.succ_mul, Nat.add_comm]

theorem rowBits_zeros (v k : Nat) : ∀ b ∈ rowBits v (List.replicate k 0), b = false := by
  intro b hb
  simp only [rowBits, List.mem_flatMap, List.mem_replicate, ordBits, List.mem_map] at hb
  obtain ⟨_, ⟨_, rfl⟩, s, _, rfl⟩ := hb
  simp

/-! ### Renaming symbols column by column -/

/-- Exchange symbols `0` and `a`. -/
def swap0 (a x : Nat) : Nat := if x = a then 0 else if x = 0 then a else x

theorem swap0_swap0 (a x : Nat) : swap0 a (swap0 a x) = x := by
  unfold swap0
  by_cases h1 : x = a <;> by_cases h2 : x = 0 <;> simp_all <;> split <;> simp_all <;> omega

theorem swap0_lt {a x v : Nat} (ha : a < v) (hx : x < v) : swap0 a x < v := by
  unfold swap0; split
  · omega
  · split <;> omega

theorem getD_zipWith_swap0 : ∀ (r0 r : List Nat) (c : Nat), c < r0.length → c < r.length →
    (List.zipWith swap0 r0 r).getD c 0 = swap0 (r0.getD c 0) (r.getD c 0)
  | [], _, c, h, _ => absurd h (Nat.not_lt_zero c)
  | _ :: _, [], c, _, h => absurd h (Nat.not_lt_zero c)
  | a :: r0, x :: r, 0, _, _ => by simp
  | a :: r0, x :: r, c + 1, h1, h2 => by
    simp only [List.zipWith_cons_cons, List.getD_cons_succ, List.length_cons] at *
    exact getD_zipWith_swap0 r0 r c (by omega) (by omega)

theorem zipWith_swap0_self : ∀ r0 : List Nat, List.zipWith swap0 r0 r0 = List.replicate r0.length 0
  | [] => rfl
  | a :: r0 => by
    rw [List.zipWith_cons_cons, zipWith_swap0_self r0]
    simp [swap0, List.replicate_succ]

/-- Rename the symbols of every column so that `r0` becomes all zeros. -/
def relabel (r0 : List Nat) (A : List (List Nat)) : List (List Nat) :=
  A.map (List.zipWith swap0 r0)

theorem getD_replicate_of_lt {α : Type} (k : Nat) (a d : α) {c : Nat} (h : c < k) :
    (List.replicate k a).getD c d = a := by
  simp [List.getD_eq_getElem?_getD, h]

theorem getD_map_range {α : Type} (f : Nat → α) (n : Nat) (d : α) {j : Nat} (h : j < n) :
    ((List.range n).map f).getD j d = f j := by
  simp [List.getD_eq_getElem?_getD, h]

theorem getD_mem' {α : Type} {l : List α} {i : Nat} (d : α) (h : i < l.length) :
    l.getD i d ∈ l := by
  simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h, Option.getD_some]
  exact List.getElem_mem h

theorem getD_eq_getElem'' {α : Type} {l : List α} {i : Nat} (d : α) (h : i < l.length) :
    l.getD i d = l[i] := by
  simp [List.getD_eq_getElem?_getD, h]

theorem isCA_relabel {t k v : Nat} {A : List (List Nat)} {r0 : List Nat}
    (hA : IsCA t (List.replicate k v) A) (hr0 : r0 ∈ A) :
    IsCA t (List.replicate k v) (relabel r0 A) := by
  obtain ⟨hrows, hcov⟩ := hA
  have hr0k : r0.length = k := by simpa using (hrows r0 hr0).1
  have hr0v : ∀ c, c < k → r0.getD c 0 < v := fun c hc => by
    have := (hrows r0 hr0).2 c (by simpa using hc)
    rwa [getD_replicate_of_lt k v 0 hc] at this
  refine ⟨?_, ?_⟩
  · intro r' hr'
    simp only [relabel, List.mem_map] at hr'
    obtain ⟨r, hr, rfl⟩ := hr'
    have hrk : r.length = k := by simpa using (hrows r hr).1
    refine ⟨by simp [hrk, hr0k], fun c hc => ?_⟩
    simp only [List.length_replicate] at hc
    rw [getD_zipWith_swap0 r0 r c (by omega) (by omega), getD_replicate_of_lt k v 0 hc]
    have := (hrows r hr).2 c (by simpa using hc)
    rw [getD_replicate_of_lt k v 0 hc] at this
    exact swap0_lt (hr0v c hc) this
  · intro cols x hcl hpw hcols hxl hx
    simp only [List.length_replicate] at hcols
    have hcj : ∀ j, j < t → cols.getD j 0 < k := fun j hj => hcols _ (getD_mem' _ (by omega))
    -- the tuple to look for in `A`
    let x' := (List.range t).map fun j => swap0 (r0.getD (cols.getD j 0) 0) (x.getD j 0)
    obtain ⟨r, hr, hm⟩ := hcov cols x' hcl hpw (by simpa using hcols) (by simp [x'])
      (fun j hj => by
        rw [getD_map_range _ _ _ hj, getD_replicate_of_lt k v 0 (hcj j hj)]
        have := hx j hj
        rw [getD_replicate_of_lt k v 0 (hcj j hj)] at this
        exact swap0_lt (hr0v _ (hcj j hj)) this)
    have hrk : r.length = k := by simpa using (hrows r hr).1
    refine ⟨List.zipWith swap0 r0 r, List.mem_map.mpr ⟨r, hr, rfl⟩, fun j hj => ?_⟩
    rw [getD_zipWith_swap0 r0 r _ (by rw [hr0k]; exact hcj j hj) (by rw [hrk]; exact hcj j hj),
      hm j hj, getD_map_range _ _ _ hj, swap0_swap0]

/-! ### The normal form -/

/-- What the SAT encoding assumes: row 0 has only zero order bits, and consecutive rows
are lexicographically non-decreasing in their order bits. -/
def Normal (v : Nat) (C : List (List Nat)) : Prop :=
  (∀ b ∈ rowBits v (C.getD 0 []), b = false) ∧
  ∀ i, i + 1 < C.length → lexLe (rowBits v (C.getD i [])) (rowBits v (C.getD (i + 1) [])) = true

/-- The row order used to sort. -/
def rowLe (v : Nat) (a b : List Nat) : Bool := lexLe (rowBits v a) (rowBits v b)

theorem exists_normal {N t k v : Nat} {A : List (List Nat)} (hA : IsUniformCA N t k v A)
    (hN : 0 < N) : ∃ C, IsUniformCA N t k v C ∧ Normal v C := by
  obtain ⟨hlen, hca⟩ := hA
  have hr0 : A.getD 0 [] ∈ A := getD_mem' _ (by omega)
  let B := relabel (A.getD 0 []) A
  have hB : IsCA t (List.replicate k v) B := isCA_relabel hca hr0
  let C := A |> relabel (A.getD 0 []) |>.mergeSort (rowLe v)
  have hperm : C.Perm B := List.mergeSort_perm _ _
  have hsorted : C.Pairwise (fun a b => rowLe v a b = true) :=
    List.pairwise_mergeSort (le := rowLe v)
      (fun a b c h1 h2 => lexLe_trans (rowBits v a) (rowBits v b) (rowBits v c) h1 h2)
      (fun a b => lexLe_total (rowBits v a) (rowBits v b)) _
  have hClen : C.length = N := by rw [hperm.length_eq]; simp [B, relabel, hlen]
  have hrowk : ∀ r ∈ C, r.length = k := fun r hr => by
    simpa using (hB.1 r (hperm.mem_iff.mp hr)).1
  refine ⟨C, ⟨hClen, ?_, ?_⟩, ?_, ?_⟩
  · exact fun r hr => hB.1 r (hperm.mem_iff.mp hr)
  · intro cols x h1 h2 h3 h4 h5
    obtain ⟨r, hr, hm⟩ := hB.2 cols x h1 h2 h3 h4 h5
    exact ⟨r, hperm.mem_iff.mpr hr, hm⟩
  · -- row 0 of `C` is the least row; the zero row is in `C`
    have hZ : List.replicate k 0 ∈ C := by
      apply hperm.mem_iff.mpr
      have hk : (A.getD 0 []).length = k := by simpa using (hca.1 _ hr0).1
      refine List.mem_map.mpr ⟨A.getD 0 [], hr0, ?_⟩
      rw [zipWith_swap0_self, hk]
    obtain ⟨j, hj, hjZ⟩ := List.getElem_of_mem hZ
    have hle : rowLe v (C.getD 0 []) (List.replicate k 0) = true := by
      rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (by omega), Option.getD_some]
      rcases Nat.eq_zero_or_pos j with rfl | hjpos
      · rw [hjZ]; exact lexLe_refl _
      · rw [← hjZ]
        exact List.pairwise_iff_getElem.mp hsorted 0 j (by omega) hj hjpos
    apply all_false_of_lexLe _ _ hle (rowBits_zeros v k)
    rw [length_rowBits, length_rowBits, hrowk _ (getD_mem' _ (by omega))]
    simp
  · intro i hi
    have := List.pairwise_iff_getElem.mp hsorted i (i + 1) (by omega) hi (by omega)
    simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (by omega : i < C.length),
      List.getElem?_eq_getElem hi, Option.getD_some]
    exact this

end Covarr
