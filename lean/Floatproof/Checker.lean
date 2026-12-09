import Floatproof.Sum
import Floatproof.Hits

/-!
# The per-binade checker

`checkBinade r lo hi hits` is a `Bool` computation that settles every significand
`sig ∈ [lo, hi]` of one binade of zmij's regular path at once (`Floatproof.Sound` proves
what `true` means). It re-derives `crates/floatproof/PROOF.md` §4 with one change: the error
of zmij's truncated product is used exactly rather than bounded by one unit.

Fix the binade. `2^e / 10^(k+1) = N / D` in lowest terms; a significand `sig` has
`sig·N = n·D + y`, so its value is `(n + y/D) · 10^(k+1)`. zmij computes
`Q = ⌊sig·M / 2^S⌋` and reads `integral = ⌊Q / 2^F⌋`, `fractional = Q mod 2^F`. With
`K = N·2^(F+S) − M·D` (the truncation error of the power of ten, scaled),

    v := Q − n·2^F = ⌊(y·2^(F+S) − sig·K) / (D·2^S)⌋,

so `v` is pinned by the residue `y` and the significand's position in the binade.

* The specification (`specOut`) is a threshold function of `y` and the parity; zmij's decision
  (`modelOut`) is a threshold function of `v` and the parity.
* The residues `0 ≤ y < D` are cut into tiles: windows around every threshold of either side
  (three fraction units wide) and the gaps between them.
* A gap `[yA, yB]` is settled by four evaluations per parity: both sides take the same value
  at both ends of the gap, and both are monotone, so they are constant across it.
* A window with at most 64 residues is settled residue by residue, for every `v` its
  significands can produce, if that works.
* Any other window lists the significands whose residue falls in it (`hits`); `floor_sum`
  proves the list complete, and each listed significand is run exactly.

The cuts only steer the tiling: a wrong cut makes a check fail, never pass.
-/

namespace Floatproof

/-- The constants of one binade, in the form the argument uses. -/
structure Params where
  /-- Fraction bits of zmij's fixed-point product. -/
  F : Nat
  /-- `Q = ⌊sig · M / 2^S⌋`. -/
  S : Nat
  M : Nat
  /-- `half_ulp` without the parity term. -/
  h0 : Nat
  bias : Nat
  special : Nat
  /-- `2^e / 10^(k+1) = N / D`. -/
  N : Nat
  D : Nat

/-- `2^e / 10^(k+1)` as `(N, D)`: the powers of 2 and 5 on whichever side they belong. -/
def ratioND (e k : Int) : Nat × Nat :=
  let a2 := e - (k + 1)
  let a5 := -(k + 1)
  (2 ^ a2.toNat * 5 ^ a5.toNat, 2 ^ (-a2).toNat * 5 ^ (-a5).toNat)

def Regular.S (r : Regular) : Nat :=
  match r.width with
  | .f64 => 70
  | .f32 => 64

def Regular.M (r : Regular) : Nat :=
  match r.width with
  | .f64 => r.pow10 <<< r.shift
  | .f32 => (r.pow10Hi + 1) <<< r.shift

def Regular.params (r : Regular) : Params :=
  { F := r.width.fracBits, S := r.S, M := r.M, h0 := r.halfUlpBase,
    bias := r.width.digitBias, special := r.width.specialFraction,
    N := (ratioND r.binExp r.decExp).1, D := (ratioND r.binExp r.decExp).2 }

/-- An outcome, as the decimal significand on the grid `10^k` minus `10·n`: a coarse result
    (`fine = false`) is `10·(n + c)`, a fine one `10·n + t`. -/
structure Out where
  fine : Bool
  off : Int

def Out.eqb (a b : Out) : Bool := a.fine == b.fine && a.off == b.off

/-- A fine outcome has its digit in `1..9` (zmij never writes a trailing zero). -/
def Out.ok (a : Out) : Bool := !a.fine || (decide (1 ≤ a.off) && decide (a.off ≤ 9))

/-- zmij's three decisions at fraction `fr`, in closed form: `(round_up, round_down, digit)`.
    (`Floatproof.Sound` shows the transcription computes exactly this.) -/
