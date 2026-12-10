import Floatproof.Checker

/-!
# What the checker proves

`checkBinade_sound`: if `checkBinade r lo hi hits = true` then for every significand
`sig ∈ [lo, hi]`, zmij's outcome (`Params.modelOut` at `v = Q − n·2^F`) equals the
specification's outcome (`specOut` at the residue `y = sig·N mod D`), and a fine outcome has its
digit in `1..9`.
-/

namespace Floatproof

/-! ### Loops -/

theorem allNat_succ (f : Nat → Bool) (a n : Nat) :
    allNat f a (n + 1) = (f a && allNat f (a + 1) n) := rfl

theorem allNat_spec (f : Nat → Bool) :
    ∀ n a, allNat f a n = true → ∀ i, a ≤ i → i < a + n → f i = true := by
  intro n
  induction n with
  | zero => intro a _ i h1 h2; omega
  | succ n ih =>
    intro a h i h1 h2
    rw [allNat_succ, Bool.and_eq_true] at h
    by_cases hi : i = a
    · subst hi; exact h.1
    · exact ih (a + 1) h.2 i (by omega) (by omega)

theorem allInt_spec (f : Int → Bool) (a b : Int) (h : allInt f a b = true) :
    ∀ v, a ≤ v → v ≤ b → f v = true := by
  intro v h1 h2
  have := allNat_spec _ _ _ h (v - a).toNat (by omega) (by omega)
  rwa [show a + ((v - a).toNat : Int) = v by omega] at this

theorem all_bool {g : Bool → Bool} (h : [false, true].all g = true) (e : Bool) : g e = true := by
  simp only [List.all_cons, List.all_nil, Bool.and_true, Bool.and_eq_true] at h
  cases e
  · exact h.1
  · exact h.2

theorem Out.eq_of_eqb {a b : Out} (h : a.eqb b = true) : a = b := by
  cases a; cases b
  simp only [Out.eqb, Bool.and_eq_true, beq_iff_eq] at h
  rw [h.1, h.2]

/-! ### Where `v` lies -/

/-- zmij's `Q = ⌊sig·M / 2^S⌋` minus `n·2^F`, with `n = ⌊sig·N / D⌋`. -/
def Params.v (P : Params) (sig : Nat) : Int :=
  (((sig * P.M) >>> P.S : Nat) : Int) - ((sig * P.N / P.D * 2 ^ P.F : Nat) : Int)

