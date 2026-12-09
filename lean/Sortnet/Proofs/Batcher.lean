import Sortnet.Soundness
import Sortnet.Networks

/-!
# The straight-line kernel networks (`crates/sortnet/src/kernels/fixed.rs`)

`batch_sort` runs these Batcher odd-even merge networks as straight-line AVX2 code for 8,
16 and 32 keys. The 8-key network is checked by the kernel alone (`decide +kernel`, under a
second). The 16-key one takes the kernel about a minute, and the 32-key one is out of reach,
so both use `native_decide` (about 0.1 s and 5 s of compiled code).
-/

namespace Sortnet.Proofs

universe u

theorem batcher8_check : checkFlat 8 Networks.batcher8 = true := by decide +kernel

/-- The 8-key kernel network sorts every input (kernel-checked, no `native_decide`). -/
theorem batcher8_sorts : Sorts.{u} 8 Networks.batcher8 := checkFlat_sound batcher8_check

theorem batcher16_check : checkFlat 16 Networks.batcher16 = true := by native_decide

/-- The 16-key kernel network sorts every input. -/
theorem batcher16_sorts : Sorts.{u} 16 Networks.batcher16 := checkFlat_sound batcher16_check

/-- The checker is not vacuous: without its last comparator the 8-key network is rejected
(kernel-checked). -/
theorem batcher8_dropLast_rejected : checkFlat 8 Networks.batcher8.dropLast = false := by
  decide +kernel

end Sortnet.Proofs
