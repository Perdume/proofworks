import Sortnet.Soundness
import Sortnet.Networks

/-!
# `crates/sortnet/networks/n29_d14_s179_drop.txt`

29 channels, 14 layers, 179 comparators.

`native_decide` runs `check` as compiled code: the first layer cuts the `2^29` 0-1 inputs to
the vectors that satisfy its pairs, and the checker enumerates them 54 lanes at a time. Kernel
reduction is far too slow at this size (the kernel needs about a minute for the 16-channel
Batcher network), so this one fact rests on `Lean.ofReduceBool`; everything that turns it into
`n29_sorts` is checked by the kernel.
-/

namespace Sortnet.Proofs

universe u

theorem n29_shape : Networks.n29.length = 14 ∧ Networks.n29.flatten.length = 179 := by
  decide +kernel

theorem n29_check : check 29 Networks.n29 = true := by native_decide

/-- The stored 29-channel network sorts every input, for every key type and total preorder. -/
theorem n29_sorts : Sorts.{u} 29 Networks.n29.flatten := check_sound n29_check

end Sortnet.Proofs
