/-!
# The zmij 1.0.23 model

A line-by-line transcription of `crates/floatproof/src/zmij.rs`, which is itself a
transcription of zmij 1.0.23's `to_decimal` (src/lib.rs lines 1369-1503, the kernel behind
serde_json 1.0.157's float output), with the default build configuration: uncompressed
power-of-ten table, `EXTRA_SHIFT = 6`, `biased_half = 2^63 + 6`.

Rust's fixed-width integers become `Nat`. Where Rust wraps (`wrapping_add`, `<<` on a `u64`
dropping high bits, `as u64` truncations) the transcription reduces `% 2^64` explicitly; where
Rust would panic on overflow or on a failed `assert!`, the checker (`Floatproof.Checker`)
verifies the operands are in range for every exponent, so the `Nat` operations agree with the
Rust ones on every input the theorems quantify over.

How the transcription is tied to the real crate is stated in `crates/floatproof/PROOF.md` §1:
the real zmij 1.0.23 agrees with `zmij.rs` on all 2^32 f32 bit patterns and on the f64 values
the certificate names plus 1,000,000 random ones. That link is tested, not proved.
-/

namespace Floatproof

/-- Which of zmij's two paths a value takes. -/
inductive Width where
  | f64
  | f32
  deriving DecidableEq, Repr

namespace Width

/-- Bits of `fractional` (64 for f64, 34 for f32). -/
def fracBits : Width → Nat
  | f64 => 64
  | f32 => 34

/-- zmij's `EXP_OFFSET`: exponent bias plus fraction bits. -/
def expOffset : Width → Nat
  | f64 => 1075
  | f32 => 150

/-- Stored significand bits. -/
def sigBits : Width → Nat
  | f64 => 52
  | f32 => 23

/-- Largest raw exponent of a finite value. -/
def maxRawExp : Width → Nat
  | f64 => 2046
  | f32 => 254

/-- The rounding bias of the derived digit: `biased_half` for f64, `1 << 33` for f32. -/
def digitBias : Width → Nat
  | f64 => 2 ^ 63 + 6
  | f32 => 2 ^ 33

/-- The `fractional` zmij maps to digit 2 ("round 2.5 to 2"). -/
def specialFraction : Width → Nat
  | f64 => 2 ^ 62
  | f32 => 2 ^ 32

/-- Mask of the raw exponent field. -/
def expMask : Width → Nat
  | f64 => 0x7ff
  | f32 => 0xff

end Width

/-- `compute_dec_exp`: `floor(log10(2^e))` if regular, `floor(log10(3/4 * 2^e))` otherwise.
    (`>>` on an `i32` is an arithmetic shift, which `Int.shiftRight` is.) -/
def computeDecExp (binExp : Int) (regular : Bool) : Int :=
  (binExp * 315653 - (if regular then 0 else 131072)) >>> 20

/-- `compute_exp_shift(bin_exp, dec_exp)` before the `as u8`. -/
def computeExpShift (binExp decExp : Int) : Int :=
  binExp + ((-decExp * 217707) >>> 16) + 1

/-- The 128-bit significand of `10^i` rounded down, normalised to `[2^127, 2^128)`: zmij's
    `pow10_significands.get_unchecked(-dec_exp - 1)` with `i = -dec_exp - 1`. -/
def pow10Significand (i : Int) : Nat :=
  if 0 ≤ i then
    let p := 10 ^ i.toNat
    let l := Nat.log2 p
    if l ≤ 127 then p <<< (127 - l) else p >>> (l - 127)
  else
    let p := 10 ^ (-i).toNat
    2 ^ (127 + (Nat.log2 p + 1)) / p

/-- `ToDecimalResult`: the value is `sig * 10^(exp+1)`, or `(10*sig + last_digit) * 10^exp`. -/
structure Raw where
  sig : Nat
  exp : Int
  lastDigit : Nat
  hasLastDigit : Bool
  deriving DecidableEq, Repr

/-- zmij's `umul192_hi128(x_hi, x_lo, y)`: the top 128 bits of the 192-bit product
    `(x_hi·2^64 + x_lo) · y`, as `(high 64 bits, low 64 bits)`. -/
def umul192Hi128 (xHi xLo y : Nat) : Nat × Nat :=
  let p := xHi * y
  let lo := (p % 2 ^ 64 + ((xLo * y) >>> 64)) % 2 ^ 64
  ((p >>> 64) + (if lo < p % 2 ^ 64 then 1 else 0), lo)

/-- The per-exponent constants of the regular path. -/
structure Regular where
  width : Width
  /-- The value is `sig * 2^binExp`. -/
  binExp : Int
  /-- The integral part counts units of `10^(decExp + 1)`. -/
  decExp : Int
  /-- `t = compute_exp_shift(bin_exp, dec_exp + 1) + 6`, before any cast. -/
  t : Int
  /-- The table entry `10^(-decExp - 1)` (f32 uses only its high half). -/
  pow10 : Nat

namespace Regular

/-- `Regular::new`. -/
def new (w : Width) (raw : Nat) : Regular :=
  let binExp : Int := (raw : Int) - (w.expOffset : Int)
  let decExp := computeDecExp binExp true
  { width := w, binExp, decExp, t := computeExpShift binExp (decExp + 1) + 6,
    pow10 := pow10Significand (-decExp - 1) }

