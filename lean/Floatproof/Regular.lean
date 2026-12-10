import Floatproof.Bridge
import Floatproof.Checker

/-!
# The regular path meets the specification

For a significand `c` of a binade with `2^q / 10^(k+1) = N / D` (`10^k ≤ 2^q < 10^(k+1)`),
write `c·N = n·D + y`. `specOut N D y` is the outcome the checker compares zmij against
(`Floatproof.Sound`); here it is shown to be the shortest, correctly rounded decimal: a coarse
outcome `10·c'` is the decimal `n + c'` on the grid `10^(k+1)` (stripped of its trailing
zeros), a fine one `t` the decimal `10·n + t` on the grid `10^k`.
-/

namespace Floatproof

theorem stripZeros_spec (fuel d : Nat) (k : Int) :
    ∃ j : Nat, (stripZeros fuel d k).2 = k + j ∧ d = (stripZeros fuel d k).1 * 10 ^ j ∧
      (d ≠ 0 → d < 10 ^ fuel → (stripZeros fuel d k).1 % 10 ≠ 0) := by
  induction fuel generalizing d k with
  | zero => exact ⟨0, by simp [stripZeros], by simp [stripZeros], by simp; omega⟩
  | succ fuel ih =>
    unfold stripZeros
    split
    · rename_i h
      obtain ⟨j, h1, h2, h3⟩ := ih (d / 10) (k + 1)
      refine ⟨j + 1, by rw [h1]; omega, ?_, fun _ hlt => h3 (by omega) (by rw [Nat.pow_succ] at hlt; omega)⟩
      rw [Nat.pow_succ, ← Nat.mul_assoc, ← h2]; omega
    · rename_i h
      exact ⟨0, by simp, by simp, fun h0 _ => by omega⟩

theorem stripZeros_of_mod {fuel d : Nat} {k : Int} (h : d % 10 ≠ 0) :
    stripZeros (fuel + 1) d k = (d, k) := by
  simp [stripZeros, h]

theorem blt_false {a b : Nat} : (Nat.blt a b = false) ↔ b ≤ a := by
  rw [← Bool.not_eq_true, Nat.blt_eq]; omega

/-! ## The integer argument for one significand -/

section Binade

variable {N D c n y : Nat} (hND : c * N = n * D + y) (hy : y < D) (hN : N < D)
  (h10 : D ≤ 10 * N) (h1 : D = 10 * N → N = 1)

include hND in
theorem reg_X : (20 * c * N : Int) = 20 * ((n : Int) * D) + 20 * y := by
  have : ((c * N : Nat) : Int) = ((n * D + y : Nat) : Int) := by rw [hND]
  push_cast at this; grind

include hND in
/-- The lower coarse candidate `n · 10^(k+1)` round-trips exactly when `specOut` says so. -/
theorem reg_lower (ev : Bool) :
    rt (20 * c * N) (10 * N) (10 * N) ev (20 * D * n) =
      (Nat.blt (2 * y) N || (Nat.beq (2 * y) N && ev)) := by
  have eX := reg_X hND
  have e : (20 * D * n : Int) = 20 * ((n : Int) * D) := by grind
  rw [e]; unfold rt
  apply Bool.eq_iff_iff.mpr
  cases ev <;> simp <;> omega

include hND hy in
/-- The upper coarse candidate `(n + 1) · 10^(k+1)` likewise. -/
theorem reg_upper (ev : Bool) :
    rt (20 * c * N) (10 * N) (10 * N) ev (20 * D * (n + 1)) =
      (Nat.blt (2 * (D - y)) N || (Nat.beq (2 * (D - y)) N && ev)) := by
  have eX := reg_X hND
  have e : (20 * D * (n + 1) : Int) = 20 * ((n : Int) * D) + 20 * D := by grind
  rw [e]; unfold rt
  apply Bool.eq_iff_iff.mpr
  cases ev <;> simp <;> omega

