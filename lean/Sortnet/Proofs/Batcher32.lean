import Sortnet.Soundness
import Sortnet.Networks

/-! # The 32-key straight-line kernel network (see `Sortnet.Proofs.Batcher`) -/

namespace Sortnet.Proofs

universe u

theorem batcher32_check : checkFlat 32 Networks.batcher32 = true := by native_decide

/-- The 32-key kernel network sorts every input. -/
theorem batcher32_sorts : Sorts.{u} 32 Networks.batcher32 := checkFlat_sound batcher32_check

/-- The checker is not vacuous: the stored 32-channel network with the first comparator of its
last layer removed is rejected. -/
theorem n32_minus_one_rejected :
    check 32 (Networks.n32.set 13 (Networks.n32[13]!.drop 1)) = false := by native_decide

end Sortnet.Proofs