def Params.decide (P : Params) (fr : Nat) (even : Bool) : Bool × Bool × Nat :=
  let h := P.h0 + (if even then 1 else 0)
  (Nat.ble (2 ^ P.F) (fr + h), Nat.blt fr h,
    if fr = P.special then 2 else (fr * 10 + P.bias) >>> P.F)

/-- zmij's outcome when `Q = n·2^F + v`. -/
def Params.modelOut (P : Params) (v : Int) (even : Bool) : Out :=
  let w := v / (2 ^ P.F : Nat)
  let fr := (v % (2 ^ P.F : Nat)).toNat
  match P.decide fr even with
  | (ru, rd, dg) =>
    if ru || rd then ⟨false, 10 * (w + if ru then 1 else 0)⟩ else ⟨true, 10 * w + dg⟩

/-- The specification's outcome at residue `y` (PROOF.md §2): the lower coarse candidate if it
    round-trips, else the upper one, else the nearest digit of `10·y/D`, ties to even. -/
def specOut (N D y : Nat) (even : Bool) : Out :=
  let lower := Nat.blt (2 * y) N || (Nat.beq (2 * y) N && even)
  let upper := Nat.blt (2 * (D - y)) N || (Nat.beq (2 * (D - y)) N && even)
  if lower then ⟨false, 0⟩
  else if upper then ⟨false, 10⟩
  else
    let q := 10 * y / D
    let r := 10 * y % D
    ⟨true, (q + (if Nat.blt D (2 * r) || (Nat.beq (2 * r) D && q % 2 == 1) then 1 else 0) : Nat)⟩

/-- `K = N·2^(F+S) − M·D`. -/
def Params.K (P : Params) : Int := (P.N * 2 ^ (P.F + P.S) : Nat) - (P.M * P.D : Nat)

/-- Smallest `v` a significand with residue `y` can produce, given `sig·K ≤ kmax`. -/
def Params.vLo (P : Params) (kmax : Int) (y : Nat) : Int :=
  ((y * 2 ^ (P.F + P.S) : Nat) - kmax) / (P.D * 2 ^ P.S : Nat)

/-- Largest `v`, given `kmin ≤ sig·K`. -/
def Params.vHi (P : Params) (kmin : Int) (y : Nat) : Int :=
  ((y * 2 ^ (P.F + P.S) : Nat) - kmin) / (P.D * 2 ^ P.S : Nat)

/-- Compiled counterpart of `allNat` (for `#eval` only; proofs see `allNat`). -/
def allNatImpl (f : Nat → Bool) (a n : Nat) : Bool := (List.range n).all fun i => f (a + i)

/-- `f a ∧ f (a+1) ∧ … ∧ f (a+n-1)`. -/
@[implemented_by allNatImpl]
def allNat (f : Nat → Bool) (a n : Nat) : Bool :=
  Nat.rec (motive := fun _ => Nat → Bool) (fun _ => true) (fun _ ih a => f a && ih (a + 1)) n a

/-- `f a ∧ … ∧ f b` over integers. -/
def allInt (f : Int → Bool) (a b : Int) : Bool :=
  allNat (fun i => f (a + i)) 0 (b + 1 - a).toNat

/-- A gap of residues `[yA, yB]`: both sides agree at its ends and are constant across it. -/
def Params.gapOK (P : Params) (kmin kmax : Int) (yA yB : Nat) : Bool :=
  let va := P.vLo kmax yA
  let vb := P.vHi kmin yB
  va / (2 ^ P.F : Nat) == vb / (2 ^ P.F : Nat) &&
  [false, true].all fun even =>
    let m := P.modelOut va even
    m.eqb (P.modelOut vb even) && m.eqb (specOut P.N P.D yA even) &&
      m.eqb (specOut P.N P.D yB even) && m.ok

