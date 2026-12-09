import Sortnet.Soundness
import Sortnet.Networks

/-!
# `crates/sortnet/networks/n31_d14_s192_drop.txt`

31 channels, 14 layers, 192 comparators.

`native_decide` runs `check` as compiled code: the first layer cuts the `2^31` 0-1 inputs to
the vectors that satisfy its pairs, and the checker enumerates them 54 lanes at a time. Kernel
reduction is far too slow at this size (the kernel needs about a minute for the 16-channel
Batcher network), so this one fact rests on `Lean.ofReduceBool`; everything that turns it into
`n31_sorts` is checked by the kernel.
-/

namespace Sortnet.Proofs

universe u

theorem n31_shape : Networks.n31.length = 14 ∧ Networks.n31.flatten.length = 192 := by
  decide +kernel

theorem n31_check : check 31 Networks.n31 = true := by native_decide

/-- The stored 31-channel network sorts every input, for every key type and total preorder. -/
theorem n31_sorts : Sorts.{u} 31 Networks.n31.flatten := check_sound n31_check

end Sortnet.Proofs
