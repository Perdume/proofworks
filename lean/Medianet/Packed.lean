import Medianet.Order

/-!
# Bit-packed exhaustive check

A `Nat` holds one 0-1 value per bit, so running a program with `&&&` / `|||` on `Nat`s runs
it on every bit position at once (`run_testBit`). The checker builds, for a *box* of column
counts, one `Nat` per input whose bit `s` is that input's value in state `s` (`tableRev`),
computes the expected outputs with a bit-sliced threshold count (`thresholds`), and compares.
The Lean kernel evaluates `Nat` `&&&`, `|||`, `<<<`, `^`, `-` with GMP, so `decide +kernel`
runs the whole check inside the kernel; nothing is trusted beyond the kernel itself.

Inputs are `C` columns of `H` entries (column-major). A sorted 0-1 column is determined by
its number of ones `c` (`thermo H c`), so a sorted-column 0-1 input is a tuple of counts.
An unconstrained input of `n` entries is the case `H = 1`, `C = n`.
-/

namespace Medianet

/-! ## Repetition and runs of ones -/

/-- `m` copies of the `w`-bit block `x`. -/
def rep (x w : Nat) : Nat → Nat
  | 0 => 0
  | m + 1 => x ||| (rep x w m <<< w)

/-- Ones at bit positions `v * T ≤ s < R * T`. -/
def runPat (v R T : Nat) : Nat := (2 ^ ((R - v) * T) - 1) <<< (v * T)

theorem testBit_rep {x w : Nat} (hx : x < 2 ^ w) (m s : Nat) :
    (rep x w m).testBit s = (decide (s < w * m) && x.testBit (s % w)) := by
  induction m generalizing s with
  | zero => simp [rep]
  | succ m ih =>
    simp only [rep, Nat.testBit_or, Nat.testBit_shiftLeft, ih]
    by_cases hs : s < w
    · have h1 : s < w * (m + 1) := by rw [Nat.mul_succ]; omega
      have h2 : ¬ (w ≤ s) := by omega
      simp [h1, h2, Nat.mod_eq_of_lt hs]
    · have hx' : x.testBit s = false :=
        Nat.testBit_lt_two_pow (Nat.lt_of_lt_of_le hx (Nat.pow_le_pow_right (by omega) (by omega)))
      have hmod : (s - w) % w = s % w := (Nat.mod_eq_sub_mod (by omega)).symm
      have hlt : (s - w < w * m) = (s < w * (m + 1)) := by
        rw [Nat.mul_succ]; apply propext; omega
      simp [hx', hmod, hlt]
      omega

theorem rep_lt {x w : Nat} (hx : x < 2 ^ w) (m : Nat) : rep x w m < 2 ^ (w * m) := by
  apply Nat.lt_pow_two_of_testBit
  intro i hi
  rw [testBit_rep hx]
  simp; omega

theorem testBit_runPat (v R T s : Nat) :
    (runPat v R T).testBit s = (decide (v * T ≤ s) && decide (s < R * T)) := by
  simp only [runPat, Nat.testBit_shiftLeft, Nat.testBit_two_pow_sub_one]
  by_cases hv : v ≤ R
  · have : (R - v) * T = R * T - v * T := Nat.sub_mul R v T
    have : v * T ≤ R * T := Nat.mul_le_mul_right T hv
    by_cases h : v * T ≤ s <;> simp [h, ge_iff_le] <;> omega
  · have h0 : R - v = 0 := by omega
    have : R * T ≤ v * T := Nat.mul_le_mul_right T (by omega)
    simp [h0]; omega

theorem runPat_lt (v R T : Nat) : runPat v R T < 2 ^ (R * T) := by
  apply Nat.lt_pow_two_of_testBit
  intro i hi
  rw [testBit_runPat]; simp; omega

/-! ## Bit-sliced threshold counts -/

/-- `thresholds mask tmax ps`: entry `t` (for `t < tmax`) has bit `s` set iff at least `t + 1`
of the `ps` have bit `s` set (for every `s` where `mask` is set). -/
def thresholds (mask tmax : Nat) (ps : List Nat) : List Nat :=
  ps.foldl (fun G p => List.zipWith (fun g g' => g ||| (p &&& g')) G (mask :: G))
    (List.replicate tmax 0)

