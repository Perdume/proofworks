/-!
# Min/max straight-line programs

The Lean model of `crates/medianet/src/program.rs`. A program works on a file of numbered
registers; registers `0 .. n-1` hold the inputs. Every instruction reads two registers and
then writes the minimum and/or the maximum of the two values (all reads happen before the
writes). The `.mm` statement `cx a b` is `⟨a, b, some a, some b⟩`, `min d a b` is
`⟨a, b, some d, none⟩` and `max d a b` is `⟨a, b, none, some d⟩`.

The semantics is parametric in the two operations, so the same definition runs a program
on a totally ordered type (`min`, `max`), on `Bool` (`&&`, `||`) and on bit-packed `Nat`s
(`&&&`, `|||`). Registers that are not inputs start out holding an arbitrary value `d`;
the theorems hold for every `d`, so they do not depend on what an unwritten register holds.
-/

namespace Medianet

/-- One instruction: read registers `a` and `b`, then write `min` to `minDst` and `max` to
`maxDst` (either may be absent). -/
structure Instr where
  a : Nat
  b : Nat
  minDst : Option Nat
  maxDst : Option Nat
  deriving Repr, DecidableEq

/-- What the program may assume about its inputs (`pre` line of a `.mm` file). -/
inductive Pre where
  /-- Every input vector is allowed. -/
  | none
  /-- `cols c h`: the inputs are `c` columns of `h` values in column-major order, and every
  column is sorted ascending. -/
  | cols (c h : Nat)
  deriving Repr, DecidableEq

/-- What the outputs must be (`spec` line of a `.mm` file). -/
inductive Spec where
  /-- One output: the median (rank `n / 2` of `n` inputs, `n` odd). -/
  | median
  /-- `n` outputs: output `i` is rank `i` (a sorting network). -/
  | sort
  /-- One output per listed rank (0 = smallest). -/
  | ranks (rs : List Nat)
  deriving Repr, DecidableEq

/-- A `.mm` kernel: `n` inputs, `regs` registers, the instructions and the output registers. -/
structure Program where
  name : String
  n : Nat
  pre : Pre
  spec : Spec
  regs : Nat
  instrs : List Instr
  outs : List Nat
  deriving Repr

/-- The ranks a specification asks for, for `n` inputs. -/
def Spec.ranks? : Spec → Nat → List Nat
  | .median, n => [n / 2]
  | .sort, n => List.range n
  | .ranks rs, _ => rs

section Semantics
variable {α : Type}

/-- Write `v` to register `k`, if there is a `k`. -/
def setOpt (rs : List α) : Option Nat → α → List α
  | none, _ => rs
  | some k, v => rs.set k v

/-- One instruction on the register file `rs` (`d` is read for a register past the end). -/
def step (mn mx : α → α → α) (d : α) (rs : List α) (i : Instr) : List α :=
  let va := rs.getD i.a d
  let vb := rs.getD i.b d
  setOpt (setOpt rs i.minDst (mn va vb)) i.maxDst (mx va vb)

/-- Run the instructions in order. -/
def exec (mn mx : α → α → α) (d : α) (is : List Instr) (rs : List α) : List α :=
  is.foldl (step mn mx d) rs

/-- Run program `p` on the inputs `xs`; registers past the inputs start as `d`.
The result is the list of output registers. -/
def run (mn mx : α → α → α) (p : Program) (xs : List α) (d : α) : List α :=
  let rs := exec mn mx d p.instrs (xs ++ List.replicate (p.regs - xs.length) d)
  p.outs.map (fun o => rs.getD o d)

end Semantics

/-! ## Every map that commutes with the two operations commutes with a program -/

section Commute
variable {α β : Type}

theorem getD_map' (f : α → β) (rs : List α) (i : Nat) (d : α) :
    (rs.map f).getD i (f d) = f (rs.getD i d) := by
  simp [List.getD_eq_getElem?_getD]

theorem setOpt_map (f : α → β) (rs : List α) (k : Option Nat) (v : α) :
    (setOpt rs k v).map f = setOpt (rs.map f) k (f v) := by
  cases k <;> simp [setOpt]

theorem exec_map (f : α → β) {mn mx : α → α → α} {mn' mx' : β → β → β}
    (hmn : ∀ a b, f (mn a b) = mn' (f a) (f b)) (hmx : ∀ a b, f (mx a b) = mx' (f a) (f b))
    (d : α) (is : List Instr) (rs : List α) :
    (exec mn mx d is rs).map f = exec mn' mx' (f d) is (rs.map f) := by
  induction is generalizing rs with
  | nil => rfl
  | cons i is ih =>
    simp only [exec, List.foldl_cons] at ih ⊢
    rw [ih]
    congr 1
    simp only [step, setOpt_map, hmn, hmx, getD_map']

theorem run_map (f : α → β) {mn mx : α → α → α} {mn' mx' : β → β → β}
    (hmn : ∀ a b, f (mn a b) = mn' (f a) (f b)) (hmx : ∀ a b, f (mx a b) = mx' (f a) (f b))
    (p : Program) (xs : List α) (d : α) :
    (run mn mx p xs d).map f = run mn' mx' p (xs.map f) (f d) := by
  simp only [run, List.map_map, List.length_map]
  have := exec_map f hmn hmx d p.instrs (xs ++ List.replicate (p.regs - xs.length) d)
  simp only [List.map_append, List.map_replicate] at this
  rw [← this]
  apply List.map_congr_left
  intro o _
  simp [Function.comp]

theorem length_run (mn mx : α → α → α) (p : Program) (xs : List α) (d : α) :
    (run mn mx p xs d).length = p.outs.length := by
  simp [run]

end Commute

end Medianet
