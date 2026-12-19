import Minmax.Spec
import Medianet.Packed

/-!
# From min/max programs to AND/OR circuits on truth tables

The exhaustive search of `research/minmax-sort/fsearch` (`msearch3`) does not enumerate
programs. It enumerates *circuits*: lists of gates, each the AND or the OR of two earlier
signals, over the truth tables of the inputs (a truth table of `n` variables is a number
whose bit `x` is the value on the input vector with bits `x`). Its claim for `n = 5` is that
no circuit with at most 17 gates has all of `THR_1, ..., THR_5` among its signals.

`circuit_of_sorts` proves that this claim is what M(5) ≥ 18 needs: from a program that sorts
`n` values with `m` operations it builds a circuit with exactly `m` gates that computes
every `THR_k`. The program is run on bit-packed truth tables (`&&&` for `min`, `|||` for
`max`), with the unwritten registers holding the truth table of input `0` (the semantics
allows any value there, and this choice needs no constant signal); a symbolic run records
one gate per written result.
-/

namespace Minmax

open Medianet

/-! ## Truth tables -/

/-- The number whose bit `x` is `f x` for `x < m`, and `0` above. -/
def ofFun (f : Nat → Bool) : Nat → Nat
  | 0 => 0
  | m + 1 => ofFun f m ||| (if f m then 2 ^ m else 0)

theorem testBit_ofFun (f : Nat → Bool) (m x : Nat) :
    (ofFun f m).testBit x = (decide (x < m) && f x) := by
  induction m with
  | zero => simp [ofFun]
  | succ m ih =>
    simp only [ofFun, Nat.testBit_or, ih]
    by_cases hx : x = m
    · subst hx
      cases f x <;> simp [Nat.testBit_two_pow_self]
    · have : (if f m then 2 ^ m else 0).testBit x = false := by
        split <;> simp [Ne.symm hx]
      rw [this, Bool.or_false]
      by_cases hlt : x < m
      · simp [hlt, show x < m + 1 by omega]
      · simp [hlt, show ¬ x < m + 1 by omega]

theorem ofFun_lt (f : Nat → Bool) (m : Nat) : ofFun f m < 2 ^ m := by
  induction m with
  | zero => simp [ofFun]
  | succ m ih =>
    simp only [ofFun]
    have h1 : ofFun f m < 2 ^ (m + 1) := by
      have := Nat.pow_lt_pow_right (a := 2) (by omega) (show m < m + 1 by omega)
      omega
    have h2 : (if f m then 2 ^ m else 0) < 2 ^ (m + 1) := by
      have := Nat.pow_lt_pow_right (a := 2) (by omega) (show m < m + 1 by omega)
      split <;> omega
    exact Nat.or_lt_two_pow h1 h2

/-- Number of ones among bits `0 .. n-1` of `x`. -/
def ones (n x : Nat) : Nat :=
  ((List.range n).map x.testBit).count true

/-- The truth table of input `i` of `n` variables. -/
def inputTT (n i : Nat) : Nat :=
  ofFun (fun x => x.testBit i) (2 ^ n)

/-- The truth table of `THR_k` of `n` variables: at least `k` inputs are `1`. -/
def thrTT (n k : Nat) : Nat :=
  ofFun (fun x => decide (k ≤ ones n x)) (2 ^ n)

/-- The input truth tables `x_0, ..., x_{n-1}`. -/
def inputs (n : Nat) : List Nat :=
  (List.range n).map (inputTT n)

/-! ## Circuits -/

/-- A gate: the AND (`isAnd`) or the OR of signals `a` and `b`. -/
structure Gate where
  isAnd : Bool
  a : Nat
  b : Nat
  deriving Repr, DecidableEq

/-- The value of a gate, given the values of the earlier signals. -/
def Gate.eval (g : Gate) (vals : List Nat) : Nat :=
  if g.isAnd then vals.getD g.a 0 &&& vals.getD g.b 0 else vals.getD g.a 0 ||| vals.getD g.b 0

/-- The values of all signals: `base` (the inputs), then one value per gate. -/
def signals (base : List Nat) (gs : List Gate) : List Nat :=
  gs.foldl (fun vals g => vals ++ [g.eval vals]) base

/-- Gate `j` reads only signals before it (signal `nb + j` is gate `j`). -/
def WF (nb : Nat) (gs : List Gate) : Prop :=
  ∀ j (hj : j < gs.length), gs[j].a < nb + j ∧ gs[j].b < nb + j

/-- `gs` is a circuit over the `n` inputs whose signals include `THR_1, ..., THR_n`. -/
def SortCircuit (n : Nat) (gs : List Gate) : Prop :=
  WF n gs ∧ ∀ k, 1 ≤ k → k ≤ n → thrTT n k ∈ signals (inputs n) gs