include hND hy hN in
/-- No other point of the grid `10^(k+1)` can round-trip. -/
theorem reg_two (ev : Bool) (m : Int)
    (h : rt (20 * c * N) (10 * N) (10 * N) ev (20 * D * m) = true) : m = n ∨ m = n + 1 := by
  have eX := reg_X hND
  have e1 : (20 * D * ((n : Int) - 1) : Int) = 20 * ((n : Int) * D) - 20 * D := by grind
  have e2 : (20 * D * ((n : Int) + 2) : Int) = 20 * ((n : Int) * D) + 40 * D := by grind
  have h20 : (0 : Int) < 20 * D := by omega
  exact rt_two (X := 20 * c * N) (Hlo := 10 * N) (Hhi := 10 * N) (M := n) h20 (by omega)
    (by omega) h

include hND hy hN h10 h1 in
/-- Neither coarse candidate round-trips: the nearest digit of `10·y/D` (ties to even) gives a
    point of the grid `10^k` that round-trips and is nearest among those that do. -/
theorem reg_fine (ev : Bool) (hlow : (Nat.blt (2 * y) N || (Nat.beq (2 * y) N && ev)) = false)
    (hup : (Nat.blt (2 * (D - y)) N || (Nat.beq (2 * (D - y)) N && ev)) = false)
    (b : Bool)
    (hb : b = (Nat.blt D (2 * (10 * y % D)) ||
      (Nat.beq (2 * (10 * y % D)) D && 10 * y / D % 2 == 1))) :
    rt (20 * c * N) (10 * N) (10 * N) ev
        (2 * D * ((10 * n + (10 * y / D + if b then 1 else 0) : Nat) : Int)) = true ∧
      ∀ m : Int, rt (20 * c * N) (10 * N) (10 * N) ev (2 * D * m) = true →
        (2 * D * ((10 * n + (10 * y / D + if b then 1 else 0) : Nat) : Int) - 20 * c * N).natAbs ≤
            (2 * D * m - 20 * c * N).natAbs ∧
          ((2 * D * ((10 * n + (10 * y / D + if b then 1 else 0) : Nat) : Int) -
                20 * c * N).natAbs = (2 * D * m - 20 * c * N).natAbs →
            m = ((10 * n + (10 * y / D + if b then 1 else 0) : Nat) : Int) ∨
              ((10 * n + (10 * y / D + if b then 1 else 0) : Nat) : Int) % 2 = 0) := by
  have eX := reg_X hND
  generalize hq : 10 * y / D = qq at hb
  generalize hr : 10 * y % D = r at hb
  have hqr : 10 * y = D * qq + r := by rw [← hq, ← hr, Nat.div_add_mod]
  have hrD : r < D := by rw [← hr]; exact Nat.mod_lt _ (by omega)
  have hr0 : D = 10 * N → r = 0 := by
    intro h; have := h1 h; subst this; rw [← hr, h]; simp
  have hqrI : (10 * y : Int) = (qq : Int) * D + r := by
    have : ((10 * y : Nat) : Int) = ((D * qq + r : Nat) : Int) := by rw [hqr]
    push_cast at this; grind
  have eG : ∀ s : Int, (2 * D * (10 * n + qq + s) : Int) =
      20 * ((n : Int) * D) + 2 * ((qq : Int) * D) + 2 * D * s := by intro s; grind
  have hNpos : 0 < N := by omega
  simp [blt_false] at hlow hup
  have hG : (0 : Int) < 2 * D := by omega
  cases b with
  | false =>
    simp only [Bool.false_eq_true, ite_false, Nat.add_zero] at hb ⊢
    have hb' : 2 * r ≤ D ∧ (2 * r = D → qq % 2 = 0) := by
      simp [blt_false] at hb; exact hb
    have ed : ((10 * n + qq : Nat) : Int) = 10 * n + qq + 0 := by push_cast; omega
    rw [ed, eG]
    constructor
    · unfold rt; cases ev <;> simp <;> omega
    · intro m hm
      have := cr_two (X := 20 * c * N) (Hlo := 10 * N) (Hhi := 10 * N) (ev := ev) (m0 := 10 * n + qq)
        (d := 10 * n + qq + 0) (o := 10 * n + qq + 1) hG (by omega) (by omega)
        (by rw [show (10 * n + qq : Int) = 10 * n + qq + 0 by omega, eG]; omega)
        (by rw [show (10 * n + qq + 1 : Int) = 10 * n + qq + 1 by omega, eG]; omega)
        (Or.inl ⟨by omega, rfl⟩) (by rw [eG, eG]; by_cases h : 2 * r = D <;> omega) m hm
      rw [eG] at this
      exact this
  | true =>
    simp only [ite_true] at hb ⊢
    have hb' : D < 2 * r ∨ (2 * r = D ∧ qq % 2 = 1) := by
      simp at hb; exact hb
    have ed : ((10 * n + (qq + 1) : Nat) : Int) = 10 * n + qq + 1 := by push_cast; omega
    rw [ed, eG]
    constructor
    · unfold rt; cases ev <;> simp <;> omega
    · intro m hm
      have := cr_two (X := 20 * c * N) (Hlo := 10 * N) (Hhi := 10 * N) (ev := ev) (m0 := 10 * n + qq)
        (d := 10 * n + qq + 1) (o := 10 * n + qq + 0) hG (by omega) (by omega)
        (by rw [show (10 * n + qq : Int) = 10 * n + qq + 0 by omega, eG]; omega)
        (by rw [eG]; omega)
        (Or.inr ⟨rfl, by omega⟩) (by rw [eG, eG]; omega) m hm
      rw [eG] at this
      exact this

