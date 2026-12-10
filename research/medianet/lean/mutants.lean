/-
Mutation test for the Lean kernel checker (lean/Medianet): every single-instruction mutant
of every kernel must fail `checkProgram`, so the check is not vacuous.

    cd lean && lake build Medianet && lake env lean ../research/medianet/lean/mutants.lean

Mutants per kernel: each instruction dropped, each instruction with its min and max
destinations swapped, and the output registers moved by one (2 * instructions + 1; 1,018
over the 12 kernels). Uses compiled `#eval`, about 3 minutes on one core.
Result (2026-12-09, sel7x7 at 240 ops): 0 survivors for every kernel; the 12 unmutated
kernels pass.
-/
import Medianet
open Medianet Medianet.Kernels

def dropAt (p : Program) (i : Nat) : Program := { p with instrs := p.instrs.eraseIdx i }
def swapDst (ins : Instr) : Instr := { ins with minDst := ins.maxDst, maxDst := ins.minDst }
def flipAt (p : Program) (i : Nat) : Program := { p with instrs := p.instrs.modify i swapDst }
def kOf (p : Program) : Nat := if p.n == 25 && p.pre == .none then 1 else 0
def mutants (p : Program) : List Program :=
  (List.range p.instrs.length).flatMap (fun i => [dropAt p i, flipAt p i]) ++
  [{ p with outs := p.outs.map (· + 1) }]
def survivors (p : Program) : Nat := ((mutants p).filter (fun q => checkProgram q (kOf q))).length

-- (name, mutants, survivors): survivors must be 0
#eval Kernels.all.map (fun p => (p.name, (mutants p).length, survivors p))
-- the kernels themselves pass
#eval Kernels.all.map (fun p => checkProgram p (kOf p))
