import Medianet.Correct

/-!
What "sorting `n` values with `m` min/max operations" means.

The program model is `Medianet.Program` (the model of `crates/medianet`): registers, inputs in
registers `0 .. n-1`, and instructions that read two registers and write their minimum and/or
their maximum. A value may be read any number of times (fan-out is free) and a result may be
dropped, so these are the fan-out-free min/max straight-line programs of OP-14
(`research/minmax-sort/README.md`). Each written result is one operation, the count of
three-operand SIMD `min`/`max` instructions (`vpminsd dst, a, b`); copies are free.

`Program.Correct` (Medianet) is semantic: for every type with a lawful linear order, every
input and every initial value of the other registers, output `i` is element `i` of the
sorted input.
-/

namespace Minmax

open Medianet

/-- Operations performed by one instruction: one per written result. -/
def Instr.ops (i : Instr) : Nat :=
  (if i.minDst.isSome then 1 else 0) + (if i.maxDst.isSome then 1 else 0)

/-- Number of min/max operations of a program. -/
def ops (p : Program) : Nat :=
  (p.instrs.map Instr.ops).sum

/-- `p` sorts `n` values: `n` inputs, no precondition, outputs the whole sorted input, and is
correct for every lawfully ordered type. -/
def SortsN (n : Nat) (p : Program) : Prop :=
  p.n = n ∧ p.pre = .none ∧ p.spec = .sort ∧ p.Correct

/-- `M(n) = m`: some program sorts `n` values with `m` operations and none uses fewer. -/
def MinOpsIs (n m : Nat) : Prop :=
  (∃ p, SortsN n p ∧ ops p = m) ∧ ∀ p, SortsN n p → m ≤ ops p

end Minmax
