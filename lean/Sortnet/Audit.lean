import Sortnet.Network
import Sortnet.ZeroOne
import Sortnet.Soundness
import Sortnet.KSoundness
import Sortnet.Proofs.N28
import Sortnet.Proofs.N29
import Sortnet.Proofs.N30
import Sortnet.Proofs.N31
import Sortnet.Proofs.N32
import Sortnet.Proofs.Batcher8
import Sortnet.Proofs.Batcher16
import Sortnet.Proofs.Batcher32
import Sortnet.Proofs.Rejected

/-!
# Trust base of every headline theorem

The build fails if any of these axiom lists changes. `propext`, `Classical.choice` and
`Quot.sound` are Lean's standard axioms; no theorem here uses `native_decide`, `sorry` or any
other axiom. Every finite check runs in the kernel (`decide +kernel`).
-/

/--
info: 'Sortnet.zero_one_principle' depends on axioms: [propext, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.zero_one_principle

/--
info: 'Sortnet.run_perm' depends on axioms: [propext]
-/
#guard_msgs in #print axioms Sortnet.run_perm

/--
info: 'Sortnet.Sorted.le_of_le' depends on axioms: [propext, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.Sorted.le_of_le

/--
info: 'Sortnet.check_sound' depends on axioms: [propext, Classical.choice, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.check_sound

/--
info: 'Sortnet.kcheck_sound' depends on axioms: [propext, Classical.choice, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.kcheck_sound

/--
info: 'Sortnet.Proofs.n28_sorts' depends on axioms: [propext, Classical.choice, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.Proofs.n28_sorts

/--
info: 'Sortnet.Proofs.n29_sorts' depends on axioms: [propext, Classical.choice, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.Proofs.n29_sorts

/--
info: 'Sortnet.Proofs.n30_sorts' depends on axioms: [propext, Classical.choice, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.Proofs.n30_sorts

/--
info: 'Sortnet.Proofs.n31_sorts' depends on axioms: [propext, Classical.choice, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.Proofs.n31_sorts

/--
info: 'Sortnet.Proofs.n32_sorts' depends on axioms: [propext, Classical.choice, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.Proofs.n32_sorts

/--
info: 'Sortnet.Proofs.batcher8_sorts' depends on axioms: [propext, Classical.choice, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.Proofs.batcher8_sorts

/--
info: 'Sortnet.Proofs.batcher16_sorts' depends on axioms: [propext, Classical.choice, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.Proofs.batcher16_sorts

/--
info: 'Sortnet.Proofs.batcher32_sorts' depends on axioms: [propext, Classical.choice, Quot.sound]
-/
#guard_msgs in #print axioms Sortnet.Proofs.batcher32_sorts

/--
info: 'Sortnet.Proofs.batcher8_dropLast_rejected' depends on axioms: [propext]
-/
#guard_msgs in #print axioms Sortnet.Proofs.batcher8_dropLast_rejected

/--
info: 'Sortnet.Proofs.batcher16_dropLast_rejected' depends on axioms: [propext]
-/
#guard_msgs in #print axioms Sortnet.Proofs.batcher16_dropLast_rejected

/--
info: 'Sortnet.Proofs.n28_minus_one_rejected' depends on axioms: [propext]
-/
#guard_msgs in #print axioms Sortnet.Proofs.n28_minus_one_rejected
