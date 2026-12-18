import Minmax.Results

/-!
Pinned axioms of the headline theorems: a change in the trust base fails the build.
No theorem in `Minmax` uses `native_decide`; `sort4_check` runs in the kernel
(`decide +kernel`).
-/

/-- info: 'Minmax.circuit_of_sorts' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.circuit_of_sorts

/-- info: 'Minmax.sorts4_10' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.sorts4_10

/-- info: 'Minmax.minOps5' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Minmax.minOps5