end Binade

/-! ## Coarse and fine outcomes against the specification -/

section Outcomes

variable {c : Nat} {q k : Int} {N D : Nat}

/-- A coarse outcome: the decimal `d0` on the grid `10^(k+1)` is the only point of that grid in
    the interval, so after stripping its trailing zeros it is shortest and correctly
    rounded. -/
theorem coarse_spec (hNDr : pow2 q * D = N * pow10 (k + 1)) (hD : 0 < D) (d0 : Nat)
    (hd0 : 1 ≤ d0) (hbig : d0 < 10 ^ 64)
    (huniq : ∀ m : Int,
      rt (20 * c * N) (10 * N) (10 * N) (c % 2 == 0) (20 * D * m) = true ↔ m = d0) :
    Shortest c q false (stripZeros 64 d0 (k + 1)).1 (stripZeros 64 d0 (k + 1)).2 ∧
      CorrectlyRounded c q false (stripZeros 64 d0 (k + 1)).1 (stripZeros 64 d0 (k + 1)).2 := by
  obtain ⟨j, hk, hd, hnz⟩ := stripZeros_spec 64 d0 (k + 1)
  generalize stripZeros 64 d0 (k + 1) = p at hk hd hnz ⊢
  obtain ⟨e, k'⟩ := p
  simp only at hk hd hnz ⊢
  have hnz' := hnz (by omega) hbig
  have hpos : 0 < 10 ^ j := Nat.pow_pos (by decide)
  rw [hk, show k + 1 + (j : Int) = k + ((j + 1 : Nat) : Int) by omega,
    shortest_iff hNDr hD, correctlyRounded_iff hNDr hD]
  simp only [Bool.false_eq_true, ite_false]
  have eg : ∀ m : Nat, (2 * D * 10 ^ (j + 1) * m : Int) = 20 * D * ((10 ^ j * m : Nat) : Int) := by
    intro m; push_cast; rw [Int.pow_succ]; grind
  have eg2 : ∀ m : Nat,
      (2 * D * 10 ^ (j + 1 + 1) * m : Int) = 20 * D * ((10 ^ j * (10 * m) : Nat) : Int) := by
    intro m; push_cast; rw [Int.pow_succ, Int.pow_succ]; grind
  refine ⟨⟨?_, ?_⟩, ?_⟩
  · rw [eg, (huniq _).mpr (by rw [hd, Nat.mul_comm])]
  · intro m
    rw [eg2]
    apply Bool.eq_false_iff.mpr
    intro h
    have h1 : ((10 ^ j * (10 * m) : Nat) : Int) = ((e * 10 ^ j : Nat) : Int) := by
      rw [(huniq _).mp h, hd]
    have h2 : 10 ^ j * (10 * m) = 10 ^ j * e := by rw [Nat.mul_comm (10 ^ j) e]; exact_mod_cast h1
    have := Nat.eq_of_mul_eq_mul_left hpos h2
    omega
  · intro m hm
    rw [eg] at hm
    have h1 : ((10 ^ j * m : Nat) : Int) = ((e * 10 ^ j : Nat) : Int) := by
      rw [(huniq _).mp hm, hd]
    have h2 : 10 ^ j * m = 10 ^ j * e := by rw [Nat.mul_comm (10 ^ j) e]; exact_mod_cast h1
    have := Nat.eq_of_mul_eq_mul_left hpos h2
    subst this
    exact ⟨Nat.le_refl _, fun _ => Or.inl rfl⟩

