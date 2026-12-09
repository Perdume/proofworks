import Medianet.Program
import Medianet.Order
import Medianet.Packed
import Medianet.Correct
import Medianet.Kernels
import Medianet.Proofs
import Medianet.Filter
import Medianet.Audit

/-!
# Medianet

Machine-checked proofs for `crates/medianet`: every min/max kernel in
`crates/medianet/kernels/*.mm` computes what its header says, for every input of every
lawfully ordered type, and the separable 3x3, 5x5 and 7x7 filters return the median of the
window. Core Lean only; the exhaustive 0-1 checks run in the Lean kernel (`decide +kernel`).

* `Medianet.Program`: the `.mm` program model and its semantics.
* `Medianet.Order`: ranks, `sort`, and the 0-1 principle.
* `Medianet.Packed`: the bit-packed exhaustive checker and its soundness proof.
* `Medianet.Correct`: `Program.Correct` and `correct_of_check`.
* `Medianet.Kernels`: the kernels, generated from the `.mm` files (`gen_kernels.py`).
* `Medianet.Proofs`: one kernel check and one correctness theorem per kernel.
* `Medianet.Filter`: readable statements and the separable filter theorems.
* `Medianet.Audit`: pinned axioms, instances for the crate's integer pixel types, smoke tests.
-/