theorem Params.v_eq (P : Params) (hD : 0 < P.D) (sig : Nat) :
    P.v sig = (((sig * P.N % P.D * 2 ^ (P.F + P.S) : Nat) : Int) - (sig : Int) * P.K) /
      ((P.D * 2 ^ P.S : Nat) : Int) := by
  have hTS : 0 < 2 ^ P.S := Nat.two_pow_pos P.S
  have hq1 : sig * P.M / 2 ^ P.S * 2 ^ P.S ≤ sig * P.M := Nat.div_mul_le_self _ _
  have hq2 : sig * P.M < (sig * P.M / 2 ^ P.S + 1) * 2 ^ P.S := by
    have := Nat.lt_mul_div_succ (sig * P.M) hTS; rw [Nat.mul_comm (2 ^ P.S)] at this; exact this
  have hsplit := Nat.div_add_mod (sig * P.N) P.D
  simp only [Params.v, Params.K, Nat.shiftRight_eq_div_pow]
  generalize sig * P.M / 2 ^ P.S = Q at hq1 hq2 ⊢
  generalize sig * P.N / P.D = n at hsplit ⊢
  generalize sig * P.N % P.D = y at hsplit ⊢
  rw [Nat.pow_add]
  generalize 2 ^ P.S = TS at hTS hq1 hq2 ⊢
  generalize 2 ^ P.F = TF
  have hDTS : (0 : Int) < ((P.D * TS : Nat) : Int) := by
    have := Nat.mul_pos hD hTS; omega
  symm
  rw [Int.ediv_eq_iff_of_pos hDTS]
  have e0 : (sig : Int) * P.N = (P.D : Int) * n + y := by exact_mod_cast hsplit.symm
  have c1 : (Q : Int) * TS ≤ (sig : Int) * P.M := by exact_mod_cast hq1
  have c2 : (sig : Int) * P.M < ((Q : Int) + 1) * TS := by exact_mod_cast hq2
  have hD0 : (0 : Int) < P.D := by omega
  have m1 := Int.mul_le_mul_of_nonneg_right c1 (Int.le_of_lt hD0)
  have m2 := Int.mul_lt_mul_of_pos_right c2 hD0
  push_cast
  -- canonical atoms: A1 = Q·TS·D, A2 = sig·M·D, A3 = D·n·TF·TS, A4 = y·TF·TS, A5 = D·TS
  have e1 : (sig : Int) * ((P.N : Int) * (TF * TS) - (P.M : Int) * P.D) =
      (P.D : Int) * n * TF * TS + y * TF * TS - (sig : Int) * P.M * P.D := by
    have : (sig : Int) * ((P.N : Int) * (TF * TS)) = ((sig : Int) * P.N) * (TF * TS) := by grind
    rw [Int.mul_sub, this, e0]; grind
  have e2 : ((Q : Int) - n * TF) * (P.D * TS) = Q * TS * P.D - P.D * n * TF * TS := by grind
  have e3 : ((Q : Int) + 1) * TS * P.D = Q * TS * P.D + P.D * TS := by grind
  have e4 : (y : Int) * (TF * TS) = y * TF * TS := by grind
  rw [e1, e2, e4]
  constructor <;> omega

theorem kmin_le (lo hi sig : Nat) (K : Int) (h1 : lo ≤ sig) (h2 : sig ≤ hi) :
    min ((lo : Int) * K) ((hi : Int) * K) ≤ (sig : Int) * K ∧
      (sig : Int) * K ≤ max ((lo : Int) * K) ((hi : Int) * K) := by
  have h1' : (lo : Int) ≤ sig := by omega
  have h2' : (sig : Int) ≤ hi := by omega
  rcases Int.le_total 0 K with hk | hk
  · have := Int.mul_le_mul_of_nonneg_right h1' hk
    have := Int.mul_le_mul_of_nonneg_right h2' hk; omega
  · have := Int.mul_le_mul_of_nonpos_right h1' hk
    have := Int.mul_le_mul_of_nonpos_right h2' hk; omega

/-- `v` lies between the bounds the checker computes for its residue. -/
theorem Params.v_bounds (P : Params) (hD : 0 < P.D) (sig : Nat) {kmin kmax : Int}
    (hk1 : kmin ≤ (sig : Int) * P.K) (hk2 : (sig : Int) * P.K ≤ kmax) :
    P.vLo kmax (sig * P.N % P.D) ≤ P.v sig ∧ P.v sig ≤ P.vHi kmin (sig * P.N % P.D) := by
  have hd : (0 : Int) < ((P.D * 2 ^ P.S : Nat) : Int) := by
    have := Nat.mul_pos hD (Nat.two_pow_pos P.S); omega
  rw [P.v_eq hD]
  exact ⟨Int.ediv_le_ediv hd (by omega), Int.ediv_le_ediv hd (by omega)⟩

theorem Params.vLo_mono (P : Params) (kmax : Int) {y1 y2 : Nat} (h : y1 ≤ y2) :
    P.vLo kmax y1 ≤ P.vLo kmax y2 := by
  have hd : (0 : Int) ≤ ((P.D * 2 ^ P.S : Nat) : Int) := by omega
  unfold Params.vLo
  rcases Int.lt_or_eq_of_le hd with hd | hd
  · apply Int.ediv_le_ediv hd
    have := Nat.mul_le_mul_right (2 ^ (P.F + P.S)) h; omega
  · rw [← hd]; simp

