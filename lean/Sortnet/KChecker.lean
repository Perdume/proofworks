import Sortnet.Checker

/-!
# A checker for the kernel

`kcheck` decides the same question as `check`, but is shaped for kernel reduction
(`decide +kernel`) instead of compiled code. The kernel evaluates `Nat` arithmetic with GMP,
so a block holds one *big* `Nat` per channel with one bit per lane, and the lanes cover every
state of the chosen first-layer pairs at once (mixed radix: three states per pair, two per
lone channel). A box of `3^14` lanes is a 4.8-million-bit number per channel, and a
comparator is one `&&&` and one `|||` on two of them. The few first-layer pieces that do not
fit in a box are enumerated outside (`kdfs`).

Every lane is a vector that satisfies the first-layer pairs, so no lane needs masking, and a
box is sorted when `x k &&& x (k+1) = x k` for every adjacent pair of channel words.
-/

namespace Sortnet.K

open Check

/-- Number of states of a piece. -/
def radix : Piece → Nat
  | .pair _ _ => 3
  | .single _ => 2

/-- Number of lanes of a box over these pieces. -/
def width : List Piece → Nat
  | [] => 1
  | p :: ps => radix p * width ps

/-- Channel `c` of piece `p` in state `d`: a pair `(i, j)` reads `(0,0), (0,1), (1,1)` for
`d = 0, 1, 2`; a lone channel reads `d`. -/
def pbit : Piece → Nat → Nat → Bool
  | .pair i _, d, c => if c = i then d == 2 else d != 0
  | .single _, d, _ => d == 1

/-- `W` one bits. -/
def ones (W : Nat) : Nat := 2 ^ W - 1

/-- `f 0, f 1, ..., f (r-1)` side by side, each `W` bits wide. -/
def spread (W : Nat) (f : Nat → Nat) : Nat → Nat
  | 0 => 0
  | r + 1 => spread W f r ||| (f r <<< (r * W))

/-- The word of channel `c` in a box over `ps` (first piece most significant); a channel in
no piece holds `a c` in every lane. -/
def word (a : Nat → Bool) (c : Nat) : List Piece → Nat
  | [] => if a c then 1 else 0
  | p :: ps =>
    if p.chans.contains c then
      spread (width ps) (fun d => if pbit p d c then ones (width ps) else 0) (radix p)
    else
      spread (width ps) (fun _ => word a c ps) (radix p)

/-- The block of a box: words for channels `0 .. n-1`. -/
def block (n : Nat) (lps : List Piece) (a : Nat → Bool) : Array Nat :=
  ((List.range n).map fun c => word a c lps).toArray

/-- Every lane of `B` is sorted on the first `n` channels. -/
def sortedK (n : Nat) (B : Array Nat) : Bool :=
  allBelow (fun k => (B.getD k 0 &&& B.getD (k + 1) 0) == B.getD k 0) (n - 1)

/-- `a` with channel `i` set to `b`. -/
def upd (a : Nat → Bool) (i : Nat) (b : Bool) : Nat → Bool := fun k => if k = i then b else a k

/-- Enumerate the outer pieces; each leaf checks one box. -/
def kdfs (n : Nat) (R : List Comparator) (lps : List Piece) : List Piece → (Nat → Bool) → Bool
  | [], a => sortedK n (runB R (block n lps a))
  | .pair i j :: ps, a =>
      kdfs n R lps ps (upd (upd a i false) j false) &&
      kdfs n R lps ps (upd (upd a i false) j true) &&
      kdfs n R lps ps (upd (upd a i true) j true)
  | .single s :: ps, a =>
      kdfs n R lps ps (upd a s false) && kdfs n R lps ps (upd a s true)

/-- Pairs come from the first layer. -/
def pairsFrom (L1 : List Comparator) (ps : List Piece) : Bool :=
  ps.all fun p => match p with | .pair i j => L1.contains (i, j) | .single _ => true

