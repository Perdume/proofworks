import Checkdigit.Z9
import Checkdigit.Examples

/-!
Pinned axioms of the headline theorems: a change in the trust base fails the build.
No theorem in `Checkdigit` uses `native_decide`; the finite checks of `Checkdigit.Z9` and
`Checkdigit.Examples` run in the kernel (`decide +kernel`) or by `decide`.
-/

/-- info: 'Checkdigit.z9_detects' depends on axioms: [propext] -/
#guard_msgs in #print axioms Checkdigit.z9_detects

/-- info: 'Checkdigit.z9_slices' depends on axioms: [propext, Quot.sound] -/
#guard_msgs in #print axioms Checkdigit.z9_slices

/-- info: 'Checkdigit.z9_shift' depends on axioms: [propext, Quot.sound] -/
#guard_msgs in #print axioms Checkdigit.z9_shift

/-- info: 'Checkdigit.z9_misses_jump' depends on axioms: [propext, Quot.sound] -/
#guard_msgs in #print axioms Checkdigit.z9_misses_jump
