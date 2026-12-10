import Floatproof.Spec

/-!
# From the rational specification to integers

Fix a binade's decimal grid `10^k` and write `2^q / 10^(k+1) = N / D`. In the unit
`U = 10^k / (2·D)` every quantity of the specification is an integer: the value `c·2^q` is
`20·c·N`, half an ulp is `10·N`, a quarter ulp `5·N`, and a point `m·10^(k+i)` is
`2·D·10^i·m`. `roundtrips_iff`, `shortest_iff` and `correctlyRounded_iff` restate the
specification in those units; the rest of the proof never touches `Rat` again.
-/

namespace Floatproof

/-- Membership in a rounding interval in integer units: the interval is `[X - Hlo, X + Hhi]`,
    closed when `ev`, open otherwise. -/
def rt (X Hlo Hhi : Int) (ev : Bool) (r : Int) : Bool :=
  if ev then Decidable.decide (X - Hlo ≤ r) && Decidable.decide (r ≤ X + Hhi)
  else Decidable.decide (X - Hlo < r) && Decidable.decide (r < X + Hhi)

/-- `2^e · D = N · 10^(k+1)`, checked on naturals (`ratioND` is meant to satisfy it; the
    certificate checks it per binade rather than proving it for all exponents). -/
def ndOK (e k : Int) (N D : Nat) : Bool :=
  2 ^ e.toNat * D * 10 ^ (-(k + 1)).toNat == N * 10 ^ (k + 1).toNat * 2 ^ (-e).toNat

theorem natPow_pos_rat (b n : Nat) (hb : 0 < b) : (0 : Rat) < ((b ^ n : Nat) : Rat) :=
  Rat.natCast_pos.mpr (Nat.pow_pos hb)

theorem pow10_pos (k : Int) : 0 < pow10 k := by
  unfold pow10
  split
  · exact natPow_pos_rat 10 _ (by decide)
  · rw [Rat.div_def, Rat.one_mul]
    exact Rat.inv_pos.mpr (natPow_pos_rat 10 _ (by decide))

theorem pow10_succ (k : Int) : pow10 (k + 1) = 10 * pow10 k := by
  unfold pow10
  by_cases h0 : 0 ≤ k
  · rw [ite_eq_left (by omega), ite_eq_left h0, show (k + 1).toNat = k.toNat + 1 by omega, Nat.pow_succ]
    push_cast; grind
  · by_cases h1 : k = -1
    · subst h1
      rw [ite_eq_left (by decide), ite_eq_right (by decide)]
      simp only [show ((-1 : Int) + 1).toNat = 0 by decide, show (-(-1 : Int)).toNat = 1 by decide]
      grind
    · rw [ite_eq_right (by omega), ite_eq_right h0, show (-k).toNat = (-(k + 1)).toNat + 1 by omega,
        Nat.pow_succ]
      have := natPow_pos_rat 10 (-(k + 1)).toNat (by decide)
      have : ((10 ^ (-(k + 1)).toNat : Nat) : Rat) ≠ 0 := by grind
      push_cast; grind

theorem pow10_add (k : Int) (i : Nat) : pow10 (k + i) = (10 : Rat) ^ i * pow10 k := by
  induction i with
  | zero => simp
  | succ i ih =>
    rw [show k + ((i + 1 : Nat) : Int) = (k + i) + 1 by omega, pow10_succ, ih, Rat.pow_succ]
    grind

theorem pow2_eq (e : Int) :
    pow2 e = ((2 ^ e.toNat : Nat) : Rat) / ((2 ^ (-e).toNat : Nat) : Rat) := by
  unfold pow2
  split
  · rw [show (-e).toNat = 0 by omega]; simp; grind
  · rw [show e.toNat = 0 by omega]; simp

theorem pow10_eq (e : Int) :
    pow10 e = ((10 ^ e.toNat : Nat) : Rat) / ((10 ^ (-e).toNat : Nat) : Rat) := by
  unfold pow10
  split
  · rw [show (-e).toNat = 0 by omega]; simp; grind
  · rw [show e.toNat = 0 by omega]; simp

