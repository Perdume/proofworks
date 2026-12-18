import Locarr.Results

/-!
Pinned axioms of the headline theorems: a change in the trust base fails the build.
"kernel" here means `propext`, `Classical.choice` and `Quot.sound` only; no theorem in
`Locarr` uses `native_decide` (the array check runs in the kernel, `decide +kernel`).
-/

/-- info: 'Locarr.check_sound' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Locarr.check_sound

/-- info: 'Locarr.la13x14_isLA' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Locarr.la13x14_isLA

/-- info: 'Locarr.isLA_take' depends on axioms: [propext, Quot.sound] -/
#guard_msgs in #print axioms Locarr.isLA_take

/-- info: 'Locarr.laExists_of_le' depends on axioms: [propext, Quot.sound] -/
#guard_msgs in #print axioms Locarr.laExists_of_le

/-- info: 'Locarr.lanumber_13_14' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms Locarr.lanumber_13_14
