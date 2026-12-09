import Sortnet.Soundness
import Sortnet.Networks

/-!
# `crates/sortnet/networks/n30_d14_s187_drop.txt`

30 channels, 14 layers, 187 comparators.

`native_decide` runs `check` as compiled code: the first layer cuts the `2^30` 0-1 inputs to
the vectors that satisfy its pairs, and the checker enumerates them 54 lanes at a time. Kernel
reduction is far too slow at this size (the kernel needs about a minute for the 16-channel
Batcher network), so this one fact rests on `Lean.ofReduceBool`; everything that turns it into
`n30_sorts` is checked by the kernel.
-/

namespace Sortnet.Proofs

universe u

theorem n30_shape : Networks.n30.length = 14 ∧ Networks.n30.flatten.length = 187 := by
  decide +kernel

theorem n30_check : check 30 Networks.n30 = true := by native_decide

/-- The stored 30-channel network sorts every input, for every key type and total preorder. -/
theorem n30_sorts : Sorts.{u} 30 Networks.n30.flatten := check_sound n30_check

end Sortnet.Proofs