theorem thresholds_foldl (mask tmax s : Nat) (hmask : mask.testBit s = true) :
    ∀ (ps G : List Nat) (c : Nat), G.length = tmax →
      (∀ t, t < tmax → (G.getD t 0).testBit s = decide (t + 1 ≤ c)) →
      let G' := ps.foldl (fun G p => List.zipWith (fun g g' => g ||| (p &&& g')) G (mask :: G)) G
      G'.length = tmax ∧
        ∀ t, t < tmax → (G'.getD t 0).testBit s =
          decide (t + 1 ≤ c + (ps.map (·.testBit s)).count true)
  | [], G, c, hl, hG => by simpa using ⟨hl, hG⟩
  | p :: ps, G, c, hl, hG => by
    simp only [List.foldl_cons, List.map_cons, List.count_cons]
    have step := thresholds_foldl mask tmax s hmask ps
      (List.zipWith (fun g g' => g ||| (p &&& g')) G (mask :: G))
      (c + if p.testBit s then 1 else 0)
      (by simp [hl])
      (by
        intro t ht
        have h1 : t < G.length := by omega
        have h2 : t < (mask :: G).length := by simp; omega
        rw [List.getD_eq_getElem?_getD, List.getElem?_zipWith, List.getElem?_eq_getElem h1,
          List.getElem?_eq_getElem h2]
        simp only [Option.getD_some]
        have hg := hG t ht
        rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h1] at hg
        simp only [Option.getD_some] at hg
        rw [Nat.testBit_or, Nat.testBit_and, hg]
        cases t with
        | zero => cases hp : p.testBit s <;> simp [hmask]
        | succ t =>
          have hg' := hG t (by omega)
          rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (by omega)] at hg'
          simp only [Option.getD_some] at hg'
          simp only [List.getElem_cons_succ, hg']
          cases hp : p.testBit s <;> simp <;> omega)
    refine ⟨step.1, fun t ht => ?_⟩
    rw [step.2 t ht]
    cases hp : p.testBit s <;> simp <;> omega

theorem thresholds_spec (mask tmax s : Nat) (hmask : mask.testBit s = true) (ps : List Nat) :
    (thresholds mask tmax ps).length = tmax ∧
      ∀ t, t < tmax → ((thresholds mask tmax ps).getD t 0).testBit s =
        decide (t + 1 ≤ (ps.map (·.testBit s)).count true) := by
  have := thresholds_foldl mask tmax s hmask ps (List.replicate tmax 0) 0 (by simp)
    (by intro t ht; simp [List.getD_eq_getElem?_getD, ht])
  simpa [thresholds] using this

/-! ## Tables of sorted columns -/

/-- A sorted 0-1 column of height `H` with `c` ones (`c ≤ H`). -/
def thermo (H c : Nat) : List Bool := List.replicate (H - c) false ++ List.replicate c true

/-- The `H` row patterns of one column whose count runs over `lo, lo + 1, ..., lo + R - 1`,
as the slowest digit over `T` states of the columns before it: row `r` is `1` iff the
count is at least `H - r`. -/
def colPats (H lo R T : Nat) : List Nat :=
  (List.range H).map (fun r => runPat (H - r - lo) R T)

/-- Input patterns and state count for a box of columns, given **last column first**:
each entry `(lo, R)` lets that column's count run over `lo, ..., lo + R - 1`. -/
def tableRev (H : Nat) : List (Nat × Nat) → List Nat × Nat
  | [] => ([], 1)
  | (lo, R) :: rest =>
    let pt := tableRev H rest
    (pt.1.map (fun x => rep x pt.2 R) ++ colPats H lo R pt.2, pt.2 * R)