theorem Params.vHi_mono (P : Params) (kmin : Int) {y1 y2 : Nat} (h : y1 ≤ y2) :
    P.vHi kmin y1 ≤ P.vHi kmin y2 := by
  have hd : (0 : Int) ≤ ((P.D * 2 ^ P.S : Nat) : Int) := by omega
  unfold Params.vHi
  rcases Int.lt_or_eq_of_le hd with hd | hd
  · apply Int.ediv_le_ediv hd
    have := Nat.mul_le_mul_right (2 ^ (P.F + P.S)) h; omega
  · rw [← hd]; simp

/-! ### zmij's outcome is monotone in `v` -/

/-- The outcome of a decision triple at block `w`. -/
def outOf (w : Int) (d : Bool × Bool × Nat) : Out :=
  if d.1 || d.2.1 then ⟨false, 10 * (w + if d.1 then 1 else 0)⟩ else ⟨true, 10 * w + d.2.2⟩

theorem Params.modelOut_eq (P : Params) (v : Int) (even : Bool) :
    P.modelOut v even = outOf (v / (2 ^ P.F : Nat)) (P.decide (v % (2 ^ P.F : Nat)).toNat even) := by
  unfold Params.modelOut outOf
  rfl

theorem outOf_const {w : Int} {u1 d1 u d u2 d2 : Bool} {g1 g g2 : Nat}
    (hu1 : u1 = true → u = true) (hu2 : u = true → u2 = true)
    (hd2 : d2 = true → d = true) (hd1 : d = true → d1 = true)
    (hg1 : g1 ≤ g) (hg2 : g ≤ g2)
    (h : outOf w (u1, d1, g1) = outOf w (u2, d2, g2)) :
    outOf w (u, d, g) = outOf w (u1, d1, g1) := by
  cases u1 <;> cases d1 <;> cases u <;> cases d <;> cases u2 <;> cases d2 <;>
    simp_all [outOf] <;> omega

theorem Params.decide_mono (P : Params) (hP : P.shapeOK = true) (even : Bool) {f1 f2 : Nat}
    (h : f1 ≤ f2) :
    ((P.decide f1 even).1 = true → (P.decide f2 even).1 = true) ∧
    ((P.decide f2 even).2.1 = true → (P.decide f1 even).2.1 = true) ∧
    (P.decide f1 even).2.2 ≤ (P.decide f2 even).2.2 := by
  simp only [Params.shapeOK, Bool.and_eq_true, Nat.ble_eq, Nat.blt_eq, Bool.or_eq_true,
    beq_iff_eq] at hP
  obtain ⟨⟨⟨⟨⟨⟨⟨_, _⟩, _⟩, _⟩, hs0⟩, _⟩, hlo⟩, hhi⟩ := hP
  simp only [Params.decide, Nat.ble_eq, Nat.blt_eq]
  refine ⟨fun h1 => by omega, fun h1 => by omega, ?_⟩
  rw [Nat.shiftRight_eq_div_pow] at hlo hhi
  simp only [Nat.shiftRight_eq_div_pow]
  have mono : ∀ a b : Nat, a ≤ b → (a * 10 + P.bias) / 2 ^ P.F ≤ (b * 10 + P.bias) / 2 ^ P.F :=
    fun a b hab => Nat.div_le_div_right (by omega)
  by_cases e1 : f1 = P.special <;> by_cases e2 : f2 = P.special <;> simp only [e1, e2, ite_true, ite_false]
  · exact Nat.le_refl _
  · have := mono (P.special + 1) f2 (by omega); omega
  · have := mono f1 (P.special - 1) (by omega); omega
  · exact mono f1 f2 h

