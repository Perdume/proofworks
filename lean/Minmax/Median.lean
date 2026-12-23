import Minmax.Three

/-!
# Median programs and majority circuits (OP-01)

The reduction of `Minmax.Circuit` holds for every rank, not only for sorting: a correct
program with no precondition that returns rank `r` of its `n` inputs computes, on bit-packed
truth tables, the threshold function `THR_{n-r}`. For the median of an odd number `n` of
values (rank `n / 2`) that is the majority function `MAJ_n = THR_{(n+1)/2}`. So a median
program with `m` operations gives an AND/OR circuit with `m` gates that computes `MAJ_n`, and a
lower bound on such circuits (the DRAT certificates of `research/medianet/exact/certs`) is a
lower bound on median programs.

* `circuit_of_program`: the general reduction, one threshold per requested rank.
* `circuit_of_median`, `le_ops_of_maj`: the median case.
* Upper bounds: the live operations of the median networks of `crates/medianet/kernels`
  (`med3`: 4 of the 6 of `median3.mm`; `median5_exact.mm`: 10; `med7`: 20 of the 26 of
  `median7.mm`), checked like the kernels by `decide +kernel`.
* `minMedianOps3_eq`: the median of 3 takes 4 operations, with no hypothesis (a kernel search
  over the sets of truth tables of three variables, as in `Minmax.Three`).
* `minMedianOps5`, `median7_bounds`: 10 for the median of 5, and 19 or 20 for the median of 7,
  given the circuit lower bounds of `MAJ5_lb10.cert` and of `THR4_7.cert` with
  `THR4_7_g18_r2s_d3.cert` as hypotheses.
-/

namespace Minmax

open Medianet Medianet.Kernels

/-! ## Statements -/

/-- `p` returns the median of `n` values: `n` inputs, no precondition, the `median` spec (rank
`n / 2`), correct for every lawfully ordered type. -/
def MediansN (n : Nat) (p : Program) : Prop :=
  p.n = n ∧ p.pre = .none ∧ p.spec = .median ∧ p.Correct

/-- The median of `n` values takes exactly `m` operations. -/
def MinMedianOpsIs (n m : Nat) : Prop :=
  (∃ p, MediansN n p ∧ ops p = m) ∧ ∀ p, MediansN n p → m ≤ ops p

/-- `gs` is a circuit over the `n` inputs whose signals include `THR_{n - n/2}`: for odd `n`
the majority function `MAJ_n`. -/
def MajCircuit (n : Nat) (gs : List Gate) : Prop :=
  WF n gs ∧ thrTT n (n - n / 2) ∈ signals (inputs n) gs

/-! ## The reduction for any ranks -/

/-- Bit `x` of output `i` of a correct program with no precondition, run on the input truth
tables, is `THR_{n-r}` of `x`, where `r` is the rank that output `i` returns. -/
theorem out_testBit_rank {n : Nat} {p : Program} (hpn : p.n = n) (hpre : p.pre = .none)
    (hcorr : p.Correct) {x : Nat} (hx : x < 2 ^ n) {i : Nat}
    (hi : i < (p.spec.ranks? n).length) (hr : (p.spec.ranks? n)[i] < n) :
    ((run (· &&& ·) (· ||| ·) p (inputs n) ((inputs n).getD 0 0)).getD i 0).testBit x =
      decide (n - (p.spec.ranks? n)[i] ≤ ones n x) := by
  let xs : List Nat := (List.range n).map (fun i => (x.testBit i).toNat)
  let f : Nat → Bool := fun a => decide (0 < a)
  have hf : Mono f := by
    intro a b hab ha
    simp only [f, decide_eq_true_eq] at ha ⊢
    omega
  have hxs : xs.length = n := by simp [xs]
  have hbit : ∀ b : Bool, f b.toNat = b := by
    intro b; cases b <;> rfl
  have hmapf : xs.map f = (List.range n).map x.testBit := by
    simp only [xs, List.map_map]
    apply List.map_congr_left
    intro i _
    exact hbit _
  have hins : (inputs n).map (·.testBit x) = (List.range n).map x.testBit := by
    simp only [inputs, List.map_map]
    apply List.map_congr_left
    intro i _
    exact testBit_inputTT hx
  have hn : 0 < n := by omega
  have hd : ((inputs n).getD 0 0).testBit x = f ((x.testBit 0).toNat) := by
    rw [getD_inputs hn, testBit_inputTT hx, hbit]
  have hrun := run_testBit p (inputs n) ((inputs n).getD 0 0) x
  rw [hins, hd, ← hmapf, ← Mono.run hf p xs ((x.testBit 0).toNat)] at hrun
  have hc := hcorr Nat xs (by rw [hxs, hpn]) (by rw [hpre]; trivial) ((x.testBit 0).toNat)
  rw [hc, hpn] at hrun
  have hlenS : (sort xs).length = n := by rw [length_sort, hxs]
  -- the sorted 0-1 vector is a thermometer code
  have hsorted : (sort xs).map f = thermo n (ones n x) := by
    have hpw : ((sort xs).map f).Pairwise (fun a b => a = true → b = true) := by
      rw [List.pairwise_map]
      exact (sort_pairwise xs).imp (fun {a b} hab => hf a b (of_decide_eq_true hab))
    have hcount : ((sort xs).map f).count true = ones n x := by
      rw [List.Perm.count_eq ((sort_perm xs).map f), hmapf]
      rfl
    rw [sorted_bool _ hpw, hcount, List.length_map, hlenS]
  have hones : ones n x ≤ n := by
    have := List.count_le_length (a := true) (l := (List.range n).map x.testBit)
    simpa [ones] using this
  rw [thermo_eq_map n _ hones] at hsorted
  have hlenR : (run (· &&& ·) (· ||| ·) p (inputs n) ((inputs n).getD 0 0)).length =
      (p.spec.ranks? n).length := by
    have := congrArg List.length hrun
    simpa using this
  have h1 := List.getElem_of_eq hrun (i := i) (by rw [List.length_map, hlenR]; exact hi)
  have h2 := List.getElem_of_eq hsorted (i := (p.spec.ranks? n)[i]) (by simp; omega)
  simp only [List.getElem_map, List.getElem_range] at h1 h2
  rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (by omega), Option.getD_some, h1,
    List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (by omega), Option.getD_some, h2]

