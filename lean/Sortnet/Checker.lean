import Sortnet.ZeroOne

/-!
# A verified exhaustive checker

`check n layers` decides whether the network `layers.flatten` sorts all 0-1 inputs on `n`
channels, and `check_sound` proves that a `true` answer means the network sorts every input
(via the 0-1 principle). This checker is shaped for compiled code (`#eval`, or `native_decide`
with `precompileModules`): about 5 s for a 32-channel network. The proofs of the shipped networks
use the kernel checker `kcheck` (`Sortnet.KChecker`) instead, so that they need no
`native_decide`; nothing about either checker's strategy is trusted, only its theorem.

**Strategy** (the same reduction as `crates/sortnet/src/verify.rs`).

1. *First layer.* After a first layer `L1` of pairwise disjoint comparators every output
   satisfies `w i ≤ w j` for each `(i, j) ∈ L1` (`first_layer_ordered`). So it is enough
   that the remaining comparators `R` sort every 0-1 vector `w` with that property: `3` states
   per first-layer pair instead of `4`, `3^16` vectors instead of `2^32` for `n = 32`.
2. *Bit slicing.* A block is an `Array Nat` with one word per channel; bit `l` of every word
   together is one 0-1 vector ("lane `l`"). A comparator is `(a, b) ↦ (a &&& b, a ||| b)` on
   the two words, so one pass over `R` checks every lane at once (`lane_runB`). Words have
   54 bits so they stay unboxed scalars in compiled code.
3. *Lanes.* Up to three first-layer pairs (`3^3 = 27` states) and one more channel (`2`
   states) are spread over the `54` lanes with the fixed patterns `patA`, `patB`, `patS`.
4. *Search.* The other channels are enumerated depth-first (`dfs`): three branches for a
   first-layer pair, two for a lone channel. A mask drops lanes that violate a first-layer
   constraint between a lane channel and a searched channel.

The lane/search split comes from `plan`; `checkWith` re-checks whatever it is given (pairs
come from `L1`, every channel is covered), so `plan` needs no proof.
-/

namespace Sortnet

universe u

/-! ## The first layer -/

/-- The comparators of `L` touch pairwise disjoint channels. -/
def disjointB : List Comparator → Bool
  | [] => true
  | c :: cs => cs.all (fun d => c.1 != d.1 && c.1 != d.2 && c.2 != d.1 && c.2 != d.2) &&
      disjointB cs

/-- After a layer of disjoint comparators, each of its pairs is in order. -/
theorem first_layer_ordered {α : Type u} {le : α → α → Bool} (hle : TotalPreorder le) :
    ∀ (L : List Comparator), disjointB L = true → ∀ (v : Nat → α), ∀ c ∈ L,
      le (run le L v c.1) (run le L v c.2) = true
  | [], _, _, _, h => nomatch h
  | c :: cs, hL, v, d, hd => by
    simp only [disjointB, Bool.and_eq_true, List.all_eq_true, bne_iff_ne, ne_eq] at hL
    obtain ⟨hc, hcs⟩ := hL
    rw [run_cons]
    rcases List.mem_cons.mp hd with rfl | hd
    · rw [run_of_untouched le (fun e he => ⟨(hc e he).1.1.1, (hc e he).1.1.2⟩),
          run_of_untouched le (fun e he => ⟨(hc e he).1.2, (hc e he).2⟩)]
      exact cmp_ordered hle v _
    · exact first_layer_ordered hle cs hcs _ d hd

namespace Check

/-! ## Words and lanes -/

/-- All 54 lane bits set. -/
def ones : Nat := 0x3FFFFFFFFFFFFF

theorem ones_eq : ones = 2 ^ 54 - 1 := by decide

/-- A channel that holds the same value in every lane. -/
def enc (b : Bool) : Nat := if b then ones else 0

/-- Lane patterns for the two channels of lane pair `p < 3`: lane `l` has digit
`d = l / 3^p % 3`, and the pair reads `(0,0)`, `(0,1)`, `(1,1)` for `d = 0, 1, 2`. -/
def patA : Nat → Nat
  | 0 => 0x24924924924924
  | 1 => 0x381C0E070381C0
  | 2 => 0x3FE00007FC0000
  | _ => 0

/-- See `patA`. -/
def patB : Nat → Nat
  | 0 => 0x36DB6DB6DB6DB6
  | 1 => 0x3F1F8FC7E3F1F8
  | 2 => 0x3FFFF007FFFE00
  | _ => 0

/-- Lane pattern for the extra lone channel: set in lanes `27..53`. -/
def patS : Nat := 0x3FFFFFF8000000

/-- Lane `l` of a block: channel `c` is bit `l` of word `c`. -/
def lane (B : Array Nat) (l : Nat) : Nat → Bool := fun c => (B.getD c 0).testBit l

/-- One comparator on every lane of a block. -/
@[inline] def cmpB (B : Array Nat) (c : Comparator) : Array Nat :=
  let a := B.getD c.1 0
  let b := B.getD c.2 0
  (B.setIfInBounds c.1 (a &&& b)).setIfInBounds c.2 (a ||| b)

/-- A network on every lane of a block. -/
def runB (net : List Comparator) (B : Array Nat) : Array Nat := net.foldl cmpB B

