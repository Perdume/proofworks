import Sortnet.Soundness
import Sortnet.Networks

/-!
# `crates/sortnet/networks/n32_d14_s197_repro.txt`

32 channels, 14 layers, 197 comparators.

`native_decide` runs `check` as compiled code: the first layer cuts the `2^32` 0-1 inputs to
the vectors that satisfy its pairs, and the checker enumerates them 54 lanes at a time. Kernel
reduction is far too slow at this size (the kernel needs about a minute for the 16-channel
Batcher network), so this one fact rests on `Lean.ofReduceBool`; everything that turns it into
`n32_sorts` is checked by the kernel.
-/

namespace Sortnet.Proofs

universe u

theorem n32_shape : Networks.n32.length = 14 ∧ Networks.n32.flatten.length = 197 := by
  decide +kernel

theorem n32_check : check 32 Networks.n32 = true := by native_decide

/-- The stored 32-channel network sorts every input, for every key type and total preorder. -/
theorem n32_sorts : Sorts.{u} 32 Networks.n32.flatten := check_sound n32_check

end Sortnet.Proofs