theorem Params.modelOut_const (P : Params) (hP : P.shapeOK = true) (even : Bool) {v1 v v2 : Int}
    (h1 : v1 ≤ v) (h2 : v ≤ v2) (hw : v1 / (2 ^ P.F : Nat) = v2 / (2 ^ P.F : Nat))
    (h : P.modelOut v1 even = P.modelOut v2 even) : P.modelOut v even = P.modelOut v1 even := by
  have hT : (0 : Int) < ((2 ^ P.F : Nat) : Int) := by have := Nat.two_pow_pos P.F; omega
  have q1 : v1 / (2 ^ P.F : Nat) ≤ v / (2 ^ P.F : Nat) := Int.ediv_le_ediv hT h1
  have q2 : v / (2 ^ P.F : Nat) ≤ v2 / (2 ^ P.F : Nat) := Int.ediv_le_ediv hT h2
  have hwv : v / (2 ^ P.F : Nat) = v1 / (2 ^ P.F : Nat) := by omega
  simp only [P.modelOut_eq] at h ⊢
  rw [hwv]
  rw [← hw] at h
  have r1 := Int.emod_def v1 ((2 ^ P.F : Nat) : Int)
  have r := Int.emod_def v ((2 ^ P.F : Nat) : Int)
  have r2 := Int.emod_def v2 ((2 ^ P.F : Nat) : Int)
  have n1 := Int.emod_nonneg v1 (Int.ne_of_gt hT)
  have n := Int.emod_nonneg v (Int.ne_of_gt hT)
  have f1 : (v1 % (2 ^ P.F : Nat)).toNat ≤ (v % (2 ^ P.F : Nat)).toNat := by
    rw [hwv] at r; omega
  have f2 : (v % (2 ^ P.F : Nat)).toNat ≤ (v2 % (2 ^ P.F : Nat)).toNat := by
    rw [hwv, hw] at r; rw [hw] at r1; omega
  obtain ⟨a1, b1, c1⟩ := P.decide_mono hP even f1
  obtain ⟨a2, b2, c2⟩ := P.decide_mono hP even f2
  exact outOf_const a1 a2 b2 b1 c1 c2 h

/-! ### The specification's outcome is monotone in `y` -/

def specOf (lower upper : Bool) (t : Nat) : Out :=
  if lower then ⟨false, 0⟩ else if upper then ⟨false, 10⟩ else ⟨true, (t : Int)⟩

def lowerB (N y : Nat) (even : Bool) : Bool := Nat.blt (2 * y) N || (Nat.beq (2 * y) N && even)
def upperB (N D y : Nat) (even : Bool) : Bool :=
  Nat.blt (2 * (D - y)) N || (Nat.beq (2 * (D - y)) N && even)
/-- The nearest integer to `10·y/D`, ties to even. -/
def roundT (D y : Nat) : Nat :=
  10 * y / D + (if Nat.blt D (2 * (10 * y % D)) || (Nat.beq (2 * (10 * y % D)) D && 10 * y / D % 2 == 1)
    then 1 else 0)

theorem specOut_eq (N D y : Nat) (even : Bool) :
    specOut N D y even = specOf (lowerB N y even) (upperB N D y even) (roundT D y) := rfl

theorem lowerB_anti {N y1 y2 : Nat} (e : Bool) (h : y1 ≤ y2) (h2 : lowerB N y2 e = true) :
    lowerB N y1 e = true := by
  cases e <;> simp only [lowerB, Bool.or_eq_true, Nat.blt_eq, Nat.beq_eq,
    Bool.and_true, Bool.and_false, Bool.or_false] at h2 ⊢ <;> omega

theorem upperB_mono {N D y1 y2 : Nat} (e : Bool) (h : y1 ≤ y2) (h1 : upperB N D y1 e = true) :
    upperB N D y2 e = true := by
  cases e <;> simp only [upperB, Bool.or_eq_true, Nat.blt_eq, Nat.beq_eq,
    Bool.and_true, Bool.and_false, Bool.or_false] at h1 ⊢ <;> omega