/-- Every check the soundness proof relies on, then the boxes. -/
def kcheckWith (n : Nat) (L1 R : List Comparator) (lps ops : List Piece) : Bool :=
  Valid n (L1 ++ R) && disjointB L1 && pairsFrom L1 lps && pairsFrom L1 ops &&
  allBelow (fun c => (lps ++ ops).any (fun p => p.chans.contains c)) n &&
  kdfs n R lps ops (fun _ => false)

/-- Split the first layer (and the channels it leaves out) into box pieces, as many as fit
in `limit` lanes, and outer pieces. -/
def kplan (n limit : Nat) (L1 : List Comparator) : List Piece × List Piece :=
  let used := L1.flatMap (fun c => [c.1, c.2])
  let pieces := L1.map (fun c => Piece.pair c.1 c.2) ++
    ((List.range n).filter (fun c => !used.contains c)).map Piece.single
  go pieces 1 [] []
where
  go : List Piece → Nat → List Piece → List Piece → List Piece × List Piece
    | [], _, l, o => (l.reverse, o.reverse)
    | p :: ps, w, l, o =>
      if radix p * w ≤ limit then go ps (radix p * w) (p :: l) o else go ps w l (p :: o)

/-- Boxes of at most `3^14` lanes (a 4.8-million-bit number per channel). -/
def boxLimit : Nat := 4782969

end K

/-- Decide whether the network given by its layers sorts all inputs on `n` channels, by
kernel-friendly evaluation (`decide +kernel`). -/
def kcheck (n : Nat) (layers : List (List Comparator)) : Bool :=
  match layers with
  | [] => decide (n ≤ 1)
  | L1 :: rest =>
    let (lps, ops) := K.kplan n K.boxLimit L1
    K.kcheckWith n L1 rest.flatten lps ops

/-- `kcheck` for a flat comparator list (first layer: the longest disjoint prefix). -/
def kcheckFlat (n : Nat) (net : List Comparator) : Bool :=
  let k := Check.layerPrefix net
  kcheck n [net.take k, net.drop k]

namespace K

open Check

/-- The assignments `kdfs` visits, in order. -/
def kleaves : List Piece → (Nat → Bool) → List (Nat → Bool)
  | [], a => [a]
  | .pair i j :: ps, a =>
      kleaves ps (upd (upd a i false) j false) ++ kleaves ps (upd (upd a i false) j true) ++
      kleaves ps (upd (upd a i true) j true)
  | .single s :: ps, a => kleaves ps (upd a s false) ++ kleaves ps (upd a s true)

/-- `kcheck` without its boxes, so that each box can be its own declaration (the kernel frees
a declaration's caches when it is done with it). -/
def kprelim (n : Nat) (layers : List (List Comparator)) : Bool :=
  match layers with
  | [] => false
  | L1 :: rest =>
    let (lps, ops) := kplan n boxLimit L1
    Valid n (L1 ++ rest.flatten) && disjointB L1 && pairsFrom L1 lps && pairsFrom L1 ops &&
    allBelow (fun c => (lps ++ ops).any (fun p => p.chans.contains c)) n

/-- The boxes of `kcheck`. -/
def kboxes (n : Nat) (layers : List (List Comparator)) : List (Nat → Bool) :=
  match layers with
  | [] => []
  | L1 :: _ => kleaves (kplan n boxLimit L1).2 (fun _ => false)

/-- One box of `kcheck`. -/
def kbox (n : Nat) (layers : List (List Comparator)) (a : Nat → Bool) : Bool :=
  match layers with
  | [] => true
  | L1 :: rest => sortedK n (runB rest.flatten (block n (kplan n boxLimit L1).1 a))

end K

/-- A flat comparator list as two layers: its longest disjoint prefix, then the rest. -/
def flatLayers (net : List Comparator) : List (List Comparator) :=
  [net.take (Check.layerPrefix net), net.drop (Check.layerPrefix net)]

end Sortnet