/-- **The reduction for any ranks.** A correct program with no precondition on `n ≥ 1` inputs
and `m` operations gives an AND/OR circuit over the input truth tables with exactly `m` gates
whose signals include `THR_{n-r}` for every rank `r < n` that the program returns. -/
theorem circuit_of_program {n : Nat} {p : Program} (hn : 0 < n) (hpn : p.n = n)
    (hpre : p.pre = .none) (hcorr : p.Correct) :
    ∃ gs, WF n gs ∧ gs.length = ops p ∧
      ∀ i (hi : i < (p.spec.ranks? n).length), (p.spec.ranks? n)[i] < n →
        thrTT n (n - (p.spec.ranks? n)[i]) ∈ signals (inputs n) gs := by
  have hlen := length_inputs n
  have hpouts : p.outs.length = (p.spec.ranks? n).length := by
    have hc := hcorr Nat (List.replicate n 0) (by simp [hpn]) (by rw [hpre]; trivial) 0
    have := congrArg List.length hc
    rw [length_run, hpn] at this
    simpa using this
  have hsim := sim_exec (base := inputs n) p.instrs (sim_init hn p.regs)
  have hglen := length_symExec (inputs n).length p.instrs (initState n p.regs)
  have hrun : ∀ r, (run (· &&& ·) (· ||| ·) p (inputs n) ((inputs n).getD 0 0)).getD r 0 =
      (p.outs.map (fun o => (exec (· &&& ·) (· ||| ·) ((inputs n).getD 0 0) p.instrs
        (inputs n ++ List.replicate (p.regs - (inputs n).length) ((inputs n).getD 0 0))).getD o
          ((inputs n).getD 0 0))).getD r 0 := fun _ => rfl
  generalize symExec (inputs n).length p.instrs (initState n p.regs) = st at hsim hglen
  generalize exec (· &&& ·) (· ||| ·) ((inputs n).getD 0 0) p.instrs
    (inputs n ++ List.replicate (p.regs - (inputs n).length) ((inputs n).getD 0 0)) = rs
    at hsim hrun
  refine ⟨st.gs, ?_, ?_, ?_⟩
  · have := hsim.wf
    rwa [hlen] at this
  · simpa [initState, ops] using hglen
  · intro i hi hr
    have hro : i < p.outs.length := by omega
    -- output `i` is a signal ...
    have hout : (run (· &&& ·) (· ||| ·) p (inputs n) ((inputs n).getD 0 0)).getD i 0 =
        (signals (inputs n) st.gs).getD (st.regs.getD (p.outs[i]) 0) 0 := by
      rw [hrun, List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_eq_getElem hro,
        Option.map_some, Option.getD_some]
      exact hsim.val _
    have hidx : st.regs.getD (p.outs[i]) 0 < (signals (inputs n) st.gs).length := by
      rw [length_signals]; exact hsim.bound _
    have hmem : (signals (inputs n) st.gs).getD (st.regs.getD (p.outs[i]) 0) 0 ∈
        signals (inputs n) st.gs := by
      rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hidx, Option.getD_some]
      exact List.getElem_mem hidx
    -- ... and it is the truth table of `THR_{n-r}`
    have hbound := signals_lt st.gs (inputs_lt n) _ hmem
    have heq : (signals (inputs n) st.gs).getD (st.regs.getD (p.outs[i]) 0) 0 =
        thrTT n (n - (p.spec.ranks? n)[i]) := by
      apply Nat.eq_of_testBit_eq
      intro x
      rw [testBit_thrTT]
      by_cases hx : x < 2 ^ n
      · rw [← hout, out_testBit_rank hpn hpre hcorr hx hi hr]
        simp [hx]
      · have hle : 2 ^ (2 ^ n) ≤ 2 ^ x := Nat.pow_le_pow_right (by omega) (by omega)
        rw [Nat.testBit_lt_two_pow (by omega)]
        simp [hx]
    rw [← heq]
    exact hmem

