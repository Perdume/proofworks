import Floatproof.Sound

/-!
# The transcription computes `⌊sig · M / 2^S⌋`

zmij's 192-bit product (f64) and 128-bit product (f32), its carry-out test for `round_up` and
its 64-bit wrap-around arithmetic, as transcribed in `Floatproof.Model`, compute exactly the
closed form the checker reasons about: `integral = ⌊Q / 2^F⌋`, `fractional = Q mod 2^F` with
`Q = ⌊sig · M / 2^S⌋`, and the decisions of `Params.decide`.
-/

namespace Floatproof

theorem shl_mod64 (phi : Nat) : (phi <<< 58) % 2 ^ 64 = (phi % 64) <<< 58 := by
  simp only [Nat.shiftLeft_eq]; omega

/-- `umul192_hi128` is the top 128 bits of the product. -/
theorem umul192Hi128_eq (pow10 y : Nat) (hy : y < 2 ^ 64) :
    (umul192Hi128 (pow10 >>> 64) (pow10 % 2 ^ 64) y).1 * 2 ^ 64 +
      (umul192Hi128 (pow10 >>> 64) (pow10 % 2 ^ 64) y).2 = pow10 * y / 2 ^ 64 ∧
    (umul192Hi128 (pow10 >>> 64) (pow10 % 2 ^ 64) y).2 < 2 ^ 64 := by
  have hlo : pow10 % 2 ^ 64 < 2 ^ 64 := Nat.mod_lt _ (by decide)
  have hly : pow10 % 2 ^ 64 * y < 2 ^ 64 * 2 ^ 64 := Nat.mul_lt_mul'' hlo hy
  have hl : pow10 % 2 ^ 64 * y / 2 ^ 64 < 2 ^ 64 := Nat.div_lt_of_lt_mul hly
  have e : pow10 * y = (pow10 % 2 ^ 64 * y) + 2 ^ 64 * (pow10 / 2 ^ 64 * y) := by
    have := Nat.div_add_mod pow10 (2 ^ 64); grind
  rw [e, Nat.add_mul_div_left _ _ (by decide)]
  simp only [umul192Hi128, Nat.shiftRight_eq_div_pow]
  refine ⟨?_, Nat.mod_lt _ (by decide)⟩
  split <;> omega

/-- zmij's f64 split of the 128 bits at bit 6: `integral` and the 64-bit `fractional`. -/
theorem split_f64 (phi lo2 : Nat) (hlo2 : lo2 < 2 ^ 64) :
    (phi >>> 6, ((phi <<< 58) % 2 ^ 64) ||| (lo2 >>> 6)) =
      ((phi * 2 ^ 64 + lo2) / 2 ^ 6 / 2 ^ 64, (phi * 2 ^ 64 + lo2) / 2 ^ 6 % 2 ^ 64) := by
  rw [shl_mod64, ← Nat.shiftLeft_add_eq_or_of_lt (by rw [Nat.shiftRight_eq_div_pow]; omega)]
  simp only [Nat.shiftRight_eq_div_pow, Nat.shiftLeft_eq, Prod.mk.injEq]
  constructor <;> omega

theorem Regular.product_eq (r : Regular) (hi sig : Nat) (hr : r.rangesOK hi = true)
    (hs : sig ≤ hi) :
    r.product sig = ((sig * r.M) >>> r.S / 2 ^ r.width.fracBits,
      (sig * r.M) >>> r.S % 2 ^ r.width.fracBits) := by
  simp only [Regular.rangesOK, Bool.and_eq_true, Nat.blt_eq] at hr
  have hy : sig * 2 ^ r.shift < 2 ^ 64 := by
    have := hr.1.2
    simp only [Nat.shiftLeft_eq] at this
    have := Nat.mul_le_mul_right (2 ^ r.shift) hs
    omega
  have hym : (sig <<< r.shift) % 2 ^ 64 = sig * 2 ^ r.shift := by
    rw [Nat.mod_eq_of_lt (by rw [Nat.shiftLeft_eq]; exact hy), Nat.shiftLeft_eq]
  unfold Regular.product Regular.M Regular.S
  cases hw : r.width with
  | f64 =>
    simp only [Width.fracBits]
    rw [hym]
    obtain ⟨hT, hlo2⟩ := umul192Hi128_eq r.pow10 _ hy
    generalize umul192Hi128 (r.pow10 >>> 64) (r.pow10 % 2 ^ 64) (sig * 2 ^ r.shift) = u at hT hlo2
    obtain ⟨phi, lo2⟩ := u
    simp only at hT hlo2 ⊢
    rw [split_f64 phi lo2 hlo2, hT]
    simp only [Nat.shiftLeft_eq, Nat.shiftRight_eq_div_pow, Nat.div_div_eq_div_mul]
    have : sig * (r.pow10 * 2 ^ r.shift) = r.pow10 * (sig * 2 ^ r.shift) := by grind
    rw [this]
  | f32 =>
    simp only [Width.fracBits]
    rw [hym]
    simp only [Nat.shiftLeft_eq, Nat.shiftRight_eq_div_pow, Nat.and_two_pow_sub_one_eq_mod]
    have : sig * ((r.pow10Hi + 1) * 2 ^ r.shift) = (r.pow10Hi + 1) * (sig * 2 ^ r.shift) := by grind
    rw [this]

