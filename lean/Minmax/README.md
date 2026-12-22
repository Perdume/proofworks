# Minmax: sorting with min/max operations (OP-14)

Lean 4 proofs for [`research/minmax-sort`](../../research/minmax-sort/README.md). Built by
`make lean` (root) or `make verify` in `lean/`, with no dependencies beyond core Lean. The
library imports `Medianet` for its program model (the min/max straight-line programs of
`crates/medianet`); a clean build of `Minmax` on top of a built `Medianet` takes about a minute,
most of it the kernel search of `check3_true`.

## What is proved

| theorem | statement | trust |
|---|---|---|
| `Minmax.sorts3_6`, `sorts4_10`, `sorts5_18` | programs with 6, 10 and 18 operations sort 3, 4 and 5 values (sorting networks with 3, 5, 9 compare-exchanges) | kernel (`decide +kernel` on the exhaustive 0-1 check) |
| `Minmax.circuit_of_sorts` | a program that sorts `n ≥ 1` values with `m` operations gives an AND/OR circuit on truth tables with exactly `m` gates whose signals include `THR_1, ..., THR_n` | kernel |
| `Minmax.le_ops_of_circuits` | a lower bound for such circuits is a lower bound for sorting programs | kernel |
| `Minmax.minOps5` | `(∀ gs, SortCircuit 5 gs → 18 ≤ gs.length) → MinOpsIs 5 18` | kernel |
| `Minmax.minOps3`, `minOps4` | the same for `M(3) = 6` and `M(4) = 10` | kernel |
| `Minmax.minOps3_eq` | `MinOpsIs 3 6`, with no hypothesis: no circuit with at most 5 gates computes `THR_1, THR_2, THR_3` of three inputs | kernel (`check3_true`: `decide +kernel` on a search over 599 + 37,330 sets of truth tables, about 50 s) |

"kernel" means `propext`, `Classical.choice` and `Quot.sound` only; `Minmax/Audit.lean` pins
the axioms with `#guard_msgs in #print axioms`.

## The definitions

* `ops p`: the number of written results of `p` (an instruction that writes both the minimum
  and the maximum counts 2). This is the count of three-operand SIMD `min`/`max`
  instructions; copies are free, and a value may be read any number of times.
* `SortsN n p`: `p` has `n` inputs, no precondition, outputs the whole sorted input, and is
  `Medianet.Program.Correct`: for every type with a lawful linear order, every input and every
  initial value of the other registers, output `i` is element `i` of the sorted input.
* `MinOpsIs n m`: some program sorts `n` values with `m` operations, and every sorting
  program has at least `m`.
* `SortCircuit n gs`: `gs` is a list of gates, each the AND or the OR of two earlier signals
  (the `n` input truth tables first), and `thrTT n k` is a signal for every `1 ≤ k ≤ n`. A
  truth table of `n` variables is a number below `2^(2^n)` whose bit `x` is the value on the
  input vector with bits `x`.

## How the reduction works (`Circuit.lean`)

The program is run on bit-packed truth tables (`&&&` for min, `|||` for max), with the
registers it never writes holding the truth table of input 0. The semantics allows any value
there, and this choice keeps every value a signal: no constant is needed. A symbolic run
(`symExec`) records one gate per written result and, for every register, which signal it
holds; `Sim` is the invariant between the two runs. At the end, output `r` is a signal, and
`out_testBit` shows that its bit `x` is `THR_{n-r}(x)`: monotone maps commute with the
program (`Medianet.Mono.run`), `x ↦ [x > 0]` on the 0-1 input vector of `x` turns the sorted
output into a thermometer code (`Medianet.sorted_bool`), and `Medianet.run_testBit` connects
bit `x` of the packed run with the run on that vector.

## What is not proved in Lean

`minOps5` takes "no AND/OR circuit with at most 17 gates computes `THR_1, ..., THR_5`" as its
hypothesis. That statement is established outside Lean, twice, by programs that share no code:
the exhaustive search `fsearch/msearch3 5 17`, which refuted all 442 orbits of 4-gate prefixes
(2026-12-18, logs `fsearch/logs/sort5_N17_*.log`;
[`fsearch/METHOD.md`](../../research/minmax-sort/fsearch/METHOD.md) gives its pruning rules and
their proofs on paper), and the SAT encoding `split_cnf.py 5 15` split into 399 cubes, each
refuted by CaDiCaL with an LRAT proof that lrat-check verified (`certs/SORT5_split.cert`).
Likewise `minOps4` takes the circuit bound that `certs/SORT4_lb10.cert` certifies with DRAT for
the CNF of `sort_cnf.py`. Neither the search nor the CNF encodings are formalized.

For three inputs the bound is proved in Lean (`Three.lean`): the mask of the signals of a
circuit with `d` gates is reachable from the mask of the inputs in `d` steps of `expand`
(`reach_signals`), and `check3_true` walks every mask reachable in at most five steps. The same
search for four inputs (nine gates) is far beyond kernel evaluation.