/-- **Median programs give majority circuits.** A program returning the median of `n ≥ 1`
values with `m` operations gives a circuit with exactly `m` gates computing `THR_{n - n/2}`. -/
theorem circuit_of_median {n : Nat} {p : Program} (hn : 0 < n) (hp : MediansN n p) :
    ∃ gs, MajCircuit n gs ∧ gs.length = ops p := by
  obtain ⟨hpn, hpre, hspec, hcorr⟩ := hp
  obtain ⟨gs, hwf, hlen, hthr⟩ := circuit_of_program hn hpn hpre hcorr
  refine ⟨gs, ⟨hwf, ?_⟩, hlen⟩
  have h := hthr 0 (by simp [hspec, Spec.ranks?]) (by simp [hspec, Spec.ranks?]; omega)
  simpa [hspec, Spec.ranks?] using h

/-- A lower bound on majority circuits is a lower bound on median programs. -/
theorem le_ops_of_maj {n m : Nat} (hn : 0 < n) (h : ∀ gs, MajCircuit n gs → m ≤ gs.length) :
    ∀ p, MediansN n p → m ≤ ops p := by
  intro p hp
  obtain ⟨gs, hgs, hlen⟩ := circuit_of_median hn hp
  rw [← hlen]
  exact h gs hgs

/-! ## Upper bounds: the live operations of the median networks -/

/-- `median3.mm` without its two dead writes: 4 operations. -/
def med3 : Program where
  name := "median3-live"
  n := 3
  pre := .none
  spec := .median
  regs := 3
  instrs := [⟨0, 1, some 0, some 1⟩, ⟨1, 2, some 1, none⟩, ⟨0, 1, none, some 1⟩]
  outs := [1]

