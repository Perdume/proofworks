import Minmax.Results

/-!
# `M(3) = 6` with no external computation

`minOps3` takes the circuit bound for three inputs as a hypothesis (the DRAT certificate
`certs/SORT3_lb6.cert`). Here that bound is proved in Lean: an exhaustive search over the sets
of truth tables that circuits with at most five gates can reach, run in the kernel.

A set of truth tables of three variables (numbers below `2^8 = 256`) is a 256-bit mask. Adding
a gate to a circuit adds one value `a &&& b` or `a ||| b` with `a`, `b` in the set, so the mask
of the signals of a circuit with `d` gates is reachable in `d` steps of `expand` from the mask
of the inputs (`reach_signals`). `checkFrom` walks the reachable masks level by level, removing
repeats with a merge sort, and `check3` says that no mask reachable in at most five steps holds
`THR_1`, `THR_2` and `THR_3`. Only membership matters for soundness: the merge sort runs on fuel,
and `mem_msort` holds for any fuel.
-/

namespace Minmax

open Medianet

/-! ## Sets of truth tables as bit masks -/

/-- The mask with bit `v` set for every `v` in the list. -/
def maskOf : List Nat → Nat
  | [] => 0
  | v :: l => 2 ^ v ||| maskOf l

theorem testBit_maskOf (l : List Nat) (x : Nat) : (maskOf l).testBit x = decide (x ∈ l) := by
  induction l with
  | nil => simp [maskOf]
  | cons v l ih =>
    simp only [maskOf, Nat.testBit_or, Nat.testBit_two_pow, ih, List.mem_cons]
    by_cases h : x = v
    · subst h; simp
    · simp [h, Ne.symm h]

theorem maskOf_append (l : List Nat) (v : Nat) : maskOf (l ++ [v]) = maskOf l ||| 2 ^ v := by
  apply Nat.eq_of_testBit_eq
  intro x
  simp only [testBit_maskOf, Nat.testBit_or, Nat.testBit_two_pow, List.mem_append,
    List.mem_singleton]
  by_cases h : x = v
  · subst h; simp
  · simp [h, Ne.symm h]

/-- The members below `w` of a mask. -/
def elems (w S : Nat) : List Nat := (List.range w).filter S.testBit

theorem mem_elems {w S x : Nat} : x ∈ elems w S ↔ x < w ∧ S.testBit x = true := by
  simp [elems]

/-- One gate more: the masks `S ∪ {a ∧ b}` and `S ∪ {a ∨ b}` for all `a`, `b` in `S`. -/
def expand (S : Nat) : List Nat :=
  let es := elems 256 S
  es.flatMap fun a => es.flatMap fun b => [S ||| 2 ^ (a &&& b), S ||| 2 ^ (a ||| b)]

theorem mem_expand {S a b : Nat} (ha : a < 256) (hb : b < 256) (hSa : S.testBit a = true)
    (hSb : S.testBit b = true) :
    S ||| 2 ^ (a &&& b) ∈ expand S ∧ S ||| 2 ^ (a ||| b) ∈ expand S := by
  have ha' : a ∈ elems 256 S := mem_elems.2 ⟨ha, hSa⟩
  have hb' : b ∈ elems 256 S := mem_elems.2 ⟨hb, hSb⟩
  constructor
  · simp only [expand, List.mem_flatMap]
    exact ⟨a, ha', b, hb', by simp⟩
  · simp only [expand, List.mem_flatMap]
    exact ⟨a, ha', b, hb', by simp⟩

