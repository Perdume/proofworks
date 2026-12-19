import Minmax.Spec
import Medianet.Proofs

/-!
Upper bounds: sorting networks as min/max programs. A compare-exchange is two operations.

* `M(3) ≤ 6`: `Medianet.sort3` (3 compare-exchanges).
* `M(4) ≤ 10`: `sort4` below (5 compare-exchanges, Knuth TAOCP 5.3.4), checked like the
  Medianet kernels by `decide +kernel` on the exhaustive 0-1 check.
* `M(5) ≤ 18`: `Medianet.sort5` (9 compare-exchanges).
-/

namespace Minmax

open Medianet Medianet.Kernels

/-- The optimal 5-comparator network on 4 inputs: (0,1) (2,3) (0,2) (1,3) (1,2). -/
def sort4 : Program where
  name := "sort4"
  n := 4
  pre := .none
  spec := .sort
  regs := 4
  instrs := [⟨0, 1, some 0, some 1⟩, ⟨2, 3, some 2, some 3⟩, ⟨0, 2, some 0, some 2⟩,
    ⟨1, 3, some 1, some 3⟩, ⟨1, 2, some 1, some 2⟩]
  outs := [0, 1, 2, 3]

theorem sort4_check : checkProgram sort4 0 = true := by decide +kernel

theorem sort4_correct : sort4.Correct := correct_of_check sort4_check

theorem sorts3_6 : SortsN 3 sort3 ∧ ops sort3 = 6 :=
  ⟨⟨rfl, rfl, rfl, sort3_correct⟩, by decide⟩

theorem sorts4_10 : SortsN 4 sort4 ∧ ops sort4 = 10 :=
  ⟨⟨rfl, rfl, rfl, sort4_correct⟩, by decide⟩

theorem sorts5_18 : SortsN 5 sort5 ∧ ops sort5 = 18 :=
  ⟨⟨rfl, rfl, rfl, sort5_correct⟩, by decide⟩

end Minmax
