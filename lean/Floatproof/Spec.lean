import Floatproof.Model
/-!
# What a shortest round-trip decimal is

The specification the theorems in `Floatproof.lean` are about, in exact rational arithmetic
(core `Rat`). Nothing here mentions zmij.

A positive binary value `c · 2^q` owns a rounding interval: every rational in it parses back
to `c · 2^q` under round-to-nearest, ties-to-even. Its ends are half an ulp (`2^q / 2`) above
and below, except at the bottom of a binade above the smallest normal, where the next value
down is only half as far away and the lower end is a quarter ulp below (`narrow`). The ends
belong to the interval exactly when `c` is even (a tie rounds to the even significand).

A decimal `d · 10^k` is the *shortest* representation when it lies in the interval and no
multiple of `10^(k+1)` does (the decimal grids are nested, so then no coarser grid has a
member either; and `d` cannot end in a zero, or `d/10 · 10^(k+1)` would be a member). It is
*correctly rounded* when no point of its own grid `10^k` inside the interval is closer to the
value, and an equally close one exists only if `d` is even.

This is the specification of Ryu, Schubfach and zmij; `Shortest` and `CorrectlyRounded` are
modelled on the predicates of the same names in the C++ zmij Lean proof (vitaut/zmij), extended
here by the `narrow` interval of powers of two. Outside powers of two the interval is at least one
grid step wide, so the nearest grid point always lies in it and the restriction to points of
the interval changes nothing; at a power of two the nearest grid point can fall below the
narrow interval, and then the nearest one inside it is the correct answer.
-/

namespace Floatproof

/-- `2^e` for an integer exponent. -/
def pow2 (e : Int) : Rat :=
  if 0 ≤ e then ((2 ^ e.toNat : Nat) : Rat) else 1 / ((2 ^ (-e).toNat : Nat) : Rat)

/-- `10^e` for an integer exponent. -/
def pow10 (e : Int) : Rat :=
  if 0 ≤ e then ((10 ^ e.toNat : Nat) : Rat) else 1 / ((10 ^ (-e).toNat : Nat) : Rat)

/-- The exact value `c · 2^q`. -/
def value (c : Nat) (q : Int) : Rat := (c : Rat) * pow2 q

/-- `r` rounds to `c · 2^q` under round-to-nearest, ties-to-even. -/
def Roundtrips (c : Nat) (q : Int) (narrow : Bool) (r : Rat) : Prop :=
  let lo := value c q - (if narrow then pow2 q / 4 else pow2 q / 2)
  let hi := value c q + pow2 q / 2
  if c % 2 = 0 then lo ≤ r ∧ r ≤ hi else lo < r ∧ r < hi

/-- `d · 10^k` round-trips and no multiple of `10^(k+1)` does. -/
def Shortest (c : Nat) (q : Int) (narrow : Bool) (d : Nat) (k : Int) : Prop :=
  Roundtrips c q narrow ((d : Rat) * pow10 k) ∧
    ∀ d' : Nat, ¬ Roundtrips c q narrow ((d' : Rat) * pow10 (k + 1))

/-- No point of the grid `10^k` that round-trips is closer to `c · 2^q` than `d · 10^k`, and an
    equally close one exists only if `d` is even. -/
def CorrectlyRounded (c : Nat) (q : Int) (narrow : Bool) (d : Nat) (k : Int) : Prop :=
  ∀ d' : Nat, Roundtrips c q narrow ((d' : Rat) * pow10 k) →
    Rat.abs ((d : Rat) * pow10 k - value c q) ≤ Rat.abs ((d' : Rat) * pow10 k - value c q) ∧
    (Rat.abs ((d : Rat) * pow10 k - value c q) = Rat.abs ((d' : Rat) * pow10 k - value c q) →
      d' = d ∨ d % 2 = 0)

/-- The binary value a bit pattern denotes: significand, exponent, and whether the interval
    below is narrow (a power of two above the smallest normal). -/
def decode (w : Width) (bits : Nat) : Nat × Int × Bool :=
  let mant := bits % 2 ^ w.sigBits
  let raw := bits / 2 ^ w.sigBits
  if raw = 0 then (mant, 1 - (w.expOffset : Int), false)
  else (mant + 2 ^ w.sigBits, (raw : Int) - (w.expOffset : Int), mant = 0 && 1 < raw)

end Floatproof