/-- A fine outcome: the decimal `d` on the grid `10^k` round-trips, no point of the grid
    `10^(k+1)` does, and `d` is the nearest point of its grid in the interval. -/
theorem fine_spec (hNDr : pow2 q * D = N * pow10 (k + 1)) (hD : 0 < D) (d : Nat)
    (hd : d % 10 ≠ 0)
    (hrt : rt (20 * c * N) (10 * N) (10 * N) (c % 2 == 0) (2 * D * d) = true)
    (hno : ∀ m : Int, rt (20 * c * N) (10 * N) (10 * N) (c % 2 == 0) (20 * D * m) = false)
    (hcr : ∀ m : Int, rt (20 * c * N) (10 * N) (10 * N) (c % 2 == 0) (2 * D * m) = true →
      (2 * D * d - 20 * c * N : Int).natAbs ≤ (2 * D * m - 20 * c * N : Int).natAbs ∧
        ((2 * D * d - 20 * c * N : Int).natAbs = (2 * D * m - 20 * c * N : Int).natAbs →
          m = d ∨ (d : Int) % 2 = 0)) :
    Shortest c q false (stripZeros 64 d k).1 (stripZeros 64 d k).2 ∧
      CorrectlyRounded c q false (stripZeros 64 d k).1 (stripZeros 64 d k).2 := by
  rw [show (64 : Nat) = 63 + 1 from rfl, stripZeros_of_mod hd]
  simp only
  rw [show k = k + ((0 : Nat) : Int) by simp, shortest_iff hNDr hD, correctlyRounded_iff hNDr hD]
  simp only [Bool.false_eq_true, ite_false]
  have e0 : ∀ m : Nat, (2 * D * 10 ^ 0 * m : Int) = 2 * D * (m : Int) := by intro m; simp
  have e1 : ∀ m : Nat, (2 * D * 10 ^ (0 + 1) * m : Int) = 20 * D * (m : Int) := by
    intro m; simp; grind
  refine ⟨⟨by rw [e0]; exact hrt, fun m => by rw [e1]; exact hno m⟩, ?_⟩
  intro m hm
  rw [e0] at hm
  rw [e0, e0]
  have := hcr m hm
  refine ⟨this.1, fun h => ?_⟩
  rcases this.2 h with h | h
  · exact Or.inl (by exact_mod_cast h)
  · exact Or.inr (by omega)

end Outcomes

/-- **The regular path, one binade.** If `10^k ≤ 2^q < 10^(k+1)` and zmij's outcome equals
    `specOut` (what the checker establishes), the decimal zmij prints is shortest and correctly
    rounded: a coarse outcome `s · 10^(k+1)` and a fine outcome `s · 10^k` alike, after
    stripping trailing zeros. -/