theorem ndOK_sound {e k : Int} {N D : Nat} (h : ndOK e k N D = true) :
    pow2 e * D = N * pow10 (k + 1) := by
  rw [pow2_eq, pow10_eq]
  unfold ndOK at h
  have h' := congrArg (fun x : Nat => (x : Rat)) (Nat.eq_of_beq_eq_true h)
  simp only [Rat.natCast_mul] at h'
  have := natPow_pos_rat 2 (-e).toNat (by decide)
  have := natPow_pos_rat 10 (-(k + 1)).toNat (by decide)
  have : ((2 ^ (-e).toNat : Nat) : Rat) ≠ 0 := by grind
  have : ((10 ^ (-(k + 1)).toNat : Nat) : Rat) ≠ 0 := by grind
  grind

section Scale

variable {c : Nat} {q k : Int} {N D : Nat}

theorem scale_value (hND : pow2 q * D = N * pow10 (k + 1)) (hD : 0 < D) :
    value c q = ((20 * c * N : Int) : Rat) * (pow10 k / (2 * D)) := by
  unfold value
  rw [pow10_succ] at hND
  have : (D : Rat) ≠ 0 := by have := Rat.natCast_pos.mpr hD; grind
  push_cast; grind

theorem scale_half (hND : pow2 q * D = N * pow10 (k + 1)) (hD : 0 < D) :
    pow2 q / 2 = ((10 * N : Int) : Rat) * (pow10 k / (2 * D)) := by
  rw [pow10_succ] at hND
  have : (D : Rat) ≠ 0 := by have := Rat.natCast_pos.mpr hD; grind
  push_cast; grind

theorem scale_quarter (hND : pow2 q * D = N * pow10 (k + 1)) (hD : 0 < D) :
    pow2 q / 4 = ((5 * N : Int) : Rat) * (pow10 k / (2 * D)) := by
  rw [pow10_succ] at hND
  have : (D : Rat) ≠ 0 := by have := Rat.natCast_pos.mpr hD; grind
  push_cast; grind

theorem scale_grid (hD : 0 < D) (i m : Nat) :
    (m : Rat) * pow10 (k + i) = ((2 * D * 10 ^ i * m : Int) : Rat) * (pow10 k / (2 * D)) := by
  rw [pow10_add]
  have : (D : Rat) ≠ 0 := by have := Rat.natCast_pos.mpr hD; grind
  push_cast; grind

theorem unit_pos (hD : 0 < D) : 0 < pow10 k / (2 * D) := by
  rw [Rat.div_def]
  have := Rat.natCast_pos.mpr hD
  exact Rat.mul_pos (pow10_pos k) (Rat.inv_pos.mpr (by grind))

end Scale

theorem le_unit {U : Rat} (hU : 0 < U) (A B : Int) : (A : Rat) * U ≤ (B : Rat) * U ↔ A ≤ B :=
  ⟨fun h => Rat.intCast_le_intCast.mp (Rat.le_of_mul_le_mul_right h hU),
   fun h => Rat.mul_le_mul_of_nonneg_right (Rat.intCast_le_intCast.mpr h) (by grind)⟩

theorem lt_unit {U : Rat} (hU : 0 < U) (A B : Int) : (A : Rat) * U < (B : Rat) * U ↔ A < B :=
  ⟨fun h => Rat.intCast_lt_intCast.mp (Rat.lt_of_mul_lt_mul_right h (by grind)),
   fun h => Rat.mul_lt_mul_of_pos_right (Rat.intCast_lt_intCast.mpr h) hU⟩

theorem abs_unit {U : Rat} (hU : 0 < U) (A B : Int) :
    Rat.abs ((A : Rat) * U - (B : Rat) * U) = (((A - B).natAbs : Int) : Rat) * U := by
  have e : (A : Rat) * U - (B : Rat) * U = ((A - B : Int) : Rat) * U := by push_cast; grind
  rw [e]
  unfold Rat.abs
  by_cases h : 0 ≤ A - B
  · have h1 : (((A - B).natAbs : Nat) : Int) = A - B := Int.natAbs_of_nonneg h
    have h2 : (0 : Rat) ≤ ((A - B : Int) : Rat) * U := by
      have := (le_unit hU 0 (A - B)).mpr h; simpa using this
    rw [ite_eq_left h2, h1]
  · have h1 : (((A - B).natAbs : Nat) : Int) = -(A - B) := by omega
    have h2 : ¬ (0 : Rat) ≤ ((A - B : Int) : Rat) * U := by
      have := mt (le_unit hU 0 (A - B)).mp h; simpa using this
    rw [ite_eq_right h2, h1]
    push_cast; grind