/-- A window settled residue by residue. -/
def Params.residuesOK (P : Params) (kmin kmax : Int) (ylo yhi : Nat) : Bool :=
  allNat (fun y => [false, true].all fun even =>
      let s := specOut P.N P.D y even
      s.ok && allInt (fun v => (P.modelOut v even).eqb s) (P.vLo kmax y) (P.vHi kmin y))
    ylo (yhi + 1 - ylo)

/-- zmij's `Q` and the exact split `sig·N = n·D + y`, for one significand, compared directly. -/
def Params.sigOK (P : Params) (sig : Nat) : Bool :=
  let q := (sig * P.M) >>> P.S
  let n := sig * P.N / P.D
  let y := sig * P.N % P.D
  let even := sig % 2 == 0
  let s := specOut P.N P.D y even
  s.ok && (P.modelOut ((q : Int) - (n * 2 ^ P.F : Nat)) even).eqb s

/-- A window settled by listing its significands: they are in range, in the window, and as
    many as `floor_sum` counts. -/
def Params.sigsOK (P : Params) (lo hi : Nat) (hits : List Nat) (ylo yhi : Nat) : Bool :=
  let hw := hits.filter (inWindow P.N P.D ylo yhi)
  Nat.blt yhi P.D && floorSum P.D (hi + 1 - lo) P.D P.N (P.N * lo + P.D - ylo) ==
      floorSum P.D (hi + 1 - lo) P.D P.N (P.N * lo + P.D - (yhi + 1)) + hw.length &&
    hw.all fun s => Nat.ble lo s && Nat.ble s hi && P.sigOK s

/-- Most residues a window may have to be settled residue by residue. -/
def residueLimit : Nat := 64

def Params.windowOK (P : Params) (lo hi : Nat) (hits : List Nat) (kmin kmax : Int)
    (ylo yhi : Nat) : Bool :=
  (Nat.ble (yhi + 1 - ylo) residueLimit && P.residuesOK kmin kmax ylo yhi) ||
    P.sigsOK lo hi hits ylo yhi

/-- Walk the residues from `cur` upwards through the windows (sorted by start). -/
def Params.walk (P : Params) (lo hi : Nat) (hits : List Nat) (kmin kmax : Int) :
    Nat → List (Nat × Nat) → Bool
  | cur, [] => Nat.ble P.D cur || P.gapOK kmin kmax cur (P.D - 1)
  | cur, (a, b) :: ws =>
    (Nat.ble a cur || P.gapOK kmin kmax cur (a - 1)) &&
    (Nat.blt b (max a cur) || P.windowOK lo hi hits kmin kmax (max a cur) b) &&
    P.walk lo hi hits kmin kmax (max cur (b + 1)) ws

/-! ### Where the windows go -/

/-- The thresholds of both sides, in units of `2^-F` of the fraction, as `(num, den)`. zmij's
    sit half a unit below the first `fractional` on their far side; the specification's are
    `δ = N·2^F/(2D)` and `2^F − δ` (the coarse candidates) and the digit midpoints. -/
def Params.cuts (P : Params) : List (Nat × Nat) :=
  let two := 2 ^ P.F
  let half (t : Nat) : Nat × Nat := (2 * t - 1, 2)
  [half P.h0, half (two - P.h0), half (P.h0 + 1), half (two - (P.h0 + 1)),
    half P.special, (2 * P.special + 1, 2),
    (P.N * two, 2 * P.D), (2 * P.D * two - P.N * two, 2 * P.D), (0, 1), (two, 1)] ++
  (List.range 10).map (fun j => half (((j + 1) * two - P.bias + 9) / 10)) ++
  (List.range 10).map (fun j => ((2 * j + 1) * two, 20))

/-- The residues within 3 fraction units of a cut: `[⌈(c−3)·D/2^F⌉, ⌊(c+3)·D/2^F⌋]`, clipped
    to `[0, D)` (possibly empty, which still separates the gaps on either side). -/
def Params.window (P : Params) (c : Nat × Nat) : Nat × Nat :=
  let den := c.2 * 2 ^ P.F
  ((((c.1 - 3 * c.2) * P.D) + den - 1) / den, min ((c.1 + 3 * c.2) * P.D / den) (P.D - 1))