/-- `crev` (counts, last column first) lies in the box `rbox`. -/
def InBox : List Nat → List (Nat × Nat) → Prop
  | [], [] => True
  | c :: cs, (lo, R) :: b => lo ≤ c ∧ c < lo + R ∧ InBox cs b
  | _, _ => False

theorem thermo_eq_map (H c : Nat) (hc : c ≤ H) :
    thermo H c = (List.range H).map (fun r => decide (H - r ≤ c)) := by
  apply List.ext_getElem
  · simp [thermo]; omega
  · intro r h1 h2
    simp only [thermo, List.getElem_append, List.getElem_replicate, List.length_replicate,
      List.getElem_map, List.getElem_range]
    split <;> simp <;> omega

theorem tableRev_spec (H : Nat) : ∀ rbox : List (Nat × Nat),
    (tableRev H rbox).1.length = H * rbox.length ∧
    (∀ x ∈ (tableRev H rbox).1, x < 2 ^ (tableRev H rbox).2) ∧
    ∀ crev, InBox crev rbox → (∀ c ∈ crev, c ≤ H) →
      ∃ s, s < (tableRev H rbox).2 ∧
        (tableRev H rbox).1.map (·.testBit s) = (crev.reverse.map (thermo H)).flatten
  | [] => by
    refine ⟨by simp [tableRev], by simp [tableRev], ?_⟩
    intro crev hb _
    cases crev with
    | nil => exact ⟨0, by simp [tableRev]⟩
    | cons c cs => simp [InBox] at hb
  | (lo, R) :: rest => by
    obtain ⟨hlen, hlt, hcomp⟩ := tableRev_spec H rest
    generalize hpt : tableRev H rest = pt at hlen hlt hcomp
    obtain ⟨ps, T⟩ := pt
    simp only [tableRev, hpt]
    refine ⟨?_, ?_, ?_⟩
    · simp [colPats, hlen, Nat.mul_succ]
    · intro x hx
      simp only [List.mem_append, List.mem_map, colPats, List.mem_range] at hx
      rcases hx with ⟨y, hy, rfl⟩ | ⟨r, _, rfl⟩
      · exact rep_lt (hlt y hy) R
      · rw [Nat.mul_comm T R]; exact runPat_lt _ _ _
    · intro crev hb hH
      cases crev with
      | nil => simp [InBox] at hb
      | cons c cs =>
        simp only [InBox] at hb
        obtain ⟨hlo, hhi, hb⟩ := hb
        have hcH : c ≤ H := hH c (by simp)
        obtain ⟨s', hs', hmap⟩ := hcomp cs hb (fun c' hc' => hH c' (by simp [hc']))
        refine ⟨s' + T * (c - lo), ?_, ?_⟩
        · have : T * (c - lo) + T ≤ T * R := by
            rw [← Nat.mul_succ]; exact Nat.mul_le_mul_left T (by omega)
          omega
        · simp only [List.map_append, List.map_map, List.reverse_cons, List.flatten_append,
            List.map_cons, List.map_nil, List.flatten_cons, List.flatten_nil, List.append_nil]
          congr 1
          · rw [← hmap]
            apply List.map_congr_left
            intro x hx
            simp only [Function.comp, testBit_rep (hlt x hx)]
            have : s' + T * (c - lo) < T * R := by
              have : T * (c - lo) + T ≤ T * R := by
                rw [← Nat.mul_succ]; exact Nat.mul_le_mul_left T (by omega)
              omega
            simp [this, Nat.add_mul_mod_self_left, Nat.mod_eq_of_lt hs']
          · rw [thermo_eq_map H c hcH, colPats, List.map_map]
            apply List.map_congr_left
            intro r hr
            simp only [Function.comp, testBit_runPat]
            have hlt2 : s' + T * (c - lo) < R * T := by
              have : T * (c - lo) + T ≤ T * R := by
                rw [← Nat.mul_succ]; exact Nat.mul_le_mul_left T (by omega)
              rw [Nat.mul_comm R T]; omega
            simp only [hlt2, decide_true, Bool.and_true, decide_eq_decide]
            -- (H - r - lo) * T ≤ s' + T * (c - lo)  ↔  H - r ≤ c
            constructor
            · intro h
              apply Classical.byContradiction
              intro hn
              have : (c - lo + 1) * T ≤ (H - r - lo) * T := Nat.mul_le_mul_right T (by omega)
              rw [Nat.succ_mul, Nat.mul_comm (c - lo) T] at this
              omega
            · intro h
              have : (H - r - lo) * T ≤ (c - lo) * T := Nat.mul_le_mul_right T (by omega)
              rw [Nat.mul_comm (c - lo) T] at this
              omega

/-! ## The check -/

/-- Run `p` with `&&&` / `|||` on bit-packed inputs: bit `s` of every output is the output of
the 0-1 run on bit `s` of every input. -/
theorem run_testBit (p : Program) (ins : List Nat) (dN s : Nat) :
    (run (· &&& ·) (· ||| ·) p ins dN).map (·.testBit s) =
      runBool p (ins.map (·.testBit s)) (dN.testBit s) :=
  run_map (·.testBit s) (fun a b => Nat.testBit_and a b s) (fun a b => Nat.testBit_or a b s)
    p ins dN

/-- Check `p` on every state of one box (columns listed last first), once with unwritten
registers all `0` and once with them all `1`. `tmax` bounds the threshold counts computed. -/
def checkBox (p : Program) (ranks : List Nat) (H tmax : Nat) (rbox : List (Nat × Nat)) : Bool :=
  let pt := tableRev H rbox
  let ins := pt.1
  let mask := 2 ^ pt.2 - 1
  let n := ins.length
  let G := thresholds mask tmax ins
  let want := ranks.map (fun r => G.getD (n - 1 - r) 0)
  ranks.all (fun r => decide (r < n) && decide (n - r ≤ tmax)) &&
    run (· &&& ·) (· ||| ·) p ins 0 == want && run (· &&& ·) (· ||| ·) p ins mask == want

theorem checkBox_sound {p : Program} {ranks : List Nat} {H tmax : Nat} {rbox : List (Nat × Nat)}
    (h : checkBox p ranks H tmax rbox = true)
    (crev : List Nat) (hb : InBox crev rbox) (hH : ∀ c ∈ crev, c ≤ H) (d : Bool) :
    runBool p (crev.reverse.map (thermo H)).flatten d =
      want01 (crev.reverse.map (thermo H)).flatten.length ranks
        (crev.reverse.map (thermo H)).flatten := by
  obtain ⟨_, _, hcomp⟩ := tableRev_spec H rbox
  obtain ⟨s, hs, hmap⟩ := hcomp crev hb hH
  generalize (crev.reverse.map (thermo H)).flatten = bs at hmap ⊢
  subst hmap
  unfold checkBox at h
  generalize tableRev H rbox = pt at h hs
  obtain ⟨ins, T⟩ := pt
  simp only [Bool.and_eq_true, beq_iff_eq, List.all_eq_true, decide_eq_true_eq] at h hs
  obtain ⟨⟨hranks, h0⟩, hm⟩ := h
  have hmask : (2 ^ T - 1).testBit s = true := by simp [hs]
  obtain ⟨_, hG⟩ := thresholds_spec (2 ^ T - 1) tmax s hmask ins
  have key : ∀ dN : Nat,
      run (· &&& ·) (· ||| ·) p ins dN =
        ranks.map (fun r => (thresholds (2 ^ T - 1) tmax ins).getD (ins.length - 1 - r) 0) →
      runBool p (ins.map (·.testBit s)) (dN.testBit s) =
        want01 (ins.map (·.testBit s)).length ranks (ins.map (·.testBit s)) := by
    intro dN hrun
    rw [← run_testBit, hrun, List.map_map, want01, List.length_map]
    apply List.map_congr_left
    intro r hr
    obtain ⟨hr1, hr2⟩ := hranks r hr
    simp only [Function.comp, hG (ins.length - 1 - r) (by omega)]
    congr 1
    apply propext; omega
  cases d
  · have := key 0 h0; simpa using this
  · have := key (2 ^ T - 1) hm; rwa [hmask] at this

/-- All lists of `k` counts in `0..H`. -/
def tuples (H : Nat) : Nat → List (List Nat)
  | 0 => [[]]
  | k + 1 => (List.range (H + 1)).flatMap (fun c => (tuples H k).map (c :: ·))

/-- Boxes covering all `(H+1)^C` count tuples (columns listed last first): the last `k`
columns take one count each, the other `C - k` columns run over `0..H`. Splitting keeps every
packed `Nat` under the kernel's numeral size limit. -/
def cover (H C k : Nat) : List (List (Nat × Nat)) :=
  (tuples H k).map (fun t => t.map (fun c => (c, 1)) ++ List.replicate (C - k) (0, H + 1))

/-- Check `p` on every sorted-column 0-1 input of `C` columns of height `H`. -/
def check (p : Program) (ranks : List Nat) (H C k tmax : Nat) : Bool :=
  (cover H C k).all (checkBox p ranks H tmax)

theorem mem_tuples (H : Nat) : ∀ (k : Nat) (t : List Nat), t.length = k →
    (∀ c ∈ t, c ≤ H) → t ∈ tuples H k
  | 0, [], _, _ => by simp [tuples]
  | 0, _ :: _, hl, _ => by simp at hl
  | _ + 1, [], hl, _ => by simp at hl
  | k + 1, c :: t, hl, hH => by
    simp only [tuples, List.mem_flatMap, List.mem_range, List.mem_map]
    exact ⟨c, by have := hH c (by simp); omega,
      t, mem_tuples H k t (by simpa using hl) (fun c' hc' => hH c' (by simp [hc'])), rfl⟩

