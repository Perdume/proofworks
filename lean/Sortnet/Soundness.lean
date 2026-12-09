import Sortnet.Checker

universe u

namespace Sortnet.Check

theorem getD_setIfInBounds (B : Array Nat) (i k x : Nat) :
    (B.setIfInBounds i x).getD k 0 = if k = i ∧ i < B.size then x else B.getD k 0 := by
  simp only [Array.getD_eq_getD_getElem?, Array.getElem?_setIfInBounds]
  by_cases h : i = k
  · subst h
    by_cases h' : i < B.size
    · simp [h']
    · simp [h']
  · simp [h, Ne.symm h]

theorem testBit_ones {l : Nat} (hl : l < 54) : ones.testBit l = true := by
  rw [ones_eq, Nat.testBit_two_pow_sub_one]; simp [hl]

theorem testBit_xor_ones {l : Nat} (hl : l < 54) (x : Nat) : (x ^^^ ones).testBit l = !x.testBit l := by
  rw [Nat.testBit_xor, testBit_ones hl]; simp

theorem testBit_enc {l : Nat} (hl : l < 54) (b : Bool) : (enc b).testBit l = b := by
  cases b
  · simp [enc]
  · simp [enc, testBit_ones hl]

@[simp] theorem size_cmpB (B : Array Nat) (c : Comparator) : (cmpB B c).size = B.size := by
  simp [cmpB]

/-- On `Bool` a comparator is `(and, or)`. -/
theorem cmp_le01 (v : Nat → Bool) (c : Comparator) (k : Nat) :
    cmp le01 v c k =
      if k = c.2 then (v c.1 || v c.2) else if k = c.1 then (v c.1 && v c.2) else v k := by
  unfold cmp swapAt le01
  cases hx : v c.1 <;> cases hy : v c.2 <;> by_cases e2 : k = c.2 <;> by_cases e1 : k = c.1 <;>
    simp_all

theorem lane_cmpB {B : Array Nat} {c : Comparator} (h1 : c.1 < B.size) (h2 : c.2 < B.size)
    (l : Nat) : lane (cmpB B c) l = cmp le01 (lane B l) c := by
  funext k
  rw [cmp_le01]
  simp only [lane, cmpB, getD_setIfInBounds, Array.size_setIfInBounds, h1, h2, and_true]
  by_cases e2 : k = c.2 <;> by_cases e1 : k = c.1 <;> simp only [e1, e2, ite_true, ite_false] <;>
    (try split) <;> simp [Nat.testBit_and, Nat.testBit_or]

@[simp] theorem size_runB (net : List Comparator) (B : Array Nat) : (runB net B).size = B.size := by
  induction net generalizing B with
  | nil => rfl
  | cons c net ih => simp only [runB, List.foldl_cons] at *; rw [ih, size_cmpB]

/-- Running the network on a block runs it on every lane. -/
theorem lane_runB (net : List Comparator) (B : Array Nat)
    (h : ∀ c ∈ net, c.1 < B.size ∧ c.2 < B.size) (l : Nat) :
    lane (runB net B) l = run le01 net (lane B l) := by
  induction net generalizing B with
  | nil => rfl
  | cons c net ih =>
    have hc := h c List.mem_cons_self
    simp only [runB, List.foldl_cons, run_cons] at *
    rw [ih (cmpB B c) (fun d hd => by rw [size_cmpB]; exact h d (List.mem_cons_of_mem _ hd)),
      lane_cmpB hc.1 hc.2]

theorem allBelow_eq_true (f : Nat → Bool) (n : Nat) :
    allBelow f n = true ↔ ∀ k, k < n → f k = true := by
  induction n with
  | zero => simp [allBelow]
  | succ n ih =>
    simp only [allBelow, Bool.and_eq_true, ih]
    constructor
    · rintro ⟨h1, h2⟩ k hk
      rcases Nat.lt_succ_iff_lt_or_eq.mp hk with hk | rfl
      · exact h2 k hk
      · exact h1
    · intro h; exact ⟨h n (Nat.lt_succ_self n), fun k hk => h k (Nat.lt_succ_of_lt hk)⟩

/-- A lane that satisfies every constraint is not in `badMask`. -/
theorem testBit_badMask {l : Nat} (hl : l < 54) (P : List Comparator) (B : Array Nat)
    (h : ∀ c ∈ P, le01 (lane B l c.1) (lane B l c.2) = true) :
    (badMask P B).testBit l = false := by
  suffices ∀ acc, acc.testBit l = false →
      (P.foldl (fun acc c => acc ||| (B.getD c.1 0 &&& (B.getD c.2 0 ^^^ ones))) acc).testBit l =
        false from this 0 (Nat.zero_testBit l)
  induction P with
  | nil => intro acc h0; exact h0
  | cons c P ih =>
    intro acc h0
    simp only [List.foldl_cons]
    apply ih (fun d hd => h d (List.mem_cons_of_mem _ hd))
    have hc := h c List.mem_cons_self
    simp only [lane, le01] at hc
    rw [Nat.testBit_or, Nat.testBit_and, testBit_xor_ones hl, h0]
    revert hc; cases (B.getD c.1 0).testBit l <;> cases (B.getD c.2 0).testBit l <;> simp

/-- `sortedB` checks every lane set in `ok`. -/
theorem sorted_of_sortedB {n ok : Nat} {B : Array Nat} (h : sortedB n ok B = true) {l : Nat}
    (hl : l < 54) (hok : ok.testBit l = true) : Sorted le01 n (lane B l) := by
  intro k hk
  have := (allBelow_eq_true _ _).mp h k (by omega)
  simp only [beq_iff_eq] at this
  have hb := congrArg (fun x => x.testBit l) this
  simp only [Nat.testBit_and, testBit_xor_ones hl, hok, Nat.zero_testBit, Bool.and_true] at hb
  simp only [lane, le01]
  revert hb; cases (B.getD k 0).testBit l <;> cases (B.getD (k + 1) 0).testBit l <;> simp

/-! ## Lane patterns -/

/-- The lane digit of a pair: `(0,0) ↦ 0`, `(0,1) ↦ 1`, `(1,1) ↦ 2`. -/
def digit (x y : Bool) : Nat := if x then 2 else if y then 1 else 0

/-- The digit of lane pair `p`, or `0` if there is none. -/
def dig (w : Nat → Bool) (lp : List Comparator) (p : Nat) : Nat :=
  match lp[p]? with
  | some c => digit (w c.1) (w c.2)
  | none => 0

/-- The lane of a block that holds the 0-1 vector `w`. -/
def laneIdx (w : Nat → Bool) (lp : List Comparator) (ls : Option Nat) : Nat :=
  dig w lp 0 + 3 * dig w lp 1 + 9 * dig w lp 2 +
    27 * (match ls with | some s => if w s then 1 else 0 | none => 0)

/-- The pattern constants, checked on all 54 lanes by the kernel. -/
theorem patterns_key : ∀ d0 : Fin 3, ∀ d1 : Fin 3, ∀ d2 : Fin 3, ∀ s : Fin 2,
    let L := d0.val + 3 * d1.val + 9 * d2.val + 27 * s.val
    L < 54 ∧
    (patA 0).testBit L = (d0.val == 2) ∧ (patB 0).testBit L = (d0.val != 0) ∧
    (patA 1).testBit L = (d1.val == 2) ∧ (patB 1).testBit L = (d1.val != 0) ∧
    (patA 2).testBit L = (d2.val == 2) ∧ (patB 2).testBit L = (d2.val != 0) ∧
    patS.testBit L = (s.val == 1) := by
  decide

theorem digit_lt (x y : Bool) : digit x y < 3 := by
  cases x <;> cases y <;> decide

theorem dig_lt (w : Nat → Bool) (lp : List Comparator) (p : Nat) : dig w lp p < 3 := by
  unfold dig; split
  · exact digit_lt _ _
  · decide

theorem digit_two {x y : Bool} (h : le01 x y = true) : (digit x y == 2) = x := by
  cases x <;> cases y <;> simp_all [digit, le01]

theorem digit_ne_zero {x y : Bool} (h : le01 x y = true) : (digit x y != 0) = y := by
  cases x <;> cases y <;> simp_all [digit, le01]

theorem laneIdx_lt (w : Nat → Bool) (lp : List Comparator) (ls : Option Nat) :
    laneIdx w lp ls < 54 := by
  have hs : (match ls with | some s => if w s then 1 else 0 | none => 0) < 2 := by
    split
    · split <;> decide
    · decide
  exact (patterns_key ⟨_, dig_lt w lp 0⟩ ⟨_, dig_lt w lp 1⟩ ⟨_, dig_lt w lp 2⟩ ⟨_, hs⟩).1

/-- Lane `laneIdx` reads `w` on the channels of lane pair `q`. -/
theorem pat_bits (w : Nat → Bool) (lp : List Comparator) (ls : Option Nat) {q : Nat}
    (hq : q < lp.length) (hlen : lp.length ≤ 3) (hle : le01 (w lp[q].1) (w lp[q].2) = true) :
    (patA q).testBit (laneIdx w lp ls) = w lp[q].1 ∧
    (patB q).testBit (laneIdx w lp ls) = w lp[q].2 := by
  have hs : (match ls with | some s => if w s then 1 else 0 | none => 0) < 2 := by
    split
    · split <;> decide
    · decide
  have key := patterns_key ⟨_, dig_lt w lp 0⟩ ⟨_, dig_lt w lp 1⟩ ⟨_, dig_lt w lp 2⟩ ⟨_, hs⟩
  simp only at key
  have hd : dig w lp q = digit (w lp[q].1) (w lp[q].2) := by
    simp [dig, List.getElem?_eq_getElem hq]
  unfold laneIdx
  rcases (by omega : q = 0 ∨ q = 1 ∨ q = 2) with rfl | rfl | rfl
  · rw [key.2.1, key.2.2.1, hd, digit_two hle, digit_ne_zero hle]; exact ⟨rfl, rfl⟩
  · rw [key.2.2.2.1, key.2.2.2.2.1, hd, digit_two hle, digit_ne_zero hle]; exact ⟨rfl, rfl⟩
  · rw [key.2.2.2.2.2.1, key.2.2.2.2.2.2.1, hd, digit_two hle, digit_ne_zero hle]
    exact ⟨rfl, rfl⟩

theorem patS_bit (w : Nat → Bool) (lp : List Comparator) (s : Nat) :
    patS.testBit (laneIdx w lp (some s)) = w s := by
  have hs : (if w s then 1 else 0) < 2 := by split <;> decide
  have key := patterns_key ⟨_, dig_lt w lp 0⟩ ⟨_, dig_lt w lp 1⟩ ⟨_, dig_lt w lp 2⟩ ⟨_, hs⟩
  simp only at key
  unfold laneIdx
  rw [key.2.2.2.2.2.2.2]
  cases w s <;> rfl

/-- The value a channel ends up with after `writePairs`: some pattern of a pair that contains
it, or its old value if no pair does (stated for an arbitrary property `Q` of the value). -/
theorem writePairs_inv (Q : Nat → Prop) (c : Nat) :
    ∀ (ps : List Comparator) (m : Nat) (B : Array Nat), c < B.size →
    (∀ q (h : q < ps.length), ps[q].1 = c → Q (patA (m + q))) →
    (∀ q (h : q < ps.length), ps[q].2 = c → Q (patB (m + q))) →
    ((∀ d ∈ ps, d.1 ≠ c ∧ d.2 ≠ c) → Q (B.getD c 0)) →
    Q ((writePairs ps m B).getD c 0)
  | [], _, _, _, _, _, h0 => h0 (by simp)
  | d :: ds, m, B, hc, hA, hB, h0 => by
    simp only [writePairs]
    apply writePairs_inv Q c ds (m + 1) _ (by simp [hc])
    · intro q hq e
      have := hA (q + 1) (by simp; omega) (by simpa using e)
      rwa [show m + (q + 1) = m + 1 + q by omega] at this
    · intro q hq e
      have := hB (q + 1) (by simp; omega) (by simpa using e)
      rwa [show m + (q + 1) = m + 1 + q by omega] at this
    · intro hds
      rw [getD_setIfInBounds, getD_setIfInBounds, Array.size_setIfInBounds]
      by_cases e2 : c = d.2
      · have : d.2 < B.size := e2 ▸ hc
        simp only [e2, this, and_self, ite_true]
        exact hB 0 (by simp) (by simp [e2])
      · by_cases e1 : c = d.1
        · have : d.1 < B.size := e1 ▸ hc
          have e12 : d.1 ≠ d.2 := e1 ▸ e2
          simp only [e1, e12, this, false_and, and_self, ite_true, ite_false]
          simpa using hA 0 (by simp) (by simp [e1])
        · simp only [e2, false_and, ite_false, e1]
          apply h0
          intro e he
          rcases List.mem_cons.mp he with rfl | he
          · exact ⟨Ne.symm e1, Ne.symm e2⟩
          · exact hds e he

@[simp] theorem size_writePairs (ps : List Comparator) (m : Nat) (B : Array Nat) :
    (writePairs ps m B).size = B.size := by
  induction ps generalizing m B with
  | nil => rfl
  | cons d ds ih => simp [writePairs, ih]

@[simp] theorem size_writeLanes (lp : List Comparator) (ls : Option Nat) (B : Array Nat) :
    (writeLanes lp ls B).size = B.size := by
  unfold writeLanes; split <;> simp

/-- After `writeLanes`, lane `laneIdx w` reads `w` on every lane channel. -/
theorem lane_writeLanes_of_isLane {lp : List Comparator} {ls : Option Nat} {B : Array Nat}
    {w : Nat → Bool} (hlen : lp.length ≤ 3) (hle : ∀ d ∈ lp, le01 (w d.1) (w d.2) = true)
    {c : Nat} (hc : c < B.size) (hl : isLane lp ls c = true) :
    lane (writeLanes lp ls B) (laneIdx w lp ls) c = w c := by
  simp only [lane, writeLanes]
  apply writePairs_inv (fun x => x.testBit (laneIdx w lp ls) = w c) c lp 0
  · split <;> simp [hc]
  · intro q hq e
    have := (pat_bits w lp ls hq hlen (hle _ (List.getElem_mem hq))).1
    simpa [e] using this
  · intro q hq e
    have := (pat_bits w lp ls hq hlen (hle _ (List.getElem_mem hq))).2
    simpa [e] using this
  · intro hnot
    simp only [isLane, Bool.or_eq_true, List.any_eq_true, beq_iff_eq] at hl
    rcases hl with ⟨d, hd, h⟩ | h
    · rcases h with h | h
      · exact absurd h (hnot d hd).1
      · exact absurd h (hnot d hd).2
    · subst h
      simp only [getD_setIfInBounds, hc, and_self, ite_true]
      exact patS_bit w lp c

/-- `writeLanes` leaves every other channel alone. -/
theorem getD_writeLanes_of_not_isLane {lp : List Comparator} {ls : Option Nat} {B : Array Nat}
    {c : Nat} (hc : c < B.size) (hl : isLane lp ls c = false) :
    (writeLanes lp ls B).getD c 0 = B.getD c 0 := by
  simp only [isLane, Bool.or_eq_false_iff, List.any_eq_false, Bool.or_eq_true, beq_iff_eq,
    not_or] at hl
  simp only [writeLanes]
  apply writePairs_inv (fun x => x = B.getD c 0) c lp 0
  · split <;> simp [hc]
  · intro q hq e; exact absurd e (hl.1 _ (List.getElem_mem hq)).1
  · intro q hq e; exact absurd e (hl.1 _ (List.getElem_mem hq)).2
  · intro _
    split
    · rename_i s
      rw [getD_setIfInBounds]
      have : c ≠ s := fun e => by simp [e] at hl
      simp [this]
    · rfl

/-! ## The search -/

theorem valid_iff (n : Nat) (net : List Comparator) :
    Valid n net = true ↔ ∀ c ∈ net, c.1 < c.2 ∧ c.2 < n := by
  simp [Valid, List.all_eq_true]

/-- One leaf: if the searched channels hold `w` (in every lane) then `R` sorts `w`. -/
theorem leafOK_sound {n : Nat} {P R lp : List Comparator} {ls : Option Nat} {B : Array Nat}
    (h : leafOK n P R lp ls B = true) (hB : B.size = n) (hv : Valid n (P ++ R) = true)
    (hlen : lp.length ≤ 3) (hlp : ∀ d ∈ lp, d ∈ P) {w : Nat → Bool}
    (hw : ∀ d ∈ P, le01 (w d.1) (w d.2) = true)
    (hagree : ∀ c, c < n → isLane lp ls c = false → B.getD c 0 = enc (w c)) :
    Sorted le01 n (run le01 R w) := by
  have hv' := (valid_iff n _).mp hv
  have hL := laneIdx_lt w lp ls
  let L := laneIdx w lp ls
  let B' := writeLanes lp ls B
  have hB' : B'.size = n := by simp [B', hB]
  -- lane `L` of the filled-in block is `w` on the first `n` channels
  have hlane : ∀ c, c < n → lane B' L c = w c := by
    intro c hc
    cases hl : isLane lp ls c
    · simp only [lane, B', getD_writeLanes_of_not_isLane (hB ▸ hc) hl, hagree c hc hl]
      exact testBit_enc hL _
    · exact lane_writeLanes_of_isLane hlen (fun d hd => hw d (hlp d hd)) (hB ▸ hc) hl
  have hbad : (badMask P B').testBit L = false := by
    apply testBit_badMask hL
    intro d hd
    have := hv' d (List.mem_append_left _ hd)
    rw [hlane d.1 (by omega), hlane d.2 this.2]
    exact hw d hd
  have hok : (badMask P B' ^^^ ones).testBit L = true := by
    rw [testBit_xor_ones hL, hbad]; rfl
  have hs := sorted_of_sortedB h hL hok
  rw [lane_runB R B' (fun d hd => by
    have := hv' d (List.mem_append_right _ hd); rw [hB']; omega)] at hs
  have hR : ∀ d ∈ R, d.1 < n ∧ d.2 < n := fun d hd => by
    have := hv' d (List.mem_append_right _ hd); omega
  have hc := run_congr le01 hR hlane
  intro k hk
  rw [← hc k (by omega), ← hc (k + 1) hk]
  exact hs k hk

theorem enc_false : enc false = 0 := rfl
theorem enc_true : enc true = ones := rfl

/-- The search covers every 0-1 vector that satisfies the searched pairs. -/
theorem dfs_sound {n : Nat} {P R lp : List Comparator} {ls : Option Nat}
    (hv : Valid n (P ++ R) = true) (hlen : lp.length ≤ 3) (hlp : ∀ d ∈ lp, d ∈ P)
    {w : Nat → Bool} (hw : ∀ d ∈ P, le01 (w d.1) (w d.2) = true) :
    ∀ (ps : List Piece) (B : Array Nat), dfs n P R lp ls ps B = true → B.size = n →
      (∀ i j, Piece.pair i j ∈ ps → le01 (w i) (w j) = true) →
      (∀ c, c < n → isLane lp ls c = false → (∀ p ∈ ps, c ∉ p.chans) →
        B.getD c 0 = enc (w c)) →
      Sorted le01 n (run le01 R w)
  | [], B, h, hB, _, hagree =>
    leafOK_sound h hB hv hlen hlp hw (fun c hc hl => hagree c hc hl (by simp))
  | .pair i j :: ps, B, h, hB, hpairs, hagree => by
    have hij := hpairs i j List.mem_cons_self
    let B1 := (B.setIfInBounds i (enc (w i))).setIfInBounds j (enc (w j))
    have h1 : dfs n P R lp ls ps B1 = true := by
      simp only [dfs, Bool.and_eq_true] at h
      simp only [B1]
      revert hij; cases w i <;> cases w j <;> simp [le01, enc_false, enc_true, h]
    apply dfs_sound hv hlen hlp hw ps B1 h1 (by simp [B1, hB])
      (fun a b hab => hpairs a b (List.mem_cons_of_mem _ hab))
    intro c hc hl hps
    simp only [B1, getD_setIfInBounds, Array.size_setIfInBounds]
    by_cases e2 : c = j
    · have hj : j < B.size := by omega
      simp [e2, hj]
    · by_cases e1 : c = i
      · have hi : i < B.size := by omega
        simp [e1, hi, show i ≠ j from e1 ▸ e2]
      · simp only [e2, e1, false_and, ite_false]
        apply hagree c hc hl
        intro p hp
        rcases List.mem_cons.mp hp with rfl | hp
        · simp [Piece.chans, e1, e2]
        · exact hps p hp
  | .single s :: ps, B, h, hB, hpairs, hagree => by
    let B1 := B.setIfInBounds s (enc (w s))
    have h1 : dfs n P R lp ls ps B1 = true := by
      simp only [dfs, Bool.and_eq_true] at h
      simp only [B1]
      cases w s <;> simp [enc_false, enc_true, h]
    apply dfs_sound hv hlen hlp hw ps B1 h1 (by simp [B1, hB])
      (fun a b hab => hpairs a b (List.mem_cons_of_mem _ hab))
    intro c hc hl hps
    simp only [B1, getD_setIfInBounds]
    by_cases e : c = s
    · have hs : s < B.size := by omega
      simp [e, hs]
    · simp only [e, false_and, ite_false]
      apply hagree c hc hl
      intro p hp
      rcases List.mem_cons.mp hp with rfl | hp
      · simp [Piece.chans, e]
      · exact hps p hp

/-- `checkWith` is sound for any lane/search split. -/
theorem checkWith_sound {n : Nat} {L1 R lp : List Comparator} {ls : Option Nat}
    {pieces : List Piece} (h : checkWith n L1 R lp ls pieces = true) (v : Nat → Bool) :
    Sorted le01 n (run le01 (L1 ++ R) v) := by
  simp only [checkWith, Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true,
    List.elem_iff, List.contains] at h
  obtain ⟨⟨⟨⟨⟨⟨hv, hdis⟩, hlen⟩, hlp⟩, hpc⟩, hcov⟩, hdfs⟩ := h
  rw [run_append]
  have hw := first_layer_ordered le01_total L1 hdis v
  apply dfs_sound hv hlen hlp hw pieces _ hdfs (by simp)
  · intro i j hp
    have := hpc _ hp
    simp only [List.elem_iff] at this
    exact hw _ this
  · intro c hc hl hps
    have := (allBelow_eq_true _ _).mp hcov c hc
    simp only [hl, Bool.false_or, List.any_eq_true, List.elem_iff] at this
    obtain ⟨p, hp, hcp⟩ := this
    exact absurd hcp (hps p hp)

end Check

/-- **Checker soundness.** If `check n layers` returns `true`, the network sorts every input
on `n` channels, for every key type and every total preorder. -/
theorem check_sound {n : Nat} {layers : List (List Comparator)} (h : check n layers = true) :
    Sorts.{u} n layers.flatten := by
  match layers, h with
  | [], h =>
    simp only [check, decide_eq_true_eq] at h
    intro α le _ v k hk
    omega
  | L1 :: rest, h =>
    simp only [check] at h
    apply zero_one_principle
    intro v
    rw [List.flatten_cons]
    exact Check.checkWith_sound h v

/-- `checkFlat` soundness: the flat comparator list sorts every input on `n` channels. -/
theorem checkFlat_sound {n : Nat} {net : List Comparator} (h : checkFlat n net = true) :
    Sorts.{u} n net := by
  have := check_sound.{u} (n := n) (layers := [net.take (Check.layerPrefix net),
    net.drop (Check.layerPrefix net)]) h
  simpa [List.flatten, List.take_append_drop] using this

end Sortnet
