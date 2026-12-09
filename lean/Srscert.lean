import Srscert.Mod16

/-!
# Srscert

Machine-checked proofs for `crates/srscert`: the residue-class theorems for the Collatz map that
the exact graph prover (`srscert graph C 4 6`, `srscert graph C 4 12`) decides, re-proved in
Lean from the definition of the map, with no trust in the Rust code.

* `Srscert.Collatz.avoid6_mod16`: every trajectory that never reaches 1 meets 6 (mod 16)
  infinitely often.
* `Srscert.Collatz.avoid12_mod16`: the same for 12 (mod 16).
-/