theorem Regular.decide_eq (r : Regular) (fr : Nat) (even : Bool)
    (hfr : fr < 2 ^ r.width.fracBits) (hh : r.halfUlpBase + 1 < 2 ^ r.width.fracBits) :
    r.decide fr even = r.params.decide fr even := by
  unfold Regular.decide Params.decide Regular.params
  have he : (if even then 1 else 0) ≤ 1 := by split <;> omega
  cases hw : r.width with
  | f64 =>
    simp only [hw, Width.fracBits] at hfr hh ⊢
    have : Decidable.decide ((fr + (r.halfUlpBase + if even = true then 1 else 0)) % 2 ^ 64 < fr) =
        Nat.ble (2 ^ 64) (fr + (r.halfUlpBase + if even = true then 1 else 0)) := by
      apply Bool.eq_iff_iff.mpr
      simp only [decide_eq_true_eq, Nat.ble_eq]
      omega
    rw [this]
  | f32 =>
    simp only [hw, Width.fracBits] at hfr hh ⊢
    have : ((fr + (r.halfUlpBase + if even = true then 1 else 0)) >>> 34 != 0) =
        Nat.ble (2 ^ 34) (fr + (r.halfUlpBase + if even = true then 1 else 0)) := by
      rw [Nat.shiftRight_eq_div_pow]
      apply Bool.eq_iff_iff.mpr
      simp only [bne_iff_ne, ne_eq, Nat.ble_eq]
      omega
    rw [this]

theorem Regular.toDecimal_out (r : Regular) (hi sig : Nat) (hr : r.rangesOK hi = true)
    (hs : sig ≤ hi) (hP : r.params.shapeOK = true) :
    (r.toDecimal sig).exp = r.decExp ∧
    (r.toDecimal sig).hasLastDigit = (r.params.modelOut (r.params.v sig) (sig % 2 == 0)).fine ∧
    ((r.params.modelOut (r.params.v sig) (sig % 2 == 0)).fine = false →
      ((r.toDecimal sig).sig : Int) * 10 = 10 * ((sig * r.params.N / r.params.D : Nat) : Int) +
        (r.params.modelOut (r.params.v sig) (sig % 2 == 0)).off) ∧
    ((r.params.modelOut (r.params.v sig) (sig % 2 == 0)).fine = true →
      (((r.toDecimal sig).sig * 10 + (r.toDecimal sig).lastDigit : Nat) : Int) =
        10 * ((sig * r.params.N / r.params.D : Nat) : Int) +
          (r.params.modelOut (r.params.v sig) (sig % 2 == 0)).off) := by
  have hF : r.params.F = r.width.fracBits := rfl
  have hM : r.params.M = r.M := rfl
  have hS : r.params.S = r.S := rfl
  have hh : r.halfUlpBase + 1 < 2 ^ r.width.fracBits := by
    simp only [Params.shapeOK, Bool.and_eq_true, Nat.blt_eq] at hP
    exact hP.1.1.1.1.2
  have hTF := Nat.two_pow_pos r.width.fracBits
  have hTF' : ((2 ^ r.width.fracBits : Nat) : Int) ≠ 0 := by
    exact_mod_cast Nat.pos_iff_ne_zero.mp hTF
  unfold Regular.toDecimal
  rw [r.product_eq hi sig hr hs]
  simp only
  rw [r.decide_eq _ _ (Nat.mod_lt _ hTF) hh]
  generalize hQ : (sig * r.M) >>> r.S = Q
  generalize hn : sig * r.params.N / r.params.D = n
  have hv : r.params.v sig = (Q : Int) + (-(n : Int)) * ((2 ^ r.width.fracBits : Nat) : Int) := by
    unfold Params.v; rw [hM, hS, hF, hQ, hn]; push_cast; grind
  have hw : r.params.v sig / ((2 ^ r.params.F : Nat) : Int) =
      ((Q / 2 ^ r.width.fracBits : Nat) : Int) - n := by
    rw [hv, hF, Int.add_mul_ediv_right _ _ hTF', Int.natCast_ediv]; omega
  have hfr : (r.params.v sig % ((2 ^ r.params.F : Nat) : Int)).toNat = Q % 2 ^ r.width.fracBits := by
    rw [hv, hF, Int.add_mul_emod_self_right, ← Int.natCast_emod, Int.toNat_natCast]
  unfold Params.modelOut
  rw [hw, hfr]
  rcases hd : r.params.decide (Q % 2 ^ r.width.fracBits) (sig % 2 == 0) with ⟨ru, rd, dg⟩
  simp only [hd]
  cases ru <;> cases rd <;> simp <;> omega

end Floatproof