def insertByStart (w : Nat × Nat) : List (Nat × Nat) → List (Nat × Nat)
  | [] => [w]
  | x :: xs => if w.1 ≤ x.1 then w :: x :: xs else x :: insertByStart w xs

/-- Merge overlapping windows (sorted by start) into the current one. -/
def mergeInto : Nat × Nat → List (Nat × Nat) → List (Nat × Nat)
  | cur, [] => [cur]
  | (a, b), (c, d) :: ws => if c ≤ b then mergeInto (a, max b d) ws else (a, b) :: mergeInto (c, d) ws

def mergeWindows : List (Nat × Nat) → List (Nat × Nat)
  | [] => []
  | w :: ws => mergeInto w ws

def Params.windows (P : Params) : List (Nat × Nat) :=
  mergeWindows ((P.cuts.map P.window).foldr insertByStart [])

/-! ### One binade -/

/-- What the Rust code would assert or overflow on, checked: the `as u8` cast of the shift,
    the `u32` subtraction in `half_ulp`, `sig << shift` within 64 bits, the 128-bit table
    entry, and the `pow10_hi + 1` of f32. -/
def Regular.rangesOK (r : Regular) (hi : Nat) : Bool :=
  Decidable.decide (0 ≤ r.t) && Decidable.decide (r.t ≤ 255) && Nat.blt r.pow10 (2 ^ 128) &&
  Nat.blt (hi <<< r.shift) (2 ^ 64) &&
  match r.width with
  | .f64 => Nat.ble r.shift 7
  | .f32 => Nat.ble r.shift 65 && Nat.blt (r.pow10Hi + 1) (2 ^ 64)

/-- The conditions of the argument besides the tiles: `10^k ≤ 2^e < 10^(k+1)`, the one
    binade where `10^k = 2^e`, `half_ulp` below `2^F`, and zmij's digit staying monotone
    across the special fraction. -/
def Params.shapeOK (P : Params) : Bool :=
  Nat.ble P.D (10 * P.N) && Nat.blt P.N P.D &&
  (Nat.blt P.D (10 * P.N) || (P.N == 1 && P.D == 10)) &&
  Nat.blt (P.h0 + 1) (2 ^ P.F) && Nat.blt 0 P.special && Nat.blt (P.special + 1) (2 ^ P.F) &&
  Nat.ble (((P.special - 1) * 10 + P.bias) >>> P.F) 2 &&
  Nat.ble 2 (((P.special + 1) * 10 + P.bias) >>> P.F)

/-- Every significand in `[lo, hi]` of the binade `r` is settled. `hits` lists the significands
    of the wide windows (any superset in increasing order will do). -/
def checkBinade (r : Regular) (lo hi : Nat) (hits : List Nat) : Bool :=
  let P := r.params
  let kmin := min ((lo : Int) * P.K) ((hi : Int) * P.K)
  let kmax := max ((lo : Int) * P.K) ((hi : Int) * P.K)
  r.rangesOK hi && P.shapeOK && Nat.ble 1 lo && Nat.ble lo hi && sortedLt hits &&
    P.walk lo hi hits kmin kmax 0 P.windows

end Floatproof

namespace Floatproof

/-- The hits of one section, from a generated table (`Floatproof.Hits`). -/
def lookupHits (table : List (Nat × List Nat)) (tag : Nat) : List Nat :=
  match table.find? (fun p => p.1 == tag) with
  | some p => p.2
  | none => []

/-- Section `tag` of a width: `0` is the subnormals (regular path at raw exponent 1,
    significands `[1, 2^sb)`), `r ≥ 1` the normal binade of raw exponent `r` without its
    power of two (significands `(2^sb, 2^(sb+1))`). -/
def checkSection (w : Width) (table : List (Nat × List Nat)) (tag : Nat) : Bool :=
  let sb := w.sigBits
  if tag = 0 then checkBinade (Regular.new w 1) 1 (2 ^ sb - 1) (lookupHits table 0)
  else checkBinade (Regular.new w tag) (2 ^ sb + 1) (2 ^ (sb + 1) - 1) (lookupHits table tag)

end Floatproof