theorem regular_spec {c : Nat} {q k : Int} {N D : Nat} (hNDr : pow2 q * D = N * pow10 (k + 1))
    (hN : N < D) (h10 : D ≤ 10 * N) (h1 : D = 10 * N → N = 1) (hc : 1 ≤ c)
    (hbig : c * N / D < 10 ^ 63)
    (hok : (specOut N D (c * N % D) (c % 2 == 0)).ok = true) :
    ((specOut N D (c * N % D) (c % 2 == 0)).fine = false → ∀ s : Nat,
        (s : Int) * 10 = 10 * ((c * N / D : Nat) : Int) + (specOut N D (c * N % D) (c % 2 == 0)).off →
        Shortest c q false (stripZeros 64 s (k + 1)).1 (stripZeros 64 s (k + 1)).2 ∧
          CorrectlyRounded c q false (stripZeros 64 s (k + 1)).1 (stripZeros 64 s (k + 1)).2) ∧
    ((specOut N D (c * N % D) (c % 2 == 0)).fine = true → ∀ s : Nat,
        (s : Int) = 10 * ((c * N / D : Nat) : Int) + (specOut N D (c * N % D) (c % 2 == 0)).off →
        Shortest c q false (stripZeros 64 s k).1 (stripZeros 64 s k).2 ∧
          CorrectlyRounded c q false (stripZeros 64 s k).1 (stripZeros 64 s k).2) := by
  have hdm := Nat.div_add_mod (c * N) D
  generalize hn : c * N / D = n at *
  generalize hy : c * N % D = y at *
  have hND : c * N = n * D + y := by rw [Nat.mul_comm n D]; omega
  have hyD : y < D := by rw [← hy]; exact Nat.mod_lt _ (by omega)
  have hD : 0 < D := by omega
  have hcN : N ≤ c * N := Nat.le_mul_of_pos_left N hc
  have hlow := reg_lower hND (c % 2 == 0)
  have hup := reg_upper hND hyD (c % 2 == 0)
  have htwo := reg_two hND hyD hN (c % 2 == 0)
  unfold specOut at hok ⊢
  cases hl : (Nat.blt (2 * y) N || (Nat.beq (2 * y) N && (c % 2 == 0))) with
  | true =>
    simp only [hl, ite_true, Out.ok] at hok ⊢
    refine ⟨fun _ s hs => ?_, fun h => absurd h (by decide)⟩
    have hsn : s = n := by omega
    subst hsn
    have hs1 : 1 ≤ s := by
      rcases Nat.eq_zero_or_pos s with h | h
      · subst h; simp at hl; omega
      · exact h
    refine coarse_spec hNDr hD s hs1 (by omega) (fun m => ⟨fun hm => ?_, fun hm => ?_⟩)
    · rcases htwo m hm with h | h
      · exact h
      · rw [h, hup] at hm
        simp at hl hm; omega
    · rw [hm, hlow, hl]
  | false =>
    cases hu : (Nat.blt (2 * (D - y)) N || (Nat.beq (2 * (D - y)) N && (c % 2 == 0))) with
    | true =>
      simp only [hl, hu, ite_true, Bool.false_eq_true, ite_false, Out.ok] at hok ⊢
      refine ⟨fun _ s hs => ?_, fun h => absurd h (by decide)⟩
      have hsn : s = n + 1 := by omega
      subst hsn
      refine coarse_spec hNDr hD (n + 1) (by omega) (by omega) (fun m => ⟨fun hm => ?_, fun hm => ?_⟩)
      · rcases htwo m hm with h | h
        · rw [h, hlow, hl] at hm; exact absurd hm (by decide)
        · rw [h]; push_cast; rfl
      · rw [hm, show (((n + 1 : Nat) : Int)) = (n : Int) + 1 by push_cast; rfl, hup, hu]
    | false =>
      simp only [hl, hu, Bool.false_eq_true, ite_false, Out.ok] at hok ⊢
      refine ⟨fun h => absurd h (by decide), fun _ s hs => ?_⟩
      generalize hb : (Nat.blt D (2 * (10 * y % D)) ||
        (Nat.beq (2 * (10 * y % D)) D && 10 * y / D % 2 == 1)) = b at hok hs
      have hf := reg_fine hND hyD hN h10 h1 (c % 2 == 0) hl hu b hb.symm
      generalize (10 * y / D + if b = true then 1 else 0) = t at hf hok hs
      simp at hok
      have hst : s = 10 * n + t := by omega
      subst hst
      refine fine_spec hNDr hD (10 * n + t) (by omega) hf.1 (fun m => ?_) hf.2
      apply Bool.eq_false_iff.mpr
      intro hm
      rcases htwo m hm with h | h
      · rw [h, hlow, hl] at hm; exact absurd hm (by decide)
      · rw [h, hup, hu] at hm; exact absurd hm (by decide)

end Floatproof