theorem inBox_append : ∀ (a : List Nat) (ra : List (Nat × Nat)) (b : List Nat)
    (rb : List (Nat × Nat)), InBox a ra → InBox b rb → InBox (a ++ b) (ra ++ rb)
  | [], [], _, _, _, hb => by simpa using hb
  | [], _ :: _, _, _, ha, _ => by simp [InBox] at ha
  | _ :: _, [], _, _, ha, _ => by simp [InBox] at ha
  | c :: a, (lo, R) :: ra, b, rb, ha, hb => by
    simp only [InBox, List.cons_append] at ha ⊢
    exact ⟨ha.1, ha.2.1, inBox_append a ra b rb ha.2.2 hb⟩

theorem inBox_fixed : ∀ t : List Nat, InBox t (t.map (fun c => (c, 1)))
  | [] => by simp [InBox]
  | c :: t => by simp only [List.map_cons, InBox]; exact ⟨by omega, by omega, inBox_fixed t⟩

theorem inBox_full (H : Nat) : ∀ t : List Nat, (∀ c ∈ t, c ≤ H) →
    InBox t (List.replicate t.length (0, H + 1))
  | [], _ => by simp [InBox]
  | c :: t, hH => by
    simp only [List.length_cons, List.replicate_succ, InBox]
    exact ⟨by omega, by have := hH c (by simp); omega,
      inBox_full H t (fun c' hc' => hH c' (by simp [hc']))⟩