theorem eq_unit {U : Rat} (hU : 0 < U) (A B : Int) : (A : Rat) * U = (B : Rat) * U ↔ A = B := by
  constructor
  · intro h
    have h1 := (le_unit hU A B).mp (by rw [h]; exact Rat.le_refl)
    have h2 := (le_unit hU B A).mp (by rw [h]; exact Rat.le_refl)
    omega
  · intro h; rw [h]

theorem sub_unit (U : Rat) (A B : Int) : (A : Rat) * U - (B : Rat) * U = ((A - B : Int) : Rat) * U := by
  push_cast; grind

theorem add_unit (U : Rat) (A B : Int) : (A : Rat) * U + (B : Rat) * U = ((A + B : Int) : Rat) * U := by
  push_cast; grind

section Translate

variable {c : Nat} {q k : Int} {N D : Nat}

theorem roundtrips_iff (hND : pow2 q * D = N * pow10 (k + 1)) (hD : 0 < D) (narrow : Bool)
    (i m : Nat) :
    Roundtrips c q narrow ((m : Rat) * pow10 (k + i)) ↔
      rt (20 * c * N) (if narrow then 5 * N else 10 * N) (10 * N) (c % 2 == 0)
        (2 * D * 10 ^ i * m) = true := by
  have hU := unit_pos (k := k) hD
  unfold Roundtrips
  rw [scale_grid hD, scale_value hND hD, scale_half hND hD]
  cases narrow
  · simp only [Bool.false_eq_true, ite_false]
    rw [sub_unit, add_unit]
    unfold rt
    by_cases hc : c % 2 = 0
    · simp only [hc, ↓reduceIte, le_unit hU, beq_self_eq_true, Bool.and_eq_true,
        decide_eq_true_eq]
    · have hb : (c % 2 == 0) = false := by simpa using hc
      simp only [hc, hb, ite_false, lt_unit hU, Bool.and_eq_true, decide_eq_true_eq,
        Bool.false_eq_true]
  · simp only [ite_true]
    rw [scale_quarter hND hD, sub_unit, add_unit]
    unfold rt
    by_cases hc : c % 2 = 0
    · simp only [hc, ↓reduceIte, le_unit hU, beq_self_eq_true, Bool.and_eq_true,
        decide_eq_true_eq]
    · have hb : (c % 2 == 0) = false := by simpa using hc
      simp only [hc, hb, ite_false, lt_unit hU, Bool.and_eq_true, decide_eq_true_eq,
        Bool.false_eq_true]

theorem shortest_iff (hND : pow2 q * D = N * pow10 (k + 1)) (hD : 0 < D) (narrow : Bool)
    (i d : Nat) :
    Shortest c q narrow d (k + i) ↔
      rt (20 * c * N) (if narrow then 5 * N else 10 * N) (10 * N) (c % 2 == 0)
          (2 * D * 10 ^ i * d) = true ∧
        ∀ m : Nat, rt (20 * c * N) (if narrow then 5 * N else 10 * N) (10 * N) (c % 2 == 0)
          (2 * D * 10 ^ (i + 1) * m) = false := by
  unfold Shortest
  rw [show k + (i : Int) + 1 = k + ((i + 1 : Nat) : Int) by omega, roundtrips_iff hND hD]
  simp only [roundtrips_iff hND hD, Bool.not_eq_true]

theorem correctlyRounded_iff (hND : pow2 q * D = N * pow10 (k + 1)) (hD : 0 < D)
    (narrow : Bool) (i d : Nat) :
    CorrectlyRounded c q narrow d (k + i) ↔
      ∀ m : Nat, rt (20 * c * N) (if narrow then 5 * N else 10 * N) (10 * N) (c % 2 == 0)
          (2 * D * 10 ^ i * m) = true →
        (2 * D * 10 ^ i * d - 20 * c * N : Int).natAbs ≤
            (2 * D * 10 ^ i * m - 20 * c * N : Int).natAbs ∧
          ((2 * D * 10 ^ i * d - 20 * c * N : Int).natAbs =
              (2 * D * 10 ^ i * m - 20 * c * N : Int).natAbs → m = d ∨ d % 2 = 0) := by
  have hU := unit_pos (k := k) hD
  unfold CorrectlyRounded
  apply forall_congr'
  intro m
  rw [roundtrips_iff hND hD, scale_grid hD i d, scale_grid hD i m, scale_value hND hD,
    abs_unit hU, abs_unit hU, le_unit hU, eq_unit hU]
  simp only [Int.ofNat_le, Int.natCast_inj]

end Translate

/-! ## Grids and intervals in integer units -/

section Grid

