import Minmax.Circuit
import Minmax.Upper

/-!
# Exact values of M(n) from circuit lower bounds

`circuit_of_sorts` turns every sorting program into an AND/OR circuit with as many gates as
the program has operations. So a lower bound on circuits (`∀ gs, SortCircuit n gs → m ≤
gs.length`) is a lower bound on programs, and together with a program of `m` operations it
gives `MinOpsIs n m`.

The circuit lower bounds themselves are the computations of `research/minmax-sort`: the DRAT
certificates `certs/SORT3_lb6.cert` and `certs/SORT4_lb10.cert`, and for `n = 5` the
exhaustive search `fsearch/msearch3` (`NONE <= 17` over all 442 prefix orbits). They enter
here as hypotheses, never as axioms, so `#print axioms` shows exactly what is proved.
-/

namespace Minmax

open Medianet Medianet.Kernels

/-- A lower bound for sorting circuits is a lower bound for sorting programs. -/
theorem le_ops_of_circuits {n m : Nat} (hn : 0 < n)
    (h : ∀ gs, SortCircuit n gs → m ≤ gs.length) {p : Program} (hp : SortsN n p) :
    m ≤ ops p := by
  obtain ⟨gs, hgs, hlen⟩ := circuit_of_sorts hn hp
  exact hlen ▸ h gs hgs

/-- A program with `m` operations and a circuit lower bound of `m` give `M(n) = m`. -/
theorem minOps_of_circuits {n m : Nat} (hn : 0 < n) {p : Program} (hp : SortsN n p)
    (hm : ops p = m) (h : ∀ gs, SortCircuit n gs → m ≤ gs.length) : MinOpsIs n m :=
  ⟨⟨p, hp, hm⟩, fun _ hq => le_ops_of_circuits hn h hq⟩

/-- `M(3) = 6`, given the circuit bound of `certs/SORT3_lb6.cert`. -/
theorem minOps3 (h : ∀ gs, SortCircuit 3 gs → 6 ≤ gs.length) : MinOpsIs 3 6 :=
  minOps_of_circuits (by decide) sorts3_6.1 sorts3_6.2 h

/-- `M(4) = 10`, given the circuit bound of `certs/SORT4_lb10.cert`. -/
theorem minOps4 (h : ∀ gs, SortCircuit 4 gs → 10 ≤ gs.length) : MinOpsIs 4 10 :=
  minOps_of_circuits (by decide) sorts4_10.1 sorts4_10.2 h

/-- **`M(5) = 18`**, given that no AND/OR circuit with at most 17 gates computes
`THR_1, ..., THR_5` (the claim of the `msearch3 5 17` run over all 442 prefix orbits). -/
theorem minOps5 (h : ∀ gs, SortCircuit 5 gs → 18 ≤ gs.length) : MinOpsIs 5 18 :=
  minOps_of_circuits (by decide) sorts5_18.1 sorts5_18.2 h

end Minmax