theorem roundT_mono {D y1 y2 : Nat} (hD : 0 < D) (h : y1 ≤ y2) : roundT D y1 ≤ roundT D y2 := by
  unfold roundT
  have q := Nat.div_le_div_right (c := D) (Nat.mul_le_mul_left 10 h)
  have e1 := Nat.div_add_mod (10 * y1) D
  have e2 := Nat.div_add_mod (10 * y2) D
  have m1 := Nat.mod_lt (10 * y1) hD
  have m2 := Nat.mod_lt (10 * y2) hD
  generalize 10 * y1 / D = q1 at *
  generalize 10 * y2 / D = q2 at *
  generalize 10 * y1 % D = r1 at *
  generalize 10 * y2 % D = r2 at *
  rcases Nat.lt_or_eq_of_le q with hq | hq
  · split <;> split <;> omega
  · subst hq
    have : r1 ≤ r2 := by
      have := Nat.mul_le_mul_left 10 h; omega
    generalize (q1 % 2 == 1) = b
    cases b <;> simp only [Bool.or_eq_true, Nat.blt_eq, Nat.beq_eq,
      Bool.and_true, Bool.and_false, Bool.or_false] <;> split <;> split <;> omega

theorem specOf_const {l1 u1 l u l2 u2 : Bool} {t1 t t2 : Nat}
    (hl2 : l2 = true → l = true) (hl : l = true → l1 = true)
    (hu1 : u1 = true → u = true) (hu : u = true → u2 = true)
    (ht1 : t1 ≤ t) (ht2 : t ≤ t2)
    (h : specOf l1 u1 t1 = specOf l2 u2 t2) : specOf l u t = specOf l1 u1 t1 := by
  cases l1 <;> cases u1 <;> cases l <;> cases u <;> cases l2 <;> cases u2 <;>
    simp_all [specOf] <;> omega

theorem specOut_const {N D : Nat} (hD : 0 < D) (e : Bool) {y1 y y2 : Nat} (h1 : y1 ≤ y) (h2 : y ≤ y2)
    (h : specOut N D y1 e = specOut N D y2 e) : specOut N D y e = specOut N D y1 e := by
  rw [specOut_eq] at h ⊢; rw [specOut_eq] at h
  exact specOf_const (lowerB_anti e h2) (lowerB_anti e h1) (upperB_mono e h1) (upperB_mono e h2)
    (roundT_mono hD h1) (roundT_mono hD h2) h

/-! ### Tiles -/

/-- Every significand in `[lo, hi]` with residue `y` is settled. -/
def Params.Good (P : Params) (lo hi y : Nat) : Prop :=
  ∀ sig, lo ≤ sig → sig ≤ hi → sig * P.N % P.D = y →
    P.modelOut (P.v sig) (sig % 2 == 0) = specOut P.N P.D y (sig % 2 == 0) ∧
      (specOut P.N P.D y (sig % 2 == 0)).ok = true

/-- The standing assumptions of a binade's tiles. -/
structure Params.Setup (P : Params) (lo hi : Nat) (kmin kmax : Int) : Prop where
  hD : 0 < P.D
  shape : P.shapeOK = true
  hk : ∀ sig, lo ≤ sig → sig ≤ hi → kmin ≤ (sig : Int) * P.K ∧ (sig : Int) * P.K ≤ kmax

theorem Params.gapOK_sound (P : Params) {lo hi : Nat} {kmin kmax : Int}
    (hs : P.Setup lo hi kmin kmax) {yA yB : Nat} (h : P.gapOK kmin kmax yA yB = true) :
    ∀ y, yA ≤ y → y ≤ yB → P.Good lo hi y := by
  intro y h1 h2 sig hl hh hy
  simp only [Params.gapOK, Bool.and_eq_true, beq_iff_eq] at h
  obtain ⟨hw, hall⟩ := h
  have he := all_bool hall (sig % 2 == 0)
  simp only [Bool.and_eq_true] at he
  obtain ⟨⟨⟨e1, e2⟩, e3⟩, hok⟩ := he
  have e1 := Out.eq_of_eqb e1
  have e2 := Out.eq_of_eqb e2
  have e3 := Out.eq_of_eqb e3
  obtain ⟨k1, k2⟩ := hs.hk sig hl hh
  obtain ⟨v1, v2⟩ := P.v_bounds hs.hD sig k1 k2
  rw [hy] at v1 v2
  have va := P.vLo_mono kmax h1
  have vb := P.vHi_mono kmin h2
  have hm := P.modelOut_const hs.shape (sig % 2 == 0) (Int.le_trans va v1) (Int.le_trans v2 vb) hw e1
  have hsp := specOut_const hs.hD (sig % 2 == 0) h1 h2 (e2.symm.trans e3)
  refine ⟨by rw [hm, hsp, e2], by rw [hsp, ← e2]; exact hok⟩

