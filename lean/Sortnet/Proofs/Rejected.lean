import Sortnet.KSoundness
import Sortnet.Networks

/-!
# The checkers are not vacuous

Both checkers reject a network with one comparator removed (kernel-checked).
-/

namespace Sortnet.Proofs

/-- `checkFlat` (the compiled checker) rejects the 8-key network without its last comparator. -/
theorem batcher8_dropLast_rejected : checkFlat 8 Networks.batcher8.dropLast = false := by
  decide +kernel

/-- `kcheck` rejects the 16-key network without its last comparator. -/
theorem batcher16_dropLast_rejected : kcheckFlat 16 Networks.batcher16.dropLast = false := by
  decide +kernel

/-- `kcheck` rejects the stored 28-channel network with the first comparator of its last layer
removed. -/
theorem n28_minus_one_rejected :
    kcheck 28 (Networks.n28.set 12 (Networks.n28[12]!.drop 1)) = false := by
  decide +kernel

end Sortnet.Proofs