theorem signals_append (base : List Nat) (gs : List Gate) (g : Gate) :
    signals base (gs ++ [g]) = signals base gs ++ [g.eval (signals base gs)] := by
  simp [signals, List.foldl_append]

theorem length_signals (base : List Nat) (gs : List Gate) :
    (signals base gs).length = base.length + gs.length := by
  induction gs generalizing base with
  | nil => simp [signals]
  | cons g gs ih =>
    show (signals (base ++ [g.eval base]) gs).length = _
    rw [ih]
    simp
    omega

theorem wf_append {nb : Nat} {gs : List Gate} {g : Gate} (h : WF nb gs)
    (ha : g.a < nb + gs.length) (hb : g.b < nb + gs.length) : WF nb (gs ++ [g]) := by
  intro j hj
  simp only [List.length_append, List.length_singleton] at hj
  by_cases hjl : j < gs.length
  · rw [List.getElem_append_left hjl]
    exact h j hjl
  · have hj' : j = gs.length := by omega
    subst hj'
    simp [ha, hb]

/-! ## Symbolic execution -/

/-- Symbolic state of a program run: the gates recorded so far and, for every register, the
signal it holds. -/
structure SState where
  gs : List Gate
  regs : List Nat

/-- Write the AND/OR of signals `ia`, `ib` to register `dst` (if any): record one gate. -/
def symWrite (nb : Nat) (st : SState) (dst : Option Nat) (isAnd : Bool) (ia ib : Nat) :
    SState :=
  match dst with
  | none => st
  | some k => ⟨st.gs ++ [⟨isAnd, ia, ib⟩], st.regs.set k (nb + st.gs.length)⟩

/-- One instruction, symbolically: both reads happen before the writes, as in `Medianet.step`;
a register past the end reads as signal `0` (the unwritten value). -/
def symStep (nb : Nat) (st : SState) (i : Instr) : SState :=
  let ia := st.regs.getD i.a 0
  let ib := st.regs.getD i.b 0
  symWrite nb (symWrite nb st i.minDst true ia ib) i.maxDst false ia ib

def symExec (nb : Nat) (is : List Instr) (st : SState) : SState :=
  is.foldl (symStep nb) st

/-- The symbolic state describes the concrete bit-packed register file `rs`. -/
structure Sim (base : List Nat) (st : SState) (rs : List Nat) : Prop where
  base_pos : 0 < base.length
  len : st.regs.length = rs.length
  val : ∀ j, rs.getD j (base.getD 0 0) = (signals base st.gs).getD (st.regs.getD j 0) 0
  bound : ∀ j, st.regs.getD j 0 < base.length + st.gs.length
  wf : WF base.length st.gs

theorem getD_set_eq {l : List Nat} {k : Nat} (hk : k < l.length) (v d : Nat) :
    (l.set k v).getD k d = v := by
  simp [List.getD_eq_getElem?_getD, hk]

theorem getD_set_ne {l : List Nat} {k j : Nat} (hjk : j ≠ k) (v d : Nat) :
    (l.set k v).getD j d = l.getD j d := by
  simp [List.getD_eq_getElem?_getD, Ne.symm hjk]

theorem getD_set_of_le {l : List Nat} {k : Nat} (hk : l.length ≤ k) (v : Nat) (j d : Nat) :
    (l.set k v).getD j d = l.getD j d := by
  rw [List.set_eq_of_length_le hk]

theorem getD_append_lt {l : List Nat} {i : Nat} (hi : i < l.length) (x d : Nat) :
    (l ++ [x]).getD i d = l.getD i d := by
  simp [List.getD_eq_getElem?_getD, List.getElem?_append_left hi]

theorem getD_append_eq (l : List Nat) (x d : Nat) : (l ++ [x]).getD l.length d = x := by
  simp [List.getD_eq_getElem?_getD]