theorem cover_spec (H C k : Nat) (hk : k ≤ C) (crev : List Nat) (hl : crev.length = C)
    (hH : ∀ c ∈ crev, c ≤ H) : ∃ rb ∈ cover H C k, InBox crev rb := by
  refine ⟨(crev.take k).map (fun c => (c, 1)) ++ List.replicate (C - k) (0, H + 1), ?_, ?_⟩
  · simp only [cover, List.mem_map]
    refine ⟨crev.take k, mem_tuples H k _ (by simp; omega) ?_, rfl⟩
    intro c hc; exact hH c (List.mem_of_mem_take hc)
  · have := inBox_append (crev.take k) _ (crev.drop k) _ (inBox_fixed (crev.take k))
      (inBox_full H (crev.drop k) (fun c hc => hH c (List.mem_of_mem_drop hc)))
    simp only [List.take_append_drop, List.length_drop, hl] at this
    exact this

/-- A sorted 0-1 list is `false`s followed by `true`s. -/
theorem sorted_bool : ∀ l : List Bool, l.Pairwise (fun a b => a = true → b = true) →
    l = thermo l.length (l.count true)
  | [], _ => by simp [thermo]
  | true :: l, h => by
    have hall : ∀ b ∈ l, b = true := fun b hb => (List.pairwise_cons.1 h).1 b hb rfl
    have hl : l = List.replicate l.length true := List.eq_replicate_iff.2 ⟨rfl, hall⟩
    have hc : l.count true = l.length := List.count_eq_length.2 (fun b hb => (hall b hb).symm)
    simp only [thermo, List.length_cons, List.count_cons_self, hc, Nat.sub_self,
      List.replicate_zero, List.nil_append, List.replicate_succ]
    exact congrArg _ hl
  | false :: l, h => by
    have ih := sorted_bool l (List.pairwise_cons.1 h).2
    have hle : l.count true ≤ l.length := List.count_le_length
    have hc : (false :: l).count true = l.count true := by simp
    rw [hc]
    simp only [thermo, List.length_cons]
    rw [show l.length + 1 - l.count true = (l.length - l.count true) + 1 by omega,
      List.replicate_succ, List.cons_append]
    exact congrArg _ ih