/-- `median7.mm` (Dobbelaere's 13-comparator network) without its six dead writes:
20 operations, the "cost" of the network. -/
def med7 : Program where
  name := "median7-live"
  n := 7
  pre := .none
  spec := .median
  regs := 7
  instrs := [⟨0, 6, some 0, some 6⟩, ⟨1, 2, some 1, some 2⟩, ⟨3, 4, some 3, some 4⟩,
    ⟨0, 2, some 0, some 2⟩, ⟨1, 4, some 1, some 4⟩, ⟨3, 5, some 3, some 5⟩,
    ⟨0, 1, none, some 1⟩, ⟨2, 5, some 2, none⟩, ⟨4, 6, some 4, none⟩, ⟨1, 3, none, some 3⟩,
    ⟨2, 4, some 2, some 4⟩, ⟨3, 4, some 3, none⟩, ⟨2, 3, none, some 3⟩]
  outs := [3]

theorem med3_check : checkProgram med3 0 = true := by decide +kernel
theorem med7_check : checkProgram med7 0 = true := by decide +kernel

theorem medians3_4 : MediansN 3 med3 ∧ ops med3 = 4 :=
  ⟨⟨rfl, rfl, rfl, correct_of_check med3_check⟩, by decide⟩

theorem medians5_10 : MediansN 5 median5_exact ∧ ops median5_exact = 10 :=
  ⟨⟨rfl, rfl, rfl, median5_exact_correct⟩, by decide⟩

theorem medians7_20 : MediansN 7 med7 ∧ ops med7 = 20 :=
  ⟨⟨rfl, rfl, rfl, correct_of_check med7_check⟩, by decide⟩

/-! ## The median of three: a kernel search -/

/-- `Minmax.checkFrom` with the target property as a parameter. -/
def checkFromP (P : Nat → Bool) : Nat → List Nat → Bool
  | 0, L => L.all (fun S => !P S && (expand S).all (fun S' => !P S'))
  | f + 1, L => L.all (fun S => !P S) && checkFromP P f (msort 20 (L.flatMap expand))

theorem checkFromP_sound {P : Nat → Bool} {S₀ : Nat} : ∀ (f : Nat) (L : List Nat) (d : Nat),
    checkFromP P f L = true → (∀ S, Reach S₀ d S → S ∈ L) →
      ∀ e, e ≤ f + 1 → ∀ S, Reach S₀ (d + e) S → P S = false
  | 0, L, d, hc, hL, e, he, S, hS => by
    simp only [checkFromP, List.all_eq_true, Bool.and_eq_true, Bool.not_eq_true'] at hc
    rcases Nat.le_one_iff_eq_zero_or_eq_one.1 he with rfl | rfl
    · exact (hc S (hL S hS)).1
    · cases hS with
      | step hT hmem => exact (hc _ (hL _ hT)).2 _ hmem
  | f + 1, L, d, hc, hL, e, he, S, hS => by
    simp only [checkFromP, Bool.and_eq_true, List.all_eq_true, Bool.not_eq_true'] at hc
    rcases Nat.eq_zero_or_pos e with rfl | hpos
    · exact hc.1 S (hL S hS)
    · have hL' : ∀ S, Reach S₀ (d + 1) S → S ∈ msort 20 (L.flatMap expand) := by
        intro S hS
        cases hS with
        | step hT hmem =>
          rw [mem_msort, List.mem_flatMap]
          exact ⟨_, hL _ hT, hmem⟩
      have := checkFromP_sound f _ (d + 1) hc.2 hL' (e - 1) (by omega) S
      rw [show d + 1 + (e - 1) = d + e by omega] at this
      exact this hS

/-- The mask holds `MAJ_3 = THR_2` of three inputs. -/
def hasMaj3 (S : Nat) : Bool := S.testBit (thrTT 3 2)

/-- No mask reachable from the inputs in at most three steps holds `MAJ_3`. -/
def checkMaj3 : Bool := checkFromP hasMaj3 2 [maskOf (inputs 3)]

theorem checkMaj3_true : checkMaj3 = true := by decide +kernel

/-- **`MAJ_3` needs 4 gates**, proved by the kernel search. -/
theorem majCircuit3_ge (gs : List Gate) (h : MajCircuit 3 gs) : 4 ≤ gs.length := by
  apply Nat.le_of_not_lt
  intro hlt
  have hin : ∀ v ∈ inputs 3, v < 256 := inputs_lt 3
  have hreach := reach_signals (S₀ := maskOf (inputs 3)) gs (inputs 3) 0 Reach.base hin
    (by rw [length_inputs]; exact h.1)
  have hno := checkFromP_sound (P := hasMaj3) (S₀ := maskOf (inputs 3)) 2 [maskOf (inputs 3)] 0
    checkMaj3_true (by intro S hS; cases hS; simp) gs.length (by omega) _ hreach
  have hT : (maskOf (signals (inputs 3) gs)).testBit (thrTT 3 2) = true := by
    rw [testBit_maskOf]
    exact decide_eq_true h.2
  simp [hasMaj3, hT] at hno

/-! ## Results -/

/-- **The median of three values takes 4 operations**, with no hypothesis. -/
theorem minMedianOps3_eq : MinMedianOpsIs 3 4 :=
  ⟨⟨med3, medians3_4⟩, le_ops_of_maj (by decide) majCircuit3_ge⟩

/-- **The median of five values takes 10 operations**, given that `MAJ_5` needs 10 gates
(`research/medianet/exact/certs/MAJ5_lb10.cert`, DRAT). -/
theorem minMedianOps5 (h : ∀ gs, MajCircuit 5 gs → 10 ≤ gs.length) : MinMedianOpsIs 5 10 :=
  ⟨⟨median5_exact, medians5_10⟩, le_ops_of_maj (by decide) h⟩

/-- **The median of seven values takes 19 or 20 operations**, given that `MAJ_7` needs 19
gates (`research/medianet/exact/certs/THR4_7.cert`: DRAT up to 17 gates;
`THR4_7_g18_r2s_d3.cert`: 18 gates by cube and conquer, every proof checked). -/
theorem median7_bounds (h : ∀ gs, MajCircuit 7 gs → 19 ≤ gs.length) :
    (∃ p, MediansN 7 p ∧ ops p = 20) ∧ ∀ p, MediansN 7 p → 19 ≤ ops p :=
  ⟨⟨med7, medians7_20⟩, le_ops_of_maj (by decide) h⟩

end Minmax