/-- `shift` after all adjustments (f64: the table value; f32: table value + 28). -/
def shift (r : Regular) : Nat :=
  match r.width with
  | .f64 => r.t.toNat
  | .f32 => (r.t + 28).toNat

def pow10Hi (r : Regular) : Nat := r.pow10 >>> 64

/-- `half_ulp` without the `even` term. -/
def halfUlpBase (r : Regular) : Nat :=
  match r.width with
  | .f64 => r.pow10Hi >>> (6 + 1 - r.shift)
  | .f32 => r.pow10Hi >>> (65 - r.shift)

/-- The product as zmij reads it: `(integral, fractional)` before rounding. For f64 this is
    zmij's `umul192_hi128` followed by the split at bit 6. -/
def product (r : Regular) (sig : Nat) : Nat × Nat :=
  match r.width with
  | .f64 =>
    let y := (sig <<< r.shift) % 2 ^ 64
    let (phi, lo2) := umul192Hi128 (r.pow10 >>> 64) (r.pow10 % 2 ^ 64) y
    (phi >>> 6, ((phi <<< 58) % 2 ^ 64) ||| (lo2 >>> 6))
  | .f32 =>
    let y := (sig <<< r.shift) % 2 ^ 64
    let p := ((r.pow10Hi + 1) * y) >>> 64
    (p >>> 34, p &&& (2 ^ 34 - 1))

/-- The three decisions zmij takes from `fractional` and the parity of the significand:
    `(round_up, round_down, digit)`. -/
def decide (r : Regular) (fractional : Nat) (even : Bool) : Bool × Bool × Nat :=
  let h := r.halfUlpBase + (if even then 1 else 0)
  let roundUp := match r.width with
    | .f64 => (fractional + h) % 2 ^ 64 < fractional
    | .f32 => (fractional + h) >>> 34 != 0
  let roundDown := Nat.blt fractional h
  let digit :=
    if fractional = r.width.specialFraction then 2
    else (fractional * 10 + r.width.digitBias) >>> r.width.fracBits
  (roundUp, roundDown, digit)

/-- The regular-path result for one significand. -/
def toDecimal (r : Regular) (sig : Nat) : Raw :=
  let (integral, fractional) := r.product sig
  let (roundUp, roundDown, digit) := r.decide fractional (sig % 2 == 0)
  { sig := integral + (if roundUp then 1 else 0), exp := r.decExp, lastDigit := digit,
    hasLastDigit := !(roundUp || roundDown) }

end Regular

/-- The irregular path (a power of two above the smallest normal binade, and also zmij's
    raw exponent 1 with zero fraction). -/
def irregular (w : Width) (raw : Nat) : Raw :=
  let binExp : Int := (raw : Int) - (w.expOffset : Int)
  let binSig := 2 ^ w.sigBits
  let decExp := computeDecExp binExp false
  let shift := (computeExpShift binExp (decExp + 1) + 6).toNat
  let pow10 := pow10Significand (-decExp - 1)
  let y := (binSig <<< shift) % 2 ^ 64
  let hi := pow10 >>> 64
  let (phi, lo2) := umul192Hi128 hi (pow10 % 2 ^ 64) y
  let integral := phi >>> 6
  let fractional := ((phi <<< 58) % 2 ^ 64) ||| (lo2 >>> 6)
  let halfUlp := hi >>> (6 + 1 - shift)
  let roundUp := Nat.blt (2 ^ 64 - 1 - fractional) halfUlp
  let roundDown := Nat.blt fractional (halfUlp >>> 1)
  let digit := (fractional * 10 + 2 ^ 63 - 1) >>> 64
  let loD := ((((fractional + 2 ^ 64 - (halfUlp >>> 1)) % 2 ^ 64) * 10 + (2 ^ 64 - 1)) >>> 64)
  { sig := integral + (if roundUp then 1 else 0), exp := decExp,
    lastDigit := if digit < loD then loD else digit,
    hasLastDigit := !(roundUp || roundDown) }

/-- zmij's `to_decimal` result for a positive finite bit pattern, as zmij's `write` calls it:
    subnormals go through the regular path at raw exponent 1, a zero fraction above that
    through the irregular path. -/
def toDecimalBits (w : Width) (bits : Nat) : Raw :=
  let sb := w.sigBits
  let sig := bits &&& (2 ^ sb - 1)
  let raw := (bits >>> sb) &&& w.expMask
  if raw = 0 then (Regular.new w 1).toDecimal sig
  else if sig = 0 then irregular w raw
  else (Regular.new w raw).toDecimal (sig ||| 2 ^ sb)

/-- Strip trailing zeros (at most `fuel` of them). -/
def stripZeros : (fuel : Nat) → Nat → Int → Nat × Int
  | 0, d, k => (d, k)
  | fuel + 1, d, k => if d ≠ 0 ∧ d % 10 = 0 then stripZeros fuel (d / 10) (k + 1) else (d, k)

/-- What a `Raw` denotes, as zmij's writer prints it: `digits * 10^exp` without trailing
    zeros. -/
def interpret (r : Raw) : Nat × Int :=
  if r.hasLastDigit then stripZeros 64 (r.sig * 10 + r.lastDigit) r.exp
  else stripZeros 64 r.sig (r.exp + 1)

end Floatproof