/-- Masks reachable from `S₀` in exactly `d` steps of `expand`. -/
inductive Reach (S₀ : Nat) : Nat → Nat → Prop
  | base : Reach S₀ 0 S₀
  | step {d S S' : Nat} : Reach S₀ d S → S' ∈ expand S → Reach S₀ (d + 1) S'

/-! ## Merge sort on fuel, with repeats removed -/

/-- Merge two lists, dropping one copy of equal heads. -/
def merge : Nat → List Nat → List Nat → List Nat
  | 0, xs, ys => xs ++ ys
  | _ + 1, [], ys => ys
  | _ + 1, x :: xs, [] => x :: xs
  | f + 1, x :: xs, y :: ys =>
    if x < y then x :: merge f xs (y :: ys)
    else if y < x then y :: merge f (x :: xs) ys
    else x :: merge f xs ys

theorem mem_merge : ∀ (f : Nat) (xs ys : List Nat) (z : Nat),
    z ∈ merge f xs ys ↔ z ∈ xs ∨ z ∈ ys
  | 0, xs, ys, z => by simp [merge]
  | _ + 1, [], ys, z => by simp [merge]
  | _ + 1, x :: xs, [], z => by simp [merge]
  | f + 1, x :: xs, y :: ys, z => by
    simp only [merge]
    split
    · simp only [List.mem_cons, mem_merge f xs (y :: ys) z]
      grind
    · split
      · simp only [List.mem_cons, mem_merge f (x :: xs) ys z]
        grind
      · have hxy : x = y := by omega
        subst hxy
        simp only [List.mem_cons, mem_merge f xs ys z]
        grind

/-- Split a list into the elements at even and at odd positions. -/
def halves : List Nat → List Nat × List Nat
  | [] => ([], [])
  | [x] => ([x], [])
  | x :: y :: r => ((x :: (halves r).1), (y :: (halves r).2))

theorem mem_halves : ∀ (l : List Nat) (z : Nat), z ∈ l ↔ z ∈ (halves l).1 ∨ z ∈ (halves l).2
  | [], z => by simp [halves]
  | [x], z => by simp [halves]
  | x :: y :: r, z => by
    simp only [halves, List.mem_cons]
    have := mem_halves r z
    grind

/-- Merge sort with fuel `f` (depth) that drops repeats. -/
def msort : Nat → List Nat → List Nat
  | 0, l => l
  | f + 1, l =>
    match l with
    | [] => []
    | [x] => [x]
    | l => merge l.length (msort f (halves l).1) (msort f (halves l).2)

theorem mem_msort : ∀ (f : Nat) (l : List Nat) (z : Nat), z ∈ msort f l ↔ z ∈ l
  | 0, l, z => by simp [msort]
  | f + 1, [], z => by simp [msort]
  | f + 1, [x], z => by simp [msort]
  | f + 1, x :: y :: r, z => by
    simp only [msort]
    rw [mem_merge, mem_msort f, mem_msort f]
    exact (mem_halves _ z).symm

/-! ## The search -/

/-- The mask holds all three thresholds of three inputs. -/
def hasT (S : Nat) : Bool :=
  S.testBit (thrTT 3 1) && S.testBit (thrTT 3 2) && S.testBit (thrTT 3 3)

/-- Check level `L` and the levels after it, `f + 1` steps deep in all. -/
def checkFrom : Nat → List Nat → Bool
  | 0, L => L.all (fun S => !hasT S && (expand S).all (fun S' => !hasT S'))
  | f + 1, L => L.all (fun S => !hasT S) && checkFrom f (msort 20 (L.flatMap expand))

/-- No mask reachable from the inputs in at most five steps holds all three thresholds. -/
def check3 : Bool := checkFrom 4 [maskOf (inputs 3)]

/-- The search, run by the kernel: 599 masks on levels 0 to 4 (1, 7, 34, 132, 425) and the
37,330 masks one step after level 4; about 50 s. -/
theorem check3_true : check3 = true := by decide +kernel

theorem checkFrom_sound {S₀ : Nat} : ∀ (f : Nat) (L : List Nat) (d : Nat),
    checkFrom f L = true → (∀ S, Reach S₀ d S → S ∈ L) →
      ∀ e, e ≤ f + 1 → ∀ S, Reach S₀ (d + e) S → hasT S = false
  | 0, L, d, hc, hL, e, he, S, hS => by
    simp only [checkFrom, List.all_eq_true, Bool.and_eq_true, Bool.not_eq_true'] at hc
    rcases Nat.le_one_iff_eq_zero_or_eq_one.1 he with rfl | rfl
    · exact (hc S (hL S hS)).1
    · cases hS with
      | step hT hmem => exact (hc _ (hL _ hT)).2 _ hmem
  | f + 1, L, d, hc, hL, e, he, S, hS => by
    simp only [checkFrom, Bool.and_eq_true, List.all_eq_true, Bool.not_eq_true'] at hc
    rcases Nat.eq_zero_or_pos e with rfl | hpos
    · exact hc.1 S (hL S hS)
    · have hL' : ∀ S, Reach S₀ (d + 1) S → S ∈ msort 20 (L.flatMap expand) := by
        intro S hS
        cases hS with
        | step hT hmem =>
          rw [mem_msort, List.mem_flatMap]
          exact ⟨_, hL _ hT, hmem⟩
      have := checkFrom_sound f _ (d + 1) hc.2 hL' (e - 1) (by omega) S
      rw [show d + 1 + (e - 1) = d + e by omega] at this
      exact this hS

/-! ## Circuits reach their masks -/

theorem wf_cons {nb : Nat} {g : Gate} {gs : List Gate} (h : WF nb (g :: gs)) :
    g.a < nb ∧ g.b < nb ∧ WF (nb + 1) gs := by
  have h0 : g.a < nb + 0 ∧ g.b < nb + 0 := h 0 (by simp)
  refine ⟨by omega, by omega, ?_⟩
  intro j hj
  have := h (j + 1) (by simp; omega)
  simp only [List.getElem_cons_succ] at this
  omega

theorem reach_signals {S₀ : Nat} : ∀ (gs : List Gate) (base : List Nat) (d : Nat),
    Reach S₀ d (maskOf base) → (∀ v ∈ base, v < 256) → WF base.length gs →
      Reach S₀ (d + gs.length) (maskOf (signals base gs))
  | [], base, d, h, _, _ => by simpa [signals] using h
  | g :: gs, base, d, h, hlt, hwf => by
    obtain ⟨ha, hb, hwf'⟩ := wf_cons hwf
    show Reach S₀ (d + (gs.length + 1)) (maskOf (signals (base ++ [g.eval base]) gs))
    have hA : base.getD g.a 0 ∈ base := by
      rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem ha, Option.getD_some]
      exact List.getElem_mem ha
    have hB : base.getD g.b 0 ∈ base := by
      rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hb, Option.getD_some]
      exact List.getElem_mem hb
    have hA' := hlt _ hA
    have hB' := hlt _ hB
    have hstep : maskOf (base ++ [g.eval base]) ∈ expand (maskOf base) := by
      rw [maskOf_append]
      have hm := mem_expand hA' hB' (by rw [testBit_maskOf]; exact decide_eq_true hA)
        (by rw [testBit_maskOf]; exact decide_eq_true hB)
      unfold Gate.eval
      split
      · exact hm.1
      · exact hm.2
    have hlt' : ∀ v ∈ base ++ [g.eval base], v < 256 := by
      intro v hv
      rcases List.mem_append.1 hv with hv | hv
      · exact hlt v hv
      · rw [List.mem_singleton.1 hv]
        unfold Gate.eval
        split
        · exact Nat.and_lt_two_pow (n := 8) _ hB'
        · exact Nat.or_lt_two_pow (n := 8) hA' hB'
    have := reach_signals gs (base ++ [g.eval base]) (d + 1) (Reach.step h hstep) hlt'
      (by simpa using hwf')
    rwa [show d + 1 + gs.length = d + (gs.length + 1) by omega] at this

/-- **`M_3({1,2,3}) ≥ 6`**, proved by the kernel search. -/
theorem sortCircuit3_ge (gs : List Gate) (h : SortCircuit 3 gs) : 6 ≤ gs.length := by
  apply Nat.le_of_not_lt
  intro hlt
  have hin : ∀ v ∈ inputs 3, v < 256 := inputs_lt 3
  have hreach := reach_signals (S₀ := maskOf (inputs 3)) gs (inputs 3) 0 Reach.base hin
    (by rw [length_inputs]; exact h.1)
  have hno := checkFrom_sound (S₀ := maskOf (inputs 3)) 4 [maskOf (inputs 3)] 0 check3_true
    (by intro S hS; cases hS; simp) gs.length (by omega) _ hreach
  have hT : ∀ k, 1 ≤ k → k ≤ 3 →
      (maskOf (signals (inputs 3) gs)).testBit (thrTT 3 k) = true := by
    intro k hk1 hk3
    rw [testBit_maskOf]
    exact decide_eq_true (h.2 k hk1 hk3)
  simp [hasT, hT 1 (by omega) (by omega), hT 2 (by omega) (by omega),
    hT 3 (by omega) (by omega)] at hno

/-- **`M(3) = 6`**, with no hypothesis. -/
theorem minOps3_eq : MinOpsIs 3 6 := minOps3 sortCircuit3_ge

end Minmax
