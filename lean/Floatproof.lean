import Floatproof.Cert

/-!
# Floatproof

zmij 1.0.23 (the float-to-string kernel behind serde_json 1.0.157) prints the shortest
decimal that round-trips, and the correctly rounded one among those, for every positive finite
`f64` and `f32`. Stated over bit patterns, against the rational specification of
`Floatproof.Spec`, about the transcription in `Floatproof.Model`.

* `Floatproof.Spec`: what shortest and correctly rounded mean, in `Rat` (no zmij in sight).
* `Floatproof.Model`: zmij's `to_decimal` transcribed onto `Nat`.
* `Floatproof.Checker`, `Floatproof.Irregular`: `Bool` checkers for a binade's significands
  and for single values; `Floatproof.Sound`, `Floatproof.Regular`, `Floatproof.Bridge`,
  `Floatproof.Product` prove what `true` means.
* `Floatproof.Cert`: the checkers run on every binade and every power of two, in the kernel
  (`decide +kernel`, no compiled code trusted).

What is not proved: that `Floatproof.Model` is zmij. The transcription is tested against the
real crate (`crates/floatproof/PROOF.md` §1), not derived from its source.
-/

namespace Floatproof

/-- **zmij 1.0.23, `f64`.** For every positive finite `f64` bit pattern, the decimal zmij
    prints (`interpret`: digits and exponent, trailing zeros stripped) is the shortest one that
    rounds back to the same value, and among the decimals of that length that do, the one
    nearest to the value (ties to an even last digit). -/
theorem zmij_f64_correct (bits : Nat) (h0 : 0 < bits) (hfin : bits < 0x7ff0000000000000) :
    Shortest (decode .f64 bits).1 (decode .f64 bits).2.1 (decode .f64 bits).2.2
        (interpret (toDecimalBits .f64 bits)).1 (interpret (toDecimalBits .f64 bits)).2 ∧
      CorrectlyRounded (decode .f64 bits).1 (decode .f64 bits).2.1 (decode .f64 bits).2.2
        (interpret (toDecimalBits .f64 bits)).1 (interpret (toDecimalBits .f64 bits)).2 :=
  toDecimalBits_correct .f64 hitsF64
    (fun tag h => f64_sections tag (Nat.zero_le _) (by simp only [Width.maxRawExp] at h; omega))
    (fun raw h1 h2 => f64_powers raw h1 (by simp only [Width.maxRawExp] at h2; omega))
    bits h0 (by simp only [Width.maxRawExp, Width.sigBits]; omega)

/-- **zmij 1.0.23, `f32`.** The same for every positive finite `f32` bit pattern. -/
theorem zmij_f32_correct (bits : Nat) (h0 : 0 < bits) (hfin : bits < 0x7f800000) :
    Shortest (decode .f32 bits).1 (decode .f32 bits).2.1 (decode .f32 bits).2.2
        (interpret (toDecimalBits .f32 bits)).1 (interpret (toDecimalBits .f32 bits)).2 ∧
      CorrectlyRounded (decode .f32 bits).1 (decode .f32 bits).2.1 (decode .f32 bits).2.2
        (interpret (toDecimalBits .f32 bits)).1 (interpret (toDecimalBits .f32 bits)).2 :=
  toDecimalBits_correct .f32 hitsF32
    (fun tag h => f32_sections tag (Nat.zero_le _) (by simp only [Width.maxRawExp] at h; omega))
    (fun raw h1 h2 => f32_powers raw h1 (by simp only [Width.maxRawExp] at h2; omega))
    bits h0 (by simp only [Width.maxRawExp, Width.sigBits]; omega)

/-- info: 'Floatproof.zmij_f64_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms zmij_f64_correct

/-- info: 'Floatproof.zmij_f32_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms zmij_f32_correct

end Floatproof