/-- A write keeps the simulation, given the values `va`, `vb` read before it. -/
theorem sim_write {base : List Nat} {st : SState} {rs : List Nat} (h : Sim base st rs)
    (dst : Option Nat) (isAnd : Bool) (ia ib : Nat)
    (ha : ia < base.length + st.gs.length) (hb : ib < base.length + st.gs.length) :
    Sim base (symWrite base.length st dst isAnd ia ib)
      (setOpt rs dst (Gate.eval ⟨isAnd, ia, ib⟩ (signals base st.gs))) := by
  cases dst with
  | none => exact h
  | some k =>
    simp only [symWrite, setOpt]
    have hlen := length_signals base st.gs
    refine ⟨h.base_pos, by simp [h.len], ?_, ?_, ?_⟩
    · intro j
      rw [signals_append]
      by_cases hk : k < rs.length
      · by_cases hjk : j = k
        · subst hjk
          rw [getD_set_eq hk, getD_set_eq (h.len ▸ hk), ← hlen, getD_append_eq]
        · rw [getD_set_ne hjk, getD_set_ne hjk, h.val j,
            getD_append_lt (by rw [hlen]; exact h.bound j)]
      · have hk' : st.regs.length ≤ k := by rw [h.len]; omega
        rw [getD_set_of_le (by omega), getD_set_of_le hk', h.val j,
          getD_append_lt (by rw [hlen]; exact h.bound j)]
    · intro j
      simp only [List.length_append, List.length_singleton]
      by_cases hk : k < st.regs.length
      · by_cases hjk : j = k
        · subst hjk
          rw [getD_set_eq hk]
          have := h.base_pos
          omega
        · rw [getD_set_ne hjk]
          have := h.bound j
          omega
      · rw [getD_set_of_le (by omega)]
        have := h.bound j
        omega
    · exact wf_append h.wf ha hb

/-- The values a gate reads are the values the concrete instruction reads. -/
theorem sim_read {base : List Nat} {st : SState} {rs : List Nat} (h : Sim base st rs)
    (j : Nat) : (signals base st.gs).getD (st.regs.getD j 0) 0 = rs.getD j (base.getD 0 0) :=
  (h.val j).symm

theorem signals_prefix (base : List Nat) (gs : List Gate) (g : Gate) {i : Nat}
    (hi : i < base.length + gs.length) :
    (signals base (gs ++ [g])).getD i 0 = (signals base gs).getD i 0 := by
  rw [signals_append, getD_append_lt (by rw [length_signals]; exact hi)]

/-- The two writes of one instruction keep the simulation. -/
theorem sim_two {base : List Nat} {st : SState} {rs : List Nat} (h : Sim base st rs)
    (d1 d2 : Option Nat) {ia ib va vb : Nat}
    (ha : ia < base.length + st.gs.length) (hb : ib < base.length + st.gs.length)
    (hva : va = (signals base st.gs).getD ia 0) (hvb : vb = (signals base st.gs).getD ib 0) :
    Sim base (symWrite base.length (symWrite base.length st d1 true ia ib) d2 false ia ib)
      (setOpt (setOpt rs d1 (va &&& vb)) d2 (va ||| vb)) := by
  have e1 : Gate.eval ⟨true, ia, ib⟩ (signals base st.gs) = va &&& vb := by
    simp [Gate.eval, hva, hvb]
  have h1 := sim_write h d1 true ia ib ha hb
  rw [e1] at h1
  cases d1 with
  | none =>
    simp only [symWrite, setOpt] at h1 ⊢
    have h2 := sim_write h1 d2 false ia ib ha hb
    have e2 : Gate.eval ⟨false, ia, ib⟩ (signals base st.gs) = va ||| vb := by
      simp [Gate.eval, hva, hvb]
    rw [e2] at h2
    exact h2
  | some k =>
    simp only [symWrite, setOpt] at h1 ⊢
    have h2 := sim_write h1 d2 false ia ib (by simp; omega) (by simp; omega)
    have e2 : Gate.eval ⟨false, ia, ib⟩ (signals base (st.gs ++ [⟨true, ia, ib⟩])) =
        va ||| vb := by
      simp only [Gate.eval, Bool.false_eq_true, ↓reduceIte, signals_prefix base st.gs _ ha,
        signals_prefix base st.gs _ hb, hva, hvb]
    rw [e2] at h2
    exact h2

/-- One instruction keeps the simulation. -/
theorem sim_step {base : List Nat} {st : SState} {rs : List Nat} (h : Sim base st rs)
    (i : Instr) :
    Sim base (symStep base.length st i)
      (step (· &&& ·) (· ||| ·) (base.getD 0 0) rs i) :=
  sim_two h i.minDst i.maxDst (h.bound i.a) (h.bound i.b) (h.val i.a) (h.val i.b)

theorem sim_exec {base : List Nat} :
    ∀ (is : List Instr) {st : SState} {rs : List Nat}, Sim base st rs →
      Sim base (symExec base.length is st) (exec (· &&& ·) (· ||| ·) (base.getD 0 0) is rs)
  | [], _, _, h => h
  | i :: is, _, _, h => by
    simp only [symExec, exec, List.foldl_cons]
    exact sim_exec is (sim_step h i)

