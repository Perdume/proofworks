import Sortnet.KChecker
import Sortnet.Soundness

/-! # Soundness of the kernel checker `kcheck` -/

universe u

namespace Sortnet.K

open Check

theorem testBit_of_lt {x W l : Nat} (h : x < 2 ^ W) (hl : W ≤ l) : x.testBit l = false :=
  Nat.testBit_lt_two_pow (Nat.lt_of_lt_of_le h (Nat.pow_le_pow_right (by decide) hl))

theorem spread_lt {W : Nat} {f : Nat → Nat} (hf : ∀ d, f d < 2 ^ W) :
    ∀ r, spread W f r < 2 ^ (r * W)
  | 0 => by simp [spread]
  | r + 1 => by
    simp only [spread]
    have hle : r * W ≤ (r + 1) * W := Nat.mul_le_mul_right W (Nat.le_succ r)
    have h1 : spread W f r < 2 ^ ((r + 1) * W) :=
      Nat.lt_of_lt_of_le (spread_lt hf r) (Nat.pow_le_pow_right (by decide) hle)
    have h2 : f r <<< (r * W) < 2 ^ ((r + 1) * W) := by
      rw [Nat.shiftLeft_eq, Nat.succ_mul, Nat.pow_add, Nat.mul_comm (2 ^ (r * W))]
      exact Nat.mul_lt_mul_of_lt_of_le (hf r) (Nat.le_refl _) (Nat.two_pow_pos _)
    exact Nat.or_lt_two_pow h1 h2

theorem testBit_spread {W : Nat} {f : Nat → Nat} (hf : ∀ d, f d < 2 ^ W) {d l : Nat}
    (hl : l < W) : ∀ r, d < r → (spread W f r).testBit (d * W + l) = (f d).testBit l
  | 0, h => absurd h (Nat.not_lt_zero _)
  | r + 1, h => by
    simp only [spread, Nat.testBit_or, Nat.testBit_shiftLeft]
    rcases Nat.lt_succ_iff_lt_or_eq.mp h with h | rfl
    · have e : (d + 1) * W ≤ r * W := Nat.mul_le_mul_right W h
      rw [Nat.succ_mul] at e
      rw [testBit_spread hf hl r h]
      simp [show ¬ (d * W + l ≥ r * W) by omega]
    · rw [testBit_of_lt (spread_lt hf d) (Nat.le_add_right _ _)]
      simp

theorem width_pos : ∀ ps : List Piece, 0 < width ps
  | [] => by decide
  | p :: ps => Nat.mul_pos (by cases p <;> simp [radix]) (width_pos ps)

theorem ones_lt (W : Nat) : ones W < 2 ^ W := by
  unfold ones; have := Nat.two_pow_pos W; omega

theorem testBit_ones' {W l : Nat} (hl : l < W) : (ones W).testBit l = true := by
  rw [ones, Nat.testBit_two_pow_sub_one]; simp [hl]

theorem word_lt (a : Nat → Bool) (c : Nat) : ∀ ps : List Piece, word a c ps < 2 ^ width ps
  | [] => by simp only [word, width]; split <;> decide
  | p :: ps => by
    simp only [word, width]
    split
    · apply spread_lt
      intro d; split
      · exact ones_lt _
      · exact Nat.two_pow_pos _
    · exact spread_lt (fun _ => word_lt a c ps) _

/-- The state of a piece in the vector `w`. -/
def digitP (w : Nat → Bool) : Piece → Nat
  | .pair i j => digit (w i) (w j)
  | .single s => if w s then 1 else 0

/-- The lane of a box that holds `w` (first piece most significant). -/
def laneOf (w : Nat → Bool) : List Piece → Nat
  | [] => 0
  | p :: ps => digitP w p * width ps + laneOf w ps

theorem digitP_lt (w : Nat → Bool) (p : Piece) : digitP w p < radix p := by
  cases p with
  | pair i j => exact digit_lt _ _
  | single s => simp only [digitP, radix]; split <;> decide