theorem Params.residuesOK_sound (P : Params) {lo hi : Nat} {kmin kmax : Int}
    (hs : P.Setup lo hi kmin kmax) {ylo yhi : Nat} (h : P.residuesOK kmin kmax ylo yhi = true) :
    ∀ y, ylo ≤ y → y ≤ yhi → P.Good lo hi y := by
  intro y h1 h2 sig hl hh hy
  have hyy := allNat_spec _ _ _ h y h1 (by omega)
  have he := all_bool hyy (sig % 2 == 0)
  simp only [Bool.and_eq_true] at he
  obtain ⟨hok, hv⟩ := he
  obtain ⟨k1, k2⟩ := hs.hk sig hl hh
  obtain ⟨v1, v2⟩ := P.v_bounds hs.hD sig k1 k2
  rw [hy] at v1 v2
  exact ⟨Out.eq_of_eqb (allInt_spec _ _ _ hv _ v1 v2), hok⟩

theorem Params.sigOK_sound (P : Params) {sig : Nat} (h : P.sigOK sig = true) :
    P.modelOut (P.v sig) (sig % 2 == 0) = specOut P.N P.D (sig * P.N % P.D) (sig % 2 == 0) ∧
      (specOut P.N P.D (sig * P.N % P.D) (sig % 2 == 0)).ok = true := by
  simp only [Params.sigOK, Bool.and_eq_true] at h
  exact ⟨Out.eq_of_eqb h.2, h.1⟩

theorem Params.sigsOK_sound (P : Params) {lo hi : Nat} {kmin kmax : Int}
    (hs : P.Setup lo hi kmin kmax) {hits : List Nat} (hsort : sortedLt hits = true)
    (hlohi : lo ≤ hi + 1) {ylo yhi : Nat} (hyy : ylo ≤ yhi + 1)
    (h : P.sigsOK lo hi hits ylo yhi = true) :
    ∀ y, ylo ≤ y → y ≤ yhi → P.Good lo hi y := by
  intro y h1 h2 sig hl hh hy
  have hyD : yhi < P.D := by
    simp only [Params.sigsOK, Bool.and_eq_true, Nat.blt_eq] at h; exact h.1.1
  simp only [Params.sigsOK, Bool.and_eq_true, beq_iff_eq, List.all_eq_true] at h
  obtain ⟨⟨_, hcnt⟩, hall⟩ := h
  rw [floorSum_eq _ _ _ _ _ hs.hD (Nat.le_refl _), floorSum_eq _ _ _ _ _ hs.hD (Nat.le_refl _),
    fsum_window _ _ _ _ _ _ hs.hD hyy hyD] at hcnt
  have hnd : (hits.filter (inWindow P.N P.D ylo yhi)).Nodup :=
    ((sortedLt_pairwise _ hsort).filter _).imp (fun h => Nat.ne_of_lt h)
  have hmem := mem_of_countP (inWindow P.N P.D ylo yhi) lo (hi + 1 - lo)
    (hits.filter (inWindow P.N P.D ylo yhi)) hnd (by
      intro x hx
      have := hall x hx
      simp only [Nat.ble_eq] at this
      exact ⟨this.1.1, by omega, (List.mem_filter.mp hx).2⟩)
    (by omega) sig hl (by omega) (by simp only [inWindow, Bool.and_eq_true, decide_eq_true_eq]; omega)
  rw [← hy]
  exact P.sigOK_sound (hall sig hmem).2

