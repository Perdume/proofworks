import Floatproof.Product
import Floatproof.Regular
import Floatproof.Irregular

/-!
# zmij's output is shortest and correctly rounded

`regular_correct`: on a binade the certificate settles (`checkBinade`, `ndOK`), every
significand's output, as zmij's writer prints it, is the shortest correctly rounded decimal.
-/

namespace Floatproof

theorem regular_correct (r : Regular) (lo hi : Nat) (hits : List Nat)
    (h : checkBinade r lo hi hits = true)
    (hnd : ndOK r.binExp r.decExp r.params.N r.params.D = true)
    (sig : Nat) (h1 : lo ≤ sig) (h2 : sig ≤ hi) :
    Shortest sig r.binExp false (interpret (r.toDecimal sig)).1 (interpret (r.toDecimal sig)).2 ∧
      CorrectlyRounded sig r.binExp false (interpret (r.toDecimal sig)).1
        (interpret (r.toDecimal sig)).2 := by
  have hs := checkBinade_sound r lo hi hits h sig h1 h2
  have hc := h
  unfold checkBinade at hc
  simp only [Bool.and_eq_true, Nat.ble_eq] at hc
  obtain ⟨⟨⟨⟨⟨hr, hP⟩, hlo⟩, -⟩, -⟩, -⟩ := hc
  have hP' := hP
  simp only [Params.shapeOK, Bool.and_eq_true, Nat.blt_eq, Nat.ble_eq, Bool.or_eq_true,
    beq_iff_eq] at hP'
  obtain ⟨⟨⟨⟨⟨⟨⟨h10, hN⟩, h1'⟩, -⟩, -⟩, -⟩, -⟩, -⟩ := hP'
  have hi64 : hi < 2 ^ 64 := by
    simp only [Regular.rangesOK, Bool.and_eq_true, Nat.blt_eq] at hr
    have := hr.1.2
    rw [Nat.shiftLeft_eq] at this
    have := Nat.le_mul_of_pos_right hi (Nat.two_pow_pos r.shift)
    omega
  have hbig : sig * r.params.N / r.params.D < 10 ^ 63 := by
    have : sig * r.params.N / r.params.D ≤ sig :=
      Nat.div_le_of_le_mul (by
        rw [Nat.mul_comm r.params.D]; exact Nat.mul_le_mul_left sig (Nat.le_of_lt hN))
    have : (2 : Nat) ^ 64 < 10 ^ 63 := by decide
    omega
  obtain ⟨hexp, hfine, hco, hfi⟩ := r.toDecimal_out hi sig hr h2 hP
  rw [hs.1] at hfine hco hfi
  have hspec := regular_spec (c := sig) (q := r.binExp) (k := r.decExp) (ndOK_sound hnd) hN h10
    (fun _ => by rcases h1' with h | h <;> omega) (by omega) hbig hs.2
  unfold interpret
  cases hf : (specOut r.params.N r.params.D (sig * r.params.N % r.params.D) (sig % 2 == 0)).fine
  · rw [hfine, hf]
    simp only [Bool.false_eq_true, ite_false, hexp]
    exact hspec.1 hf _ (hco hf)
  · rw [hfine, hf]
    simp only [ite_true, hexp]
    exact hspec.2 hf _ (hfi hf)

/-- The regular path at a section's raw exponent (`0` is the subnormals, served at raw 1). -/
def sectionReg (w : Width) (tag : Nat) : Regular := Regular.new w (if tag = 0 then 1 else tag)

/-- A section of the certificate: the binade check and the identity `2^e·D = N·10^(k+1)`. -/
def sectionOK (w : Width) (table : List (Nat × List Nat)) (tag : Nat) : Bool :=
  checkSection w table tag &&
    ndOK (sectionReg w tag).binExp (sectionReg w tag).decExp (sectionReg w tag).params.N
      (sectionReg w tag).params.D

theorem sectionOK_sound {w : Width} {table : List (Nat × List Nat)} {tag : Nat}
    (h : sectionOK w table tag = true) (sig : Nat)
    (hs : if tag = 0 then 1 ≤ sig ∧ sig ≤ 2 ^ w.sigBits - 1
      else 2 ^ w.sigBits + 1 ≤ sig ∧ sig ≤ 2 ^ (w.sigBits + 1) - 1) :
    Shortest sig (sectionReg w tag).binExp false
        (interpret ((sectionReg w tag).toDecimal sig)).1
        (interpret ((sectionReg w tag).toDecimal sig)).2 ∧
      CorrectlyRounded sig (sectionReg w tag).binExp false
        (interpret ((sectionReg w tag).toDecimal sig)).1
        (interpret ((sectionReg w tag).toDecimal sig)).2 := by
  unfold sectionOK at h
  simp only [Bool.and_eq_true] at h
  obtain ⟨hc, hnd⟩ := h
  unfold checkSection at hc
  by_cases ht : tag = 0
  · simp only [ht, ite_true] at hc hs
    have : sectionReg w tag = Regular.new w 1 := by simp [sectionReg, ht]
    rw [this] at hnd ⊢
    exact regular_correct _ _ _ _ hc hnd sig hs.1 hs.2
  · simp only [ht, ite_false] at hc hs
    have : sectionReg w tag = Regular.new w tag := by simp [sectionReg, ht]
    rw [this] at hnd ⊢
    exact regular_correct _ _ _ _ hc hnd sig hs.1 hs.2

theorem expField (w : Width) (bits : Nat) (h : bits / 2 ^ w.sigBits ≤ w.maxRawExp) :
    (bits >>> w.sigBits) &&& w.expMask = bits / 2 ^ w.sigBits := by
  rw [Nat.shiftRight_eq_div_pow]
  cases w with
  | f64 =>
    simp only [Width.expMask, Width.maxRawExp, Width.sigBits] at h ⊢
    rw [show (0x7ff : Nat) = 2 ^ 11 - 1 from rfl, Nat.and_two_pow_sub_one_eq_mod,
      Nat.mod_eq_of_lt (by omega)]
  | f32 =>
    simp only [Width.expMask, Width.maxRawExp, Width.sigBits] at h ⊢
    rw [show (0xff : Nat) = 2 ^ 8 - 1 from rfl, Nat.and_two_pow_sub_one_eq_mod,
      Nat.mod_eq_of_lt (by omega)]

/-- **zmij is correct on a width**, given the two certificates: every section and every power of
    two. For every positive finite bit pattern, the decimal zmij prints is the shortest one that
    round-trips, and the correctly rounded one among those. -/
theorem toDecimalBits_correct (w : Width) (table : List (Nat × List Nat))
    (hsec : ∀ tag, tag ≤ w.maxRawExp → sectionOK w table tag = true)
    (hirr : ∀ raw, 1 ≤ raw → raw ≤ w.maxRawExp → irregularOK w raw = true)
    (bits : Nat) (hnz : 0 < bits) (hfin : bits < (w.maxRawExp + 1) * 2 ^ w.sigBits) :
    Shortest (decode w bits).1 (decode w bits).2.1 (decode w bits).2.2
        (interpret (toDecimalBits w bits)).1 (interpret (toDecimalBits w bits)).2 ∧
      CorrectlyRounded (decode w bits).1 (decode w bits).2.1 (decode w bits).2.2
        (interpret (toDecimalBits w bits)).1 (interpret (toDecimalBits w bits)).2 := by
  have hT := Nat.two_pow_pos w.sigBits
  have hsplit := Nat.div_add_mod bits (2 ^ w.sigBits)
  have hraw : bits / 2 ^ w.sigBits ≤ w.maxRawExp := by
    apply Nat.le_of_lt_succ
    exact (Nat.div_lt_iff_lt_mul hT).mpr hfin
  have hmant : bits % 2 ^ w.sigBits < 2 ^ w.sigBits := Nat.mod_lt _ hT
  unfold toDecimalBits decode
  dsimp only
  rw [Nat.and_two_pow_sub_one_eq_mod, expField w bits hraw]
  generalize bits / 2 ^ w.sigBits = raw at hsplit hraw ⊢
  generalize bits % 2 ^ w.sigBits = mant at hsplit hmant ⊢
  by_cases h0 : raw = 0
  · subst h0
    simp only [ite_true]
    have hm1 : 1 ≤ mant := by rw [Nat.mul_zero, Nat.zero_add] at hsplit; omega
    have := sectionOK_sound (hsec 0 (Nat.zero_le _)) mant (by simp; omega)
    have hb : (sectionReg w 0).binExp = 1 - (w.expOffset : Int) := by
      simp [sectionReg, Regular.new]
    rw [hb] at this
    simpa [sectionReg] using this
  · simp only [h0, ite_false]
    by_cases hm : mant = 0
    · subst hm
      simp only [ite_true]
      have := hirr raw (by omega) hraw
      unfold irregularOK at this
      have hbits : bits = raw * 2 ^ w.sigBits := by rw [Nat.mul_comm]; omega
      have hd : decode w (raw * 2 ^ w.sigBits) =
          (0 + 2 ^ w.sigBits, (raw : Int) - (w.expOffset : Int), decide (0 = 0) && decide (1 < raw)) := by
        unfold decode
        dsimp only
        rw [Nat.mul_mod_left, Nat.mul_div_cancel _ hT]
        simp [h0]
      have ht : toDecimalBits w (raw * 2 ^ w.sigBits) = irregular w raw := by
        unfold toDecimalBits
        dsimp only
        rw [Nat.and_two_pow_sub_one_eq_mod, Nat.mul_mod_left, expField w _ (by
          rw [Nat.mul_div_cancel _ hT]; exact hraw), Nat.mul_div_cancel _ hT]
        simp [h0]
      rw [hd, ht] at this
      exact pointOK_sound this
    · simp only [hm, ite_false, decide_false, Bool.false_and]
      have hor : mant ||| 2 ^ w.sigBits = mant + 2 ^ w.sigBits := by
        rw [Nat.or_comm, ← Nat.mul_one (2 ^ w.sigBits), ← Nat.two_pow_add_eq_or_of_lt hmant]
        omega
      rw [hor]
      have hfull : 2 ^ (w.sigBits + 1) = 2 * 2 ^ w.sigBits := by rw [Nat.pow_succ]; omega
      have := sectionOK_sound (hsec raw hraw) (mant + 2 ^ w.sigBits) (by simp [h0]; omega)
      have hb : (sectionReg w raw).binExp = (raw : Int) - (w.expOffset : Int) := by
        simp [sectionReg, Regular.new, h0]
      rw [hb] at this
      have hr : sectionReg w raw = Regular.new w raw := by simp [sectionReg, h0]
      rw [hr] at this
      exact this

/-! ## Assembling the certificate from chunks -/

theorem covers_of_allNat {f : Nat → Bool} {a n : Nat} (b : Nat) (h : allNat f a n = true)
    (hb : a + n = b := by decide) : ∀ i, a ≤ i → i < b → f i = true :=
  fun i h1 h2 => allNat_spec f n a h i h1 (by omega)

theorem covers_join {f : Nat → Bool} {a b c : Nat} (h1 : ∀ i, a ≤ i → i < b → f i = true)
    (h2 : ∀ i, b ≤ i → i < c → f i = true) : ∀ i, a ≤ i → i < c → f i = true :=
  fun i ha hc => if hb : i < b then h1 i ha hb else h2 i (by omega) hc

end Floatproof
