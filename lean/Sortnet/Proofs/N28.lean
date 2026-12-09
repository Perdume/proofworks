import Sortnet.Soundness
import Sortnet.Networks

/-!
# `crates/sortnet/networks/n28_d13_s167_repro.txt`

28 channels, 13 layers, 167 comparators.

`native_decide` runs `check` as compiled code: the first layer cuts the `2^28` 0-1 inputs to
the vectors that satisfy its pairs, and the checker enumerates them 54 lanes at a time. Kernel
reduction is far too slow at this size (the kernel needs about a minute for the 16-channel
Batcher network), so this one fact rests on `Lean.ofReduceBool`; everything that turns it into
`n28_sorts` is checked by the kernel.
-/

namespace Sortnet.Proofs

universe u

theorem n28_shape : Networks.n28.length = 13 ∧ Networks.n28.flatten.length = 167 := by
  decide +kernel

theorem n28_check : check 28 Networks.n28 = true := by native_decide

/-- The stored 28-channel network sorts every input, for every key type and total preorder. -/
theorem n28_sorts : Sorts.{u} 28 Networks.n28.flatten := check_sound n28_check

end Sortnet.Proofs
