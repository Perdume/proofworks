import Floatproof.Bridge
import Floatproof.Checker

/-!
# Single values: powers of two

zmij's irregular path serves the 2,046 (f64) and 254 (f32) positive powers of two
`2^sb · 2^q` above the subnormals. `pointOK` settles one value and one claimed decimal by
integer arithmetic, in the units of `Floatproof.Bridge`; `pointOK_sound` proves what `true`
means. The certificate runs it on zmij's output for every power of two.
-/

namespace Floatproof

/-- `d · 10^k` is shortest and correctly rounded for `c · 2^q`: it round-trips, the nearest
    grid points `m0 = ⌊X / 2D⌋` and `m0 + 1` are settled, and the two points of the grid
    `10^(k+1)` that could lie in the interval do not. -/
def pointOK (c : Nat) (q : Int) (narrow : Bool) (d : Nat) (k : Int) : Bool :=
  let N := (ratioND q k).1
  let D := (ratioND q k).2
  let X : Int := 20 * c * N
  let Hlo : Int := if narrow then 5 * N else 10 * N
  let Hhi : Int := 10 * N
  let ev := c % 2 == 0
  let m0 := X / (2 * D)
  let M0 := X / (20 * D)
  let o : Int := if (d : Int) = m0 then m0 + 1 else m0
  ndOK q k N D && Nat.blt 0 N && Nat.blt 0 D &&
    rt X Hlo Hhi ev (2 * D * d) &&
    (Decidable.decide ((d : Int) = m0) || Decidable.decide ((d : Int) = m0 + 1)) &&
    (!rt X Hlo Hhi ev (2 * D * o) ||
      Decidable.decide ((2 * D * d - X).natAbs < (2 * D * o - X).natAbs) ||
      (Decidable.decide ((2 * D * d - X).natAbs = (2 * D * o - X).natAbs) && d % 2 == 0)) &&
    !rt X Hlo Hhi ev (20 * D * M0) && !rt X Hlo Hhi ev (20 * D * (M0 + 1)) &&
    Decidable.decide (20 * D * (M0 - 1) < X - Hlo) && Decidable.decide (X + Hhi < 20 * D * (M0 + 2))

theorem pointOK_sound {c : Nat} {q : Int} {narrow : Bool} {d : Nat} {k : Int}
    (h : pointOK c q narrow d k = true) :
    Shortest c q narrow d k ∧ CorrectlyRounded c q narrow d k := by
  unfold pointOK at h
  generalize (ratioND q k).1 = N at h
  generalize (ratioND q k).2 = D at h
  simp only [Bool.and_eq_true, Bool.or_eq_true, Bool.not_eq_true', decide_eq_true_eq,
    Nat.blt_eq, beq_iff_eq] at h
  obtain ⟨⟨⟨⟨⟨⟨⟨⟨⟨hnd, hN⟩, hD⟩, hrt⟩, hd⟩, hother⟩, hM0⟩, hM1⟩, hlo⟩, hhi⟩ := h
  have hND := ndOK_sound hnd
  rw [show k = k + ((0 : Nat) : Int) by simp, shortest_iff hND hD, correctlyRounded_iff hND hD]
  have e0 : ∀ m : Int, (2 * D * 10 ^ 0 * m : Int) = 2 * D * m := by intro m; simp
  have e1 : ∀ m : Int, (2 * D * 10 ^ (0 + 1) * m : Int) = 20 * D * m := by intro m; simp; grind
  have hG : (0 : Int) < 2 * D := by omega
  have hG' : (0 : Int) < 20 * D := by omega
  refine ⟨⟨by rw [e0]; exact hrt, fun m => ?_⟩, fun m hm => ?_⟩
  · rw [e1]
    apply Bool.eq_false_iff.mpr
    intro hm
    rcases rt_two hG' hlo hhi hm with h | h
    · rw [h] at hm; rw [hm] at hM0; exact absurd hM0 (by decide)
    · rw [h] at hm; rw [hm] at hM1; exact absurd hM1 (by decide)
  · rw [e0] at hm
    rw [e0, e0]
    have ha : 2 * (D : Int) * (20 * c * N / (2 * D)) ≤ 20 * c * N :=
      Int.mul_ediv_self_le (by omega)
    have hb : (20 * c * N : Int) < 2 * D * (20 * c * N / (2 * D) + 1) := by
      have := Int.lt_ediv_add_one_mul_self (20 * c * N : Int) hG
      rw [Int.mul_comm _ (2 * (D : Int))] at this; exact this
    have hNpos : (0 : Int) < (if narrow then 5 * (N : Int) else 10 * (N : Int)) := by
      split <;> omega
    have := cr_two (X := 20 * c * N) (Hhi := 10 * (N : Int)) (ev := c % 2 == 0) hG hNpos
      (by omega) ha hb
      (o := if (d : Int) = 20 * c * N / (2 * D) then 20 * c * N / (2 * D) + 1
        else 20 * c * N / (2 * D))
      (by rcases hd with h | h
          · exact Or.inl ⟨h, by simp [h]⟩
          · exact Or.inr ⟨h, by simp [show ¬ (d : Int) = 20 * c * N / (2 * D) by omega]⟩)
      (by rcases hother with (h | h) | h
          · exact Or.inl h
          · exact Or.inr (Or.inl h)
          · exact Or.inr (Or.inr ⟨h.1, by omega⟩)) m hm
    refine ⟨this.1, fun h => ?_⟩
    rcases this.2 h with h | h
    · exact Or.inl (by exact_mod_cast h)
    · exact Or.inr (by omega)

/-- zmij's output for the power of two with raw exponent `raw` is shortest and correctly
    rounded. -/
def irregularOK (w : Width) (raw : Nat) : Bool :=
  let v := decode w (raw * 2 ^ w.sigBits)
  let out := interpret (toDecimalBits w (raw * 2 ^ w.sigBits))
  pointOK v.1 v.2.1 v.2.2 out.1 out.2

end Floatproof