theorem laneOf_lt (w : Nat → Bool) : ∀ ps : List Piece, laneOf w ps < width ps
  | [] => by simp [laneOf, width]
  | p :: ps => by
    simp only [laneOf, width]
    have h1 := laneOf_lt w ps
    have h2 : (digitP w p + 1) * width ps ≤ radix p * width ps :=
      Nat.mul_le_mul_right _ (digitP_lt w p)
    rw [Nat.succ_mul] at h2
    omega

theorem pbit_digitP {w : Nat → Bool} {p : Piece} {c : Nat} (hc : p.chans.contains c = true)
    (hp : ∀ i j, p = .pair i j → le01 (w i) (w j) = true) : pbit p (digitP w p) c = w c := by
  cases p with
  | pair i j =>
    have hle := hp i j rfl
    simp only [Piece.chans, List.contains_cons, List.contains_nil, Bool.or_false,
      Bool.or_eq_true, beq_iff_eq] at hc
    simp only [pbit, digitP]
    by_cases e : c = i
    · subst e; simp [digit_two hle]
    · have : c = j := by rcases hc with h | h <;> simp_all
      subst this; simp [e, digit_ne_zero hle]
  | single s =>
    simp only [Piece.chans, List.contains_cons, List.contains_nil, Bool.or_false,
      beq_iff_eq] at hc
    subst hc; simp only [pbit, digitP]; cases w c <;> rfl

