import Minmax.Results
import Minmax.Three
import Minmax.Median

/-!
Pinned axioms of the headline theorems: a change in the trust base fails the build.
No theorem in `Minmax` uses `native_decide`; `sort4_check`, `check3_true`, `med3_check`,
`med7_check` and `checkMaj3_true` run in the kernel (`decide +kernel`).
-/

/-- info: 'Minmax.circuit_of_sorts' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.circuit_of_sorts

/-- info: 'Minmax.sorts4_10' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.sorts4_10

/-- info: 'Minmax.minOps5' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.minOps5

/-- info: 'Minmax.minOps3_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.minOps3_eq

/-- info: 'Minmax.circuit_of_program' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.circuit_of_program

/-- info: 'Minmax.circuit_of_median' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.circuit_of_median

/-- info: 'Minmax.minMedianOps3_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.minMedianOps3_eq

/-- info: 'Minmax.minMedianOps5' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.minMedianOps5

/-- info: 'Minmax.median7_bounds' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.median7_bounds