/-- Lanes that violate some constraint `(i, j) ∈ P`, that is have `1` on `i` and `0` on `j`. -/
def badMask (P : List Comparator) (B : Array Nat) : Nat :=
  P.foldl (fun acc c => acc ||| (B.getD c.1 0 &&& (B.getD c.2 0 ^^^ ones))) 0

/-- `f k` for every `k < n`. -/
def allBelow (f : Nat → Bool) : Nat → Bool
  | 0 => true
  | k + 1 => f k && allBelow f k

/-- Every lane set in `ok` is sorted on the first `n` channels. -/
def sortedB (n : Nat) (ok : Nat) (B : Array Nat) : Bool :=
  allBelow (fun k => (B.getD k 0 &&& (B.getD (k + 1) 0 ^^^ ones) &&& ok) == 0) (n - 1)

/-- Write the lane patterns of pairs `m, m+1, ...`. -/
def writePairs : List Comparator → Nat → Array Nat → Array Nat
  | [], _, B => B
  | c :: cs, m, B => writePairs cs (m + 1) ((B.setIfInBounds c.1 (patA m)).setIfInBounds c.2 (patB m))

/-- Write the lane patterns: lone channel `ls` first, then the lane pairs `lp`. -/
def writeLanes (lp : List Comparator) (ls : Option Nat) (B : Array Nat) : Array Nat :=
  writePairs lp 0 (match ls with | some s => B.setIfInBounds s patS | none => B)

/-- One leaf of the search: fill in the lane channels, drop lanes that break a constraint of
`P`, run `R` and check that every remaining lane is sorted. -/
def leafOK (n : Nat) (P R lp : List Comparator) (ls : Option Nat) (B : Array Nat) : Bool :=
  let B := writeLanes lp ls B
  sortedB n (badMask P B ^^^ ones) (runB R B)

/-- A searched piece: a first-layer pair (three states) or a lone channel (two states). -/
inductive Piece where
  | pair (i j : Nat)
  | single (c : Nat)

/-- The channels of a piece. -/
def Piece.chans : Piece → List Nat
  | .pair i j => [i, j]
  | .single c => [c]

/-- Depth-first search over the pieces; every leaf runs `leafOK`. -/
def dfs (n : Nat) (P R lp : List Comparator) (ls : Option Nat) : List Piece → Array Nat → Bool
  | [], B => leafOK n P R lp ls B
  | .pair i j :: ps, B =>
      dfs n P R lp ls ps ((B.setIfInBounds i 0).setIfInBounds j 0) &&
      dfs n P R lp ls ps ((B.setIfInBounds i 0).setIfInBounds j ones) &&
      dfs n P R lp ls ps ((B.setIfInBounds i ones).setIfInBounds j ones)
  | .single c :: ps, B =>
      dfs n P R lp ls ps (B.setIfInBounds c 0) && dfs n P R lp ls ps (B.setIfInBounds c ones)

/-- Channel `c` is a lane channel. -/
def isLane (lp : List Comparator) (ls : Option Nat) (c : Nat) : Bool :=
  lp.any (fun d => d.1 == c || d.2 == c) || ls == some c

/-- Every check the soundness proof relies on, then the search. -/
def checkWith (n : Nat) (L1 R lp : List Comparator) (ls : Option Nat) (pieces : List Piece) :
    Bool :=
  Valid n (L1 ++ R) && disjointB L1 && decide (lp.length ≤ 3) && lp.all (L1.contains ·) &&
  pieces.all (fun p => match p with | .pair i j => L1.contains (i, j) | .single _ => true) &&
  allBelow (fun c => isLane lp ls c || pieces.any (fun p => p.chans.contains c)) n &&
  dfs n L1 R lp ls pieces (Array.replicate n 0)

/-- Split the channels: the first three first-layer pairs and the first channel outside the
first layer go to lanes; the rest of the first layer and the other lone channels are
searched. -/
def plan (n : Nat) (L1 : List Comparator) : List Comparator × Option Nat × List Piece :=
  let lp := L1.take 3
  let rest := (L1.drop 3).map (fun c => Piece.pair c.1 c.2)
  let used := L1.flatMap (fun c => [c.1, c.2])
  match (List.range n).filter (fun c => !used.contains c) with
  | [] => (lp, none, rest)
  | s :: free => (lp, some s, rest ++ free.map Piece.single)

end Check

/-- Decide whether the network given by its layers sorts all inputs on `n` channels. -/
def check (n : Nat) (layers : List (List Comparator)) : Bool :=
  match layers with
  | [] => decide (n ≤ 1)
  | L1 :: rest =>
    let (lp, ls, pieces) := Check.plan n L1
    Check.checkWith n L1 rest.flatten lp ls pieces

/-- Length of the longest prefix of a flat comparator list whose comparators touch pairwise
distinct channels: its first layer. -/
def Check.layerPrefix (net : List Comparator) : Nat := go [] net 0
where
  go (seen : List Nat) : List Comparator → Nat → Nat
    | [], k => k
    | c :: cs, k =>
      if seen.contains c.1 || seen.contains c.2 || c.1 == c.2 then k
      else go (c.1 :: c.2 :: seen) cs (k + 1)

/-- `check` for a flat comparator list: its first layer is the longest disjoint prefix. -/
def checkFlat (n : Nat) (net : List Comparator) : Bool :=
  let k := Check.layerPrefix net
  check n [net.take k, net.drop k]

end Sortnet