theorem Params.windowOK_sound (P : Params) {lo hi : Nat} {kmin kmax : Int}
    (hs : P.Setup lo hi kmin kmax) {hits : List Nat} (hsort : sortedLt hits = true)
    (hlohi : lo ≤ hi + 1) {ylo yhi : Nat} (hyy : ylo ≤ yhi)
    (h : P.windowOK lo hi hits kmin kmax ylo yhi = true) :
    ∀ y, ylo ≤ y → y ≤ yhi → P.Good lo hi y := by
  simp only [Params.windowOK, Bool.or_eq_true, Bool.and_eq_true] at h
  rcases h with h | h
  · exact P.residuesOK_sound hs h.2
  · exact P.sigsOK_sound hs hsort hlohi (by omega) h

theorem Params.walk_sound (P : Params) {lo hi : Nat} {kmin kmax : Int}
    (hs : P.Setup lo hi kmin kmax) {hits : List Nat} (hsort : sortedLt hits = true)
    (hlohi : lo ≤ hi + 1) :
    ∀ (ws : List (Nat × Nat)) (cur : Nat), P.walk lo hi hits kmin kmax cur ws = true →
      ∀ y, cur ≤ y → y < P.D → P.Good lo hi y := by
  intro ws
  induction ws with
  | nil =>
    intro cur h y h1 h2
    simp only [Params.walk, Bool.or_eq_true, Nat.ble_eq] at h
    rcases h with h | h
    · omega
    · exact P.gapOK_sound hs h y h1 (by omega)
  | cons w ws ih =>
    intro cur h y h1 h2
    obtain ⟨a, b⟩ := w
    simp only [Params.walk, Bool.and_eq_true, Bool.or_eq_true, Nat.ble_eq, Nat.blt_eq] at h
    obtain ⟨⟨hg, hw⟩, hrest⟩ := h
    by_cases ya : y < a
    · rcases hg with hg | hg
      · omega
      · exact P.gapOK_sound hs hg y h1 (by omega)
    · by_cases yb : y ≤ b
      · rcases hw with hw | hw
        · omega
        · exact P.windowOK_sound hs hsort hlohi (by omega) hw y (by omega) yb
      · exact ih _ hrest y (by omega) h2

/-- **The checker is sound.** If `checkBinade r lo hi hits` holds, every significand in
    `[lo, hi]` gets the specification's outcome from zmij's arithmetic, with a digit in `1..9`
    when it is fine. -/
theorem checkBinade_sound (r : Regular) (lo hi : Nat) (hits : List Nat)
    (h : checkBinade r lo hi hits = true) (sig : Nat) (h1 : lo ≤ sig) (h2 : sig ≤ hi) :
    r.params.modelOut (r.params.v sig) (sig % 2 == 0) =
        specOut r.params.N r.params.D (sig * r.params.N % r.params.D) (sig % 2 == 0) ∧
      (specOut r.params.N r.params.D (sig * r.params.N % r.params.D) (sig % 2 == 0)).ok = true := by
  simp only [checkBinade, Bool.and_eq_true, Nat.ble_eq] at h
  obtain ⟨⟨⟨⟨⟨_, hshape⟩, _⟩, hlh⟩, hsort⟩, hwalk⟩ := h
  have hD : 0 < r.params.D := by
    have := hshape
    simp only [Params.shapeOK, Bool.and_eq_true, Nat.blt_eq] at this
    omega
  have hs : r.params.Setup lo hi _ _ := ⟨hD, hshape, fun s a b => kmin_le lo hi s _ a b⟩
  exact r.params.walk_sound hs hsort (by omega) _ 0 hwalk _ (Nat.zero_le _) (Nat.mod_lt _ hD)
    sig h1 h2 rfl

end Floatproof