/-- **Soundness of the check**: if `check` passes, the program returns `want01` on every
0-1 input made of `C` sorted columns of height `H`, whatever the unwritten registers hold. -/
theorem check_sound {p : Program} {ranks : List Nat} {H C k tmax : Nat}
    (h : check p ranks H C k tmax = true) (hk : k ≤ C)
    (cols : List (List Bool)) (hC : cols.length = C)
    (hcols : ∀ col ∈ cols, col.length = H ∧ col.Pairwise (fun a b => a = true → b = true))
    (d : Bool) :
    runBool p cols.flatten d = want01 cols.flatten.length ranks cols.flatten := by
  have hthermo : cols.map (fun col => thermo H (col.count true)) = cols := by
    conv => rhs; rw [← List.map_id cols]
    apply List.map_congr_left
    intro col hcol
    obtain ⟨hl, hs⟩ := hcols col hcol
    have := sorted_bool col hs
    rw [hl] at this; exact this.symm
  obtain ⟨rb, hrb, hin⟩ := cover_spec H C k hk (cols.map (·.count true)).reverse
    (by simp [hC])
    (by
      intro c hc
      simp only [List.mem_reverse, List.mem_map] at hc
      obtain ⟨col, hcol, rfl⟩ := hc
      rw [← (hcols col hcol).1]; exact List.count_le_length)
  have hbox := List.all_eq_true.1 h rb hrb
  have := checkBox_sound hbox _ hin
    (by
      intro c hc
      simp only [List.mem_reverse, List.mem_map] at hc
      obtain ⟨col, hcol, rfl⟩ := hc
      rw [← (hcols col hcol).1]; exact List.count_le_length) d
  simp only [List.reverse_reverse, List.map_map, Function.comp_def, hthermo] at this
  exact this

end Medianet