/-- The symbolic run records one gate per operation. -/
theorem length_symExec (nb : Nat) :
    ∀ (is : List Instr) (st : SState),
      (symExec nb is st).gs.length = st.gs.length + (is.map Instr.ops).sum
  | [], st => by simp [symExec]
  | i :: is, st => by
    have ih := length_symExec nb is (symStep nb st i)
    have hstep : (symStep nb st i).gs.length = st.gs.length + Instr.ops i := by
      simp only [symStep, symWrite, Instr.ops]
      cases i.minDst <;> cases i.maxDst <;> simp <;> omega
    show (symExec nb is (symStep nb st i)).gs.length = _
    rw [ih, hstep]
    simp only [List.map_cons, List.sum_cons]
    omega

/-! ## Values stay truth tables of `n` variables -/

theorem getD_lt_of_forall {l : List Nat} {B : Nat} (hl : ∀ v ∈ l, v < B) (hB : 0 < B)
    (i : Nat) : l.getD i 0 < B := by
  rw [List.getD_eq_getElem?_getD]
  cases h : l[i]? with
  | none => simpa using hB
  | some v => simpa using hl v (List.mem_of_getElem? h)

theorem signals_lt {w : Nat} : ∀ (gs : List Gate) {base : List Nat},
    (∀ v ∈ base, v < 2 ^ w) → ∀ v ∈ signals base gs, v < 2 ^ w
  | [], _, hb => hb
  | g :: gs, base, hb => by
    show ∀ v ∈ signals (base ++ [g.eval base]) gs, v < 2 ^ w
    apply signals_lt gs
    intro v hv
    rcases List.mem_append.1 hv with hv | hv
    · exact hb v hv
    · rw [List.mem_singleton.1 hv]
      have hA := getD_lt_of_forall hb (Nat.two_pow_pos w) g.a
      have hB := getD_lt_of_forall hb (Nat.two_pow_pos w) g.b
      unfold Gate.eval
      split
      · exact Nat.and_lt_two_pow _ hB
      · exact Nat.or_lt_two_pow hA hB

theorem length_inputs (n : Nat) : (inputs n).length = n := by
  simp [inputs]

theorem inputs_lt (n : Nat) : ∀ v ∈ inputs n, v < 2 ^ (2 ^ n) := by
  intro v hv
  simp only [inputs, List.mem_map] at hv
  obtain ⟨i, _, rfl⟩ := hv
  exact ofFun_lt _ _

theorem getD_inputs {n i : Nat} (hi : i < n) : (inputs n).getD i 0 = inputTT n i := by
  simp [inputs, List.getD_eq_getElem?_getD, hi]

theorem testBit_inputTT {n i x : Nat} (hx : x < 2 ^ n) :
    (inputTT n i).testBit x = x.testBit i := by
  simp [inputTT, testBit_ofFun, hx]

theorem testBit_thrTT (n k x : Nat) :
    (thrTT n k).testBit x = (decide (x < 2 ^ n) && decide (k ≤ ones n x)) := by
  simp [thrTT, testBit_ofFun]

/-! ## The reduction -/

/-- The symbolic state before the first instruction: register `j < n` holds input signal `j`,
every other register holds signal `0`, the value the concrete run gives unwritten registers. -/
def initState (n regs : Nat) : SState :=
  ⟨[], List.range n ++ List.replicate (regs - n) 0⟩