/-- Lane `laneOf w ps` of channel `c`'s word reads `w c` if `c` belongs to a piece and `a c`
otherwise. -/
theorem word_testBit (a w : Nat → Bool) (c : Nat) :
    ∀ ps : List Piece, (∀ i j, Piece.pair i j ∈ ps → le01 (w i) (w j) = true) →
      (word a c ps).testBit (laneOf w ps) =
        if ps.any (fun p => p.chans.contains c) then w c else a c
  | [], _ => by simp only [word, laneOf, List.any_nil]; split <;> simp_all
  | p :: ps, hw => by
    have hl := laneOf_lt w ps
    have hd := digitP_lt w p
    simp only [word, laneOf, List.any_cons]
    split
    · rename_i hc
      rw [testBit_spread (fun d => by split; exact ones_lt _; exact Nat.two_pow_pos _)
        hl _ hd]
      simp only [hc, Bool.true_or, ite_true]
      split
      · rename_i hb; rw [testBit_ones' hl, ← hb]
        exact pbit_digitP hc (fun i j e => hw i j (e ▸ List.mem_cons_self))
      · rename_i hb; rw [Nat.zero_testBit]
        have := pbit_digitP hc (fun i j e => hw i j (e ▸ List.mem_cons_self))
        simp_all
    · rename_i hc
      have hc' : c ∉ p.chans := by simpa using hc
      rw [testBit_spread (fun _ => word_lt a c ps) hl _ hd,
        word_testBit a w c ps (fun i j h => hw i j (List.mem_cons_of_mem _ h))]
      simp [hc']

theorem getD_block {n : Nat} {lps : List Piece} {a : Nat → Bool} {c : Nat} (hc : c < n) :
    (block n lps a).getD c 0 = word a c lps := by
  simp [block, Array.getD, hc]

@[simp] theorem size_block (n : Nat) (lps : List Piece) (a : Nat → Bool) :
    (block n lps a).size = n := by
  simp [block]

theorem sorted_of_sortedK {n : Nat} {B : Array Nat} (h : sortedK n B = true) (l : Nat) :
    Sorted le01 n (lane B l) := by
  intro k hk
  have := (allBelow_eq_true _ _).mp h k (by omega)
  simp only [beq_iff_eq] at this
  have hb := congrArg (fun x => x.testBit l) this
  simp only [Nat.testBit_and] at hb
  simp only [lane, le01]
  revert hb; cases (B.getD k 0).testBit l <;> cases (B.getD (k + 1) 0).testBit l <;> simp

theorem pairsFrom_mem {L1 : List Comparator} {ps : List Piece} (h : pairsFrom L1 ps = true)
    {i j : Nat} (hp : Piece.pair i j ∈ ps) : (i, j) ∈ L1 := by
  have := List.all_eq_true.mp h _ hp
  simpa using this

/-- One box: if `a` agrees with `w` on every channel outside the box pieces, `R` sorts `w`. -/
theorem box_sound {n : Nat} {R : List Comparator} {lps : List Piece} {a : Nat → Bool}
    (h : sortedK n (runB R (block n lps a)) = true) (hR : ∀ c ∈ R, c.1 < n ∧ c.2 < n)
    {w : Nat → Bool} (hw : ∀ i j, Piece.pair i j ∈ lps → le01 (w i) (w j) = true)
    (hagree : ∀ c, c < n → lps.any (fun p => p.chans.contains c) = false → a c = w c) :
    Sorted le01 n (run le01 R w) := by
  let L := laneOf w lps
  have hlane : ∀ c, c < n → lane (block n lps a) L c = w c := by
    intro c hc
    simp only [lane, getD_block hc, L, word_testBit a w c lps hw]
    split
    · rfl
    · rename_i hn; exact hagree c hc (by simpa using hn)
  have hs := sorted_of_sortedK h L
  rw [lane_runB R _ (fun d hd => by rw [size_block]; exact hR d hd)] at hs
  have hc := run_congr le01 hR hlane
  intro k hk
  rw [← hc k (by omega), ← hc (k + 1) hk]
  exact hs k hk

/-- The enumeration of the outer pieces covers every vector that satisfies their pairs. -/
theorem kdfs_sound {n : Nat} {R : List Comparator} {lps : List Piece}
    (hR : ∀ c ∈ R, c.1 < n ∧ c.2 < n) {w : Nat → Bool}
    (hw : ∀ i j, Piece.pair i j ∈ lps → le01 (w i) (w j) = true) :
    ∀ (ops : List Piece) (a : Nat → Bool), kdfs n R lps ops a = true →
      (∀ i j, Piece.pair i j ∈ ops → le01 (w i) (w j) = true) →
      (∀ c, c < n → lps.any (fun p => p.chans.contains c) = false →
        (∀ p ∈ ops, c ∉ p.chans) → a c = w c) →
      Sorted le01 n (run le01 R w)
  | [], a, h, _, hagree => box_sound h hR hw (fun c hc hl => hagree c hc hl (by simp))
  | .pair i j :: ps, a, h, hpairs, hagree => by
    have hij := hpairs i j List.mem_cons_self
    let a1 := upd (upd a i (w i)) j (w j)
    have h1 : kdfs n R lps ps a1 = true := by
      simp only [kdfs, Bool.and_eq_true] at h
      simp only [a1]
      revert hij; cases w i <;> cases w j <;> simp [le01, h]
    apply kdfs_sound hR hw ps a1 h1 (fun a b hab => hpairs a b (List.mem_cons_of_mem _ hab))
    intro c hc hl hps
    simp only [a1, upd]
    by_cases e2 : c = j
    · simp [e2]
    · by_cases e1 : c = i
      · simp [e1, show i ≠ j from e1 ▸ e2]
      · simp only [e2, e1, ite_false]
        apply hagree c hc hl
        intro p hp
        rcases List.mem_cons.mp hp with rfl | hp
        · simp [Piece.chans, e1, e2]
        · exact hps p hp
  | .single s :: ps, a, h, hpairs, hagree => by
    let a1 := upd a s (w s)
    have h1 : kdfs n R lps ps a1 = true := by
      simp only [kdfs, Bool.and_eq_true] at h
      simp only [a1]
      cases w s <;> simp [h]
    apply kdfs_sound hR hw ps a1 h1 (fun a b hab => hpairs a b (List.mem_cons_of_mem _ hab))
    intro c hc hl hps
    simp only [a1, upd]
    by_cases e : c = s
    · simp [e]
    · simp only [e, ite_false]
      apply hagree c hc hl
      intro p hp
      rcases List.mem_cons.mp hp with rfl | hp
      · simp [Piece.chans, e]
      · exact hps p hp

theorem kcheckWith_sound {n : Nat} {L1 R : List Comparator} {lps ops : List Piece}
    (h : kcheckWith n L1 R lps ops = true) (v : Nat → Bool) :
    Sorted le01 n (run le01 (L1 ++ R) v) := by
  simp only [kcheckWith, Bool.and_eq_true] at h
  obtain ⟨⟨⟨⟨⟨hv, hdis⟩, hl⟩, ho⟩, hcov⟩, hdfs⟩ := h
  have hv' := (valid_iff n _).mp hv
  have hR : ∀ c ∈ R, c.1 < n ∧ c.2 < n := fun c hc => by
    have := hv' c (List.mem_append_right _ hc); omega
  rw [run_append]
  have hw := first_layer_ordered le01_total L1 hdis v
  apply kdfs_sound hR (fun i j hp => hw _ (pairsFrom_mem hl hp)) ops _ hdfs
    (fun i j hp => hw _ (pairsFrom_mem ho hp))
  intro c hc hlc hps
  have := (allBelow_eq_true _ _).mp hcov c hc
  simp only [List.any_append, hlc, Bool.false_or, List.any_eq_true] at this
  obtain ⟨p, hp, hcp⟩ := this
  exact absurd (by simpa using hcp) (hps p hp)

end K

/-- **Kernel checker soundness.** If `kcheck n layers` returns `true`, the network sorts every
input on `n` channels. -/
theorem kcheck_sound {n : Nat} {layers : List (List Comparator)} (h : kcheck n layers = true) :
    Sorts.{u} n layers.flatten := by
  match layers, h with
  | [], h =>
    simp only [kcheck, decide_eq_true_eq] at h
    intro α le _ v k hk
    omega
  | L1 :: rest, h =>
    simp only [kcheck] at h
    apply zero_one_principle
    intro v
    rw [List.flatten_cons]
    exact K.kcheckWith_sound h v

/-- `kcheckFlat` soundness. -/
theorem kcheckFlat_sound {n : Nat} {net : List Comparator} (h : kcheckFlat n net = true) :
    Sorts.{u} n net := by
  have := kcheck_sound.{u} (n := n) (layers := [net.take (Check.layerPrefix net),
    net.drop (Check.layerPrefix net)]) h
  simpa [List.flatten, List.take_append_drop] using this

namespace K

open Check

theorem kdfs_eq_all {n : Nat} {R : List Comparator} {lps : List Piece} :
    ∀ (ops : List Piece) (a : Nat → Bool),
      kdfs n R lps ops a = (kleaves ops a).all (fun a => sortedK n (runB R (block n lps a)))
  | [], a => by simp [kdfs, kleaves]
  | .pair i j :: ps, a => by
    simp only [kdfs, kleaves, List.all_append, kdfs_eq_all ps, Bool.and_assoc]
  | .single s :: ps, a => by
    simp only [kdfs, kleaves, List.all_append, kdfs_eq_all ps]

end K

/-- `kcheck` from its preliminary checks and every box, each proved separately. -/
theorem kcheck_of_boxes {n : Nat} {layers : List (List Comparator)}
    (h0 : K.kprelim n layers = true)
    (h : ∀ i, i < (K.kboxes n layers).length → K.kbox n layers (K.kboxes n layers)[i]! = true) :
    kcheck n layers = true := by
  match layers, h0, h with
  | [], h0, _ => simp [K.kprelim] at h0
  | L1 :: rest, h0, h =>
    simp only [K.kprelim] at h0
    simp only [K.kboxes, K.kbox] at h
    simp only [kcheck, K.kcheckWith, h0, Bool.true_and, K.kdfs_eq_all, List.all_eq_true]
    intro a ha
    obtain ⟨i, hi, rfl⟩ := List.mem_iff_getElem.mp ha
    have := h i hi
    rwa [getElem!_pos _ i hi] at this

theorem flatLayers_flatten (net : List Comparator) : (flatLayers net).flatten = net := by
  simp [flatLayers, List.take_append_drop]

end Sortnet
