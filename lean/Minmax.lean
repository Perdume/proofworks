import Minmax.Spec
import Minmax.Upper
import Minmax.Circuit
import Minmax.Results
import Minmax.Three
import Minmax.Median
import Minmax.Audit

/-!
# Minmax

Machine-checked parts of `research/minmax-sort` (OP-14: the fewest three-operand min/max
operations that sort `n` values, `M(n)`). The program model is `Medianet.Program`, so this
library imports `Medianet` (the min/max straight-line programs of `crates/medianet`).

* `Minmax.Spec`: operation count `ops`, `SortsN n p`, `MinOpsIs n m`.
* `Minmax.Upper`: `M(3) ≤ 6`, `M(4) ≤ 10`, `M(5) ≤ 18` (sorting networks, kernel-checked).
* `Minmax.Circuit`: `circuit_of_sorts`: a program sorting `n` values with `m` operations
  gives an AND/OR circuit on truth tables with exactly `m` gates computing every `THR_k`.
  This is the statement the exhaustive search `fsearch/msearch3` decides.
* `Minmax.Results`: `minOps5`: if no circuit with at most 17 gates computes
  `THR_1, ..., THR_5`, then `M(5) = 18` (and `minOps3`, `minOps4` from the DRAT bounds).
* `Minmax.Three`: `minOps3_eq : MinOpsIs 3 6` with no hypothesis: the circuit bound for three
  inputs by an exhaustive search over sets of truth tables, run in the kernel.
* `Minmax.Median`: the same reduction for any ranks; median programs give `MAJ_n` circuits
  (OP-01). The median of 3 takes 4 operations (kernel search, no hypothesis), of 5 takes 10
  and of 7 takes 19 or 20 given the DRAT circuit bounds.
* `Minmax.Audit`: pinned axioms.
-/