variable {X Hlo Hhi : Int} {ev : Bool}

theorem rt_bounds {r : Int} (h : rt X Hlo Hhi ev r = true) : X - Hlo ≤ r ∧ r ≤ X + Hhi := by
  unfold rt at h; cases ev <;> simp at h <;> omega

theorem rt_convex {r1 r2 r : Int} (h1 : rt X Hlo Hhi ev r1 = true)
    (h2 : rt X Hlo Hhi ev r2 = true) (a : r1 ≤ r) (b : r ≤ r2) : rt X Hlo Hhi ev r = true := by
  unfold rt at *; cases ev <;> simp at * <;> omega

theorem rt_center (hlo : 0 < Hlo) (hhi : 0 < Hhi) : rt X Hlo Hhi ev X = true := by
  unfold rt; cases ev <;> simp <;> omega

theorem mul_mono {G a b : Int} (hG : 0 < G) (h : a ≤ b) : G * a ≤ G * b :=
  Int.mul_le_mul_of_nonneg_left h (Int.le_of_lt hG)

/-- An interval shorter than two grid steps holds at most two consecutive grid points. -/
theorem rt_two {G M m : Int} (hG : 0 < G) (h1 : G * (M - 1) < X - Hlo)
    (h2 : X + Hhi < G * (M + 2)) (h : rt X Hlo Hhi ev (G * m) = true) : m = M ∨ m = M + 1 := by
  have hb := rt_bounds h
  by_cases a : m ≤ M - 1
  · have := mul_mono hG a; omega
  · by_cases b : M + 2 ≤ m
    · have := mul_mono hG b; omega
    · omega

/-- With `G·m0 ≤ X < G·(m0+1)`, the grid points of the interval nearest to `X` are among
    `m0` and `m0 + 1`: `d` is one of them, and the other one `o` is outside the interval, farther
    away, or equally far with `d` even. -/
theorem cr_two {G m0 d o : Int} (hG : 0 < G) (hlo : 0 < Hlo) (hhi : 0 < Hhi)
    (ha : G * m0 ≤ X) (hb : X < G * (m0 + 1))
    (hd : (d = m0 ∧ o = m0 + 1) ∨ (d = m0 + 1 ∧ o = m0))
    (hother : rt X Hlo Hhi ev (G * o) = false ∨ (G * d - X).natAbs < (G * o - X).natAbs ∨
      ((G * d - X).natAbs = (G * o - X).natAbs ∧ d % 2 = 0))
    (m : Int) (hm : rt X Hlo Hhi ev (G * m) = true) :
    (G * d - X).natAbs ≤ (G * m - X).natAbs ∧
      ((G * d - X).natAbs = (G * m - X).natAbs → m = d ∨ d % 2 = 0) := by
  have hc := rt_center (X := X) (ev := ev) hlo hhi
  have e1 : G * (m0 + 1) = G * m0 + G := by rw [Int.mul_add, Int.mul_one]
  rcases Int.lt_or_le m m0 with a | a
  · have hm' : G * m ≤ G * (m0 - 1) := mul_mono hG (by omega)
    have e2 : G * (m0 - 1) = G * m0 - G := by rw [Int.mul_sub, Int.mul_one]
    have hr0 : rt X Hlo Hhi ev (G * m0) = true := rt_convex hm hc (by omega) ha
    rcases hd with ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩
    · constructor <;> omega
    · rw [hr0] at hother
      simp only [Bool.true_eq_false, false_or] at hother
      constructor <;> omega
  · rcases Int.lt_or_le (m0 + 1) m with b | b
    · have hm' : G * (m0 + 2) ≤ G * m := mul_mono hG (by omega)
      have e2 : G * (m0 + 2) = G * m0 + 2 * G := by rw [Int.mul_add]; omega
      have hr1 : rt X Hlo Hhi ev (G * (m0 + 1)) = true := rt_convex hc hm (by omega) (by omega)
      rcases hd with ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩
      · rw [hr1] at hother
        simp only [Bool.true_eq_false, false_or] at hother
        constructor <;> omega
      · constructor <;> omega
    · have hm2 : m = d ∨ m = o := by omega
      rcases hm2 with rfl | rfl
      · exact ⟨Nat.le_refl _, fun _ => Or.inl rfl⟩
      · rcases hother with h | h | h
        · rw [h] at hm; exact absurd hm (by decide)
        · constructor <;> omega
        · constructor <;> omega

end Grid

end Floatproof