theorem sim_init {n : Nat} (hn : 0 < n) (regs : Nat) :
    Sim (inputs n) (initState n regs)
      (inputs n ++ List.replicate (regs - (inputs n).length) ((inputs n).getD 0 0)) := by
  have hlen := length_inputs n
  refine ⟨by omega, by simp [initState, hlen], ?_, ?_, ?_⟩
  · intro j
    show _ = (inputs n).getD ((List.range n ++ List.replicate (regs - n) 0).getD j 0) 0
    by_cases hj : j < n
    · simp [List.getD_eq_getElem?_getD, List.getElem?_append_left, hlen, hj]
    · have hj' : n ≤ j := by omega
      simp only [List.getD_eq_getElem?_getD, List.getElem?_append_right, hlen,
        List.length_range, hj', List.getElem?_replicate]
      split <;> simp
  · intro j
    show (List.range n ++ List.replicate (regs - n) 0).getD j 0 < (inputs n).length + 0
    rw [hlen]
    by_cases hj : j < n
    · simp [List.getD_eq_getElem?_getD, List.getElem?_append_left, hj]
    · have hj' : n ≤ j := by omega
      simp only [List.getD_eq_getElem?_getD, List.getElem?_append_right,
        List.length_range, hj', List.getElem?_replicate]
      split <;> simp <;> omega
  · intro j hj
    simp [initState] at hj

/-- What a sorting program computes on bit-packed inputs: bit `x < 2^n` of output `r` is
`THR_{n-r}` of the input vector `x`. -/
theorem out_testBit {n : Nat} {p : Program} (hp : SortsN n p) {x : Nat} (hx : x < 2 ^ n)
    {r : Nat} (hr : r < n) :
    ((run (· &&& ·) (· ||| ·) p (inputs n) ((inputs n).getD 0 0)).getD r 0).testBit x =
      decide (n - r ≤ ones n x) := by
  obtain ⟨hpn, hpre, hspec, hcorr⟩ := hp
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
  have hd : ((inputs n).getD 0 0).testBit x = f ((x.testBit 0).toNat) := by
    rw [getD_inputs (by omega), testBit_inputTT hx, hbit]
  have hrun := run_testBit p (inputs n) ((inputs n).getD 0 0) x
  rw [hins, hd, ← hmapf, ← Mono.run hf p xs ((x.testBit 0).toNat)] at hrun
  have hc := hcorr Nat xs (by rw [hxs, hpn]) (by rw [hpre]; trivial) ((x.testBit 0).toNat)
  rw [hc, hspec, hpn] at hrun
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
  have hlenR : (run (· &&& ·) (· ||| ·) p (inputs n) ((inputs n).getD 0 0)).length = n := by
    have := congrArg List.length hrun
    simpa [Spec.ranks?] using this
  have h1 := List.getElem_of_eq hrun (i := r) (by rw [List.length_map, hlenR]; exact hr)
  have h2 := List.getElem_of_eq hsorted (i := r) (by simp; omega)
  simp only [List.getElem_map, List.getElem_range, Spec.ranks?] at h1 h2
  rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (by omega), Option.getD_some, h1,
    List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (by omega), Option.getD_some, h2]

/-- **The reduction.** A program that sorts `n ≥ 1` values with `m` min/max operations gives an
AND/OR circuit over the input truth tables with exactly `m` gates whose signals include every
`THR_k`, `1 ≤ k ≤ n`. -/
theorem circuit_of_sorts {n : Nat} {p : Program} (hn : 0 < n) (hp : SortsN n p) :
    ∃ gs, SortCircuit n gs ∧ gs.length = ops p := by
  have hlen := length_inputs n
  have hpouts : p.outs.length = n := by
    have hc := hp.2.2.2 Nat (List.replicate n 0) (by simp [hp.1]) (by rw [hp.2.1]; trivial) 0
    have := congrArg List.length hc
    rw [length_run, hp.2.2.1, hp.1] at this
    simpa [Spec.ranks?] using this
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
  refine ⟨st.gs, ⟨?_, ?_⟩, ?_⟩
  · have := hsim.wf
    rwa [hlen] at this
  · intro k hk1 hkn
    have hr : n - k < n := by omega
    have hro : n - k < p.outs.length := by omega
    -- the output of rank `n - k` is a signal ...
    have hout : (run (· &&& ·) (· ||| ·) p (inputs n) ((inputs n).getD 0 0)).getD (n - k) 0 =
        (signals (inputs n) st.gs).getD (st.regs.getD (p.outs[n - k]) 0) 0 := by
      rw [hrun, List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_eq_getElem hro,
        Option.map_some, Option.getD_some]
      exact hsim.val _
    have hidx : st.regs.getD (p.outs[n - k]) 0 < (signals (inputs n) st.gs).length := by
      rw [length_signals]; exact hsim.bound _
    have hmem : (signals (inputs n) st.gs).getD (st.regs.getD (p.outs[n - k]) 0) 0 ∈
        signals (inputs n) st.gs := by
      rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hidx, Option.getD_some]
      exact List.getElem_mem hidx
    -- ... and it is the truth table of `THR_k`
    have hbound := signals_lt st.gs (inputs_lt n) _ hmem
    have heq : (signals (inputs n) st.gs).getD (st.regs.getD (p.outs[n - k]) 0) 0 =
        thrTT n k := by
      apply Nat.eq_of_testBit_eq
      intro x
      rw [testBit_thrTT]
      by_cases hx : x < 2 ^ n
      · rw [← hout, out_testBit hp hx hr]
        simp [hx, show n - (n - k) = k by omega]
      · have hle : 2 ^ (2 ^ n) ≤ 2 ^ x := Nat.pow_le_pow_right (by omega) (by omega)
        rw [Nat.testBit_lt_two_pow (by omega)]
        simp [hx]
    rw [← heq]
    exact hmem
  · simpa [initState, ops] using hglen

end Minmax
