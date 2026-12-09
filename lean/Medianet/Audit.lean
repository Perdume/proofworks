import Medianet.Filter

/-!
# Trust base of the medianet proofs

Every headline theorem's axioms are pinned, so a change in the trust base fails the build.
The kernel checks (`*_check`, `decide +kernel`) use only `propext`; no theorem uses
`Lean.ofReduceBool` (`native_decide`) or `sorry`. The other three axioms are Lean's standard
ones (used by `Classical.byContradiction` and `simp`).
-/

namespace Medianet
open Kernels

/-- info: 'Medianet.Kernels.sort3_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms sort3_check
/-- info: 'Medianet.Kernels.sort5_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms sort5_check
/-- info: 'Medianet.Kernels.sort7_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms sort7_check
/-- info: 'Medianet.Kernels.median3_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms median3_check
/-- info: 'Medianet.Kernels.median5_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms median5_check
/-- info: 'Medianet.Kernels.median5_exact_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms median5_exact_check
/-- info: 'Medianet.Kernels.median7_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms median7_check
/-- info: 'Medianet.Kernels.median9_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms median9_check
/-- info: 'Medianet.Kernels.median25_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms median25_check
/-- info: 'Medianet.Kernels.sel3x3_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms sel3x3_check
/-- info: 'Medianet.Kernels.sel5x5_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms sel5x5_check
/-- info: 'Medianet.Kernels.sel7x7_check' depends on axioms: [propext] -/
#guard_msgs in #print axioms sel7x7_check
/-- info: 'Medianet.Kernels.sort3_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sort3_correct
/-- info: 'Medianet.Kernels.sort5_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sort5_correct
/-- info: 'Medianet.Kernels.sort7_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sort7_correct
/-- info: 'Medianet.Kernels.median3_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms median3_correct
/-- info: 'Medianet.Kernels.median5_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms median5_correct
/-- info: 'Medianet.Kernels.median5_exact_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms median5_exact_correct
/-- info: 'Medianet.Kernels.median7_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms median7_correct
/-- info: 'Medianet.Kernels.median9_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms median9_correct
/-- info: 'Medianet.Kernels.median25_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms median25_correct
/-- info: 'Medianet.Kernels.sel3x3_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sel3x3_correct
/-- info: 'Medianet.Kernels.sel5x5_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sel5x5_correct
/-- info: 'Medianet.Kernels.sel7x7_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sel7x7_correct
/-- info: 'Medianet.separable3x3_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms separable3x3_eq
/-- info: 'Medianet.separable5x5_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms separable5x5_eq
/-- info: 'Medianet.separable7x7_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms separable7x7_eq
/-- info: 'Medianet.median9_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms median9_eq
/-- info: 'Medianet.median25_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms median25_eq
/-- info: 'Medianet.sel3x3_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sel3x3_eq
/-- info: 'Medianet.sel5x5_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sel5x5_eq
/-- info: 'Medianet.sel7x7_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sel7x7_eq
/-- info: 'Medianet.sort3_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sort3_eq
/-- info: 'Medianet.sort5_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sort5_eq
/-- info: 'Medianet.sort7_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms sort7_eq

/-! ## The pixel types of `crates/medianet` (the integer ones) are lawful linear orders -/

example (cols : List (List UInt8)) (hC : cols.length = 7) (hH : ∀ col ∈ cols, col.length = 7)
    (d : UInt8) := separable7x7_eq cols hC hH d
example (cols : List (List UInt16)) (hC : cols.length = 7) (hH : ∀ col ∈ cols, col.length = 7)
    (d : UInt16) := separable7x7_eq cols hC hH d
example (cols : List (List Int16)) (hC : cols.length = 7) (hH : ∀ col ∈ cols, col.length = 7)
    (d : Int16) := separable7x7_eq cols hC hH d
example (cols : List (List UInt32)) (hC : cols.length = 7) (hH : ∀ col ∈ cols, col.length = 7)
    (d : UInt32) := separable7x7_eq cols hC hH d
example (cols : List (List Int32)) (hC : cols.length = 7) (hH : ∀ col ∈ cols, col.length = 7)
    (d : Int32) := separable7x7_eq cols hC hH d

/-! ## Smoke tests: one concrete window each -/

example : separable sort3 sel3x3 [[30, 10, 20], [90, 80, 70], [50, 40, 60]] (0 : UInt8) = [50] := by
  decide
example : run min max median9 [7, 1, 8, 2, 9, 3, 6, 4, 5] (0 : Nat) = [5] := by decide

end Medianet
