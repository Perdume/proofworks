import Checksum.Linear

/-!
# The field `GF(2^15)` for the BCH argument

ECMA-182's generator is divisible by `m₁ = x^15 + x + 1`, which is primitive: its root
`α` has order `n = 2^15 - 1 = 32767`. The remainders modulo `m₁` (numbers below `2^15`,
bit `i` the coefficient of `x^i`) therefore form the field `GF(2^15)`, and every nonzero
element is a power of `α`. This file builds that field from scratch:

* `mx u = α · u` is the `mulx` of `Spec.lean` for 15 bits and `m₁` (`α^15 = α + 1`), and
  `X k = α^k` is `k` such steps from `1`;
* two kernel computations walk `X 0, X 1, …, X (n - 1)`: `X n = 1` (`X_n`), no `X k` with
  `0 < k < n` is `1`, and every nonzero remainder is visited (`walk_ok`). So `α` has
  order exactly `n` (`X_mod_eq`) and every `u ≠ 0` is `X (log u)` (`X_log`);
* multiplication is `u · v = α^(log u) · v`, i.e. `mxs (log u) v`. With every element a
  power of `α`, the ring laws reduce to `mxs (a + b) = mxs a ∘ mxs b` and the
  XOR-linearity of `mx`; `F` is the resulting commutative ring of characteristic 2 in
  the form `grind` uses (`Lean.Grind.CommRing`, `Lean.Grind.IsCharP F 2`), and it has no
  zero divisors (`F.mul_eq_zero`).
-/

namespace Checksum.Gf

/-- `n = 2^15 - 1`, the order of `α`. -/
def n : Nat := 32767

/-- Multiplication by `α`, a root of `x^15 + x + 1`, on 15-bit remainders. -/
def mx (u : Nat) : Nat := ((u <<< 1) % 2 ^ 15) ^^^ (if u.testBit 14 then 3 else 0)

/-- `mxs k u = α^k · u`. -/
def mxs : Nat → Nat → Nat
  | 0, u => u
  | k + 1, u => mx (mxs k u)

/-- `X k = α^k`. -/
def X (k : Nat) : Nat := mxs k 1

theorem two_pow_15_pos : 0 < 2 ^ 15 := Nat.two_pow_pos 15

theorem mx_lt (u : Nat) : mx u < 2 ^ 15 := by
  unfold mx
  apply Nat.xor_lt_two_pow (Nat.mod_lt _ two_pow_15_pos)
  split
  · decide
  · exact two_pow_15_pos

theorem mxs_lt {u : Nat} (hu : u < 2 ^ 15) : ∀ k, mxs k u < 2 ^ 15
  | 0 => hu
  | _ + 1 => mx_lt _

theorem X_lt (k : Nat) : X k < 2 ^ 15 := mxs_lt (by decide) k

theorem mx_xor (a b : Nat) : mx (a ^^^ b) = mx a ^^^ mx b := by
  have hs : ((a ^^^ b) <<< 1) % 2 ^ 15 = ((a <<< 1) % 2 ^ 15) ^^^ ((b <<< 1) % 2 ^ 15) := by
    rw [Nat.shiftLeft_xor_distrib, Nat.xor_mod_two_pow]
  have hi : (if (a ^^^ b).testBit 14 then 3 else 0)
      = (if a.testBit 14 then 3 else 0) ^^^ (if b.testBit 14 then 3 else 0) := by
    rw [Nat.testBit_xor]
    cases a.testBit 14 <;> cases b.testBit 14 <;> decide
  unfold mx
  rw [hs, hi]
  generalize (a <<< 1) % 2 ^ 15 = A
  generalize (b <<< 1) % 2 ^ 15 = B
  generalize (if a.testBit 14 = true then 3 else 0) = P
  generalize (if b.testBit 14 = true then 3 else 0) = Q
  rw [Nat.xor_assoc, Nat.xor_assoc, ← Nat.xor_assoc B P Q, Nat.xor_comm B P,
    Nat.xor_assoc P B Q]

theorem mx_zero : mx 0 = 0 := by decide

theorem mxs_xor : ∀ k a b, mxs k (a ^^^ b) = mxs k a ^^^ mxs k b
  | 0, _, _ => rfl
  | k + 1, a, b => by simp only [mxs, mxs_xor k a b, mx_xor]

theorem mxs_zero : ∀ k, mxs k 0 = 0
  | 0 => rfl
  | k + 1 => by simp only [mxs, mxs_zero k, mx_zero]

/-- `α^(a+b) u = α^a (α^b u)`. -/
theorem mxs_add : ∀ a b u, mxs (a + b) u = mxs a (mxs b u)
  | 0, b, u => by simp [mxs]
  | a + 1, b, u => by
    rw [Nat.add_right_comm]
    simp only [mxs, mxs_add a b u]

theorem X_zero : X 0 = 1 := rfl

theorem X_add (a b : Nat) : X (a + b) = mxs a (X b) := mxs_add a b 1

/-- `α · u = 0` only for `u = 0`: bit 0 of `mx u` is the top bit of `u`, and if that is
clear `mx` is a plain shift. -/
theorem mx_eq_zero {u : Nat} (hu : u < 2 ^ 15) (h : mx u = 0) : u = 0 := by
  unfold mx at h
  cases h14 : u.testBit 14
  · simp only [h14, Bool.false_eq_true, ite_false, Nat.xor_zero] at h
    apply Nat.eq_of_testBit_eq
    intro i
    simp only [Nat.zero_testBit]
    by_cases hi : i < 14
    · have := congrArg (fun v => v.testBit (i + 1)) h
      simp only [Nat.testBit_mod_two_pow, Nat.testBit_shiftLeft, Nat.zero_testBit] at this
      have h1 : i + 1 < 15 := by omega
      have h2 : i + 1 ≥ 1 := by omega
      simp only [h1, h2, decide_true, Bool.true_and, Nat.add_sub_cancel] at this
      exact this
    · by_cases hi14 : i = 14
      · subst hi14; exact h14
      · apply Nat.testBit_lt_two_pow
        exact Nat.lt_of_lt_of_le hu (Nat.pow_le_pow_right (by decide) (by omega))
  · simp only [h14, ite_true] at h
    have := congrArg (fun v => v.testBit 0) h
    simp only [Nat.testBit_xor, Nat.testBit_mod_two_pow, Nat.testBit_shiftLeft,
      Nat.zero_testBit] at this
    simp at this

theorem mxs_eq_zero : ∀ k {u}, u < 2 ^ 15 → mxs k u = 0 → u = 0
  | 0, _, _, h => h
  | k + 1, _, hu, h => mxs_eq_zero k hu (mx_eq_zero (mxs_lt hu k) h)

theorem X_ne_zero (k : Nat) : X k ≠ 0 := fun h => absurd (mxs_eq_zero k (by decide) h) (by decide)

/-! ## Two kernel computations: the order of `α`, and that it generates everything -/

/-- `α^n = 1`. -/
theorem X_n : X n = 1 := by decide +kernel

/-- Walk `u = α^k` for `f` steps: `u` is never `1`, and the bitmask `m` collects every
`u`; at the end all of `1 .. 2^15 - 1` must have been seen. The test `u != 1` also makes
the kernel evaluate `u` at each step, so the walk runs in constant depth. -/
def walk : Nat → Nat → Nat → Bool
  | 0, _, m => (m ||| 1) == 2 ^ (2 ^ 15) - 1
  | f + 1, u, m => u != 1 && walk f (mx u) (m ||| (1 <<< u))

theorem walk_sound : ∀ f u m, walk f u m = true →
    (∀ i, i < f → mxs i u ≠ 1) ∧
      ∀ v, 0 < v → v < 2 ^ 15 → m.testBit v = true ∨ ∃ i, i < f ∧ mxs i u = v
  | 0, u, m, h => by
    refine ⟨fun i hi => absurd hi (by omega), fun v hv0 hv => Or.inl ?_⟩
    simp only [walk, beq_iff_eq] at h
    have := congrArg (fun x => x.testBit v) h
    simp only [Nat.testBit_or, Nat.testBit_two_pow_sub_one] at this
    have h1 : (1 : Nat).testBit v = false := by
      rw [show (1 : Nat) = 2 ^ 0 by rfl, Nat.testBit_two_pow]
      simp; omega
    rw [h1, Bool.or_false] at this
    simpa [hv] using this
  | f + 1, u, m, h => by
    simp only [walk, Bool.and_eq_true, bne_iff_ne, ne_eq] at h
    obtain ⟨hu1, hw⟩ := h
    obtain ⟨ih1, ih2⟩ := walk_sound f (mx u) _ hw
    have hstep : ∀ i, mxs i (mx u) = mxs (i + 1) u := fun i => by
      rw [mxs_add i 1 u]; rfl
    refine ⟨fun i hi => ?_, fun v hv0 hv => ?_⟩
    · cases i with
      | zero => exact hu1
      | succ i => rw [← hstep]; exact ih1 i (by omega)
    · rcases ih2 v hv0 hv with hb | ⟨i, hi, he⟩
      · simp only [Nat.testBit_or, Nat.one_shiftLeft, Nat.testBit_two_pow, Bool.or_eq_true,
          decide_eq_true_eq] at hb
        rcases hb with hb | hb
        · exact Or.inl hb
        · exact Or.inr ⟨0, by omega, hb⟩
      · exact Or.inr ⟨i + 1, by omega, by rw [← hstep]; exact he⟩

/-- The walk from `α^1` over `α^1 .. α^(n-1)`, with `α^0 = 1` already in the mask. -/
theorem walk_ok : walk (n - 1) 2 2 = true := by decide +kernel

theorem X_succ_eq (i : Nat) : X (i + 1) = mxs i 2 := by
  rw [X_add]; rfl

/-- No `α^k` with `0 < k < n` is `1`. -/
theorem X_ne_one {k : Nat} (h0 : 0 < k) (hk : k < n) : X k ≠ 1 := by
  obtain ⟨i, rfl⟩ : ∃ i, k = i + 1 := ⟨k - 1, by omega⟩
  rw [X_succ_eq]
  exact (walk_sound _ _ _ walk_ok).1 i (by unfold n at hk ⊢; omega)

/-- Every nonzero remainder is a power of `α`. -/
theorem X_surj {v : Nat} (h0 : 0 < v) (hv : v < 2 ^ 15) : ∃ k, k < n ∧ X k = v := by
  rcases (walk_sound _ _ _ walk_ok).2 v h0 hv with hb | ⟨i, hi, he⟩
  · have : v = 1 := by
      rw [show (2 : Nat) = 2 ^ 1 by rfl, Nat.testBit_two_pow] at hb
      simp at hb; omega
    exact ⟨0, by decide, this ▸ rfl⟩
  · exact ⟨i + 1, by unfold n at hi ⊢; omega, by rw [X_succ_eq]; exact he⟩

/-! ## Consequences: periodicity and injectivity -/

theorem mxs_n {u : Nat} (hu : u < 2 ^ 15) : mxs n u = u := by
  by_cases h0 : u = 0
  · subst h0; exact mxs_zero n
  · obtain ⟨k, _, rfl⟩ := X_surj (Nat.pos_of_ne_zero h0) hu
    rw [← X_add, Nat.add_comm, X_add, X_n]; rfl

theorem mxs_mod {u : Nat} (hu : u < 2 ^ 15) : ∀ q r, mxs (r + n * q) u = mxs r u
  | 0, r => by simp
  | q + 1, r => by
    rw [Nat.mul_succ, ← Nat.add_assoc, mxs_add, mxs_n hu, mxs_mod hu q r]

theorem mxs_mod_eq {u : Nat} (hu : u < 2 ^ 15) (k : Nat) : mxs k u = mxs (k % n) u := by
  conv => lhs; rw [← Nat.mod_add_div k n]
  exact mxs_mod hu _ _

theorem X_mod_eq (k : Nat) : X k = X (k % n) := mxs_mod_eq (by decide) k

theorem X_inj_lt {a b : Nat} (hab : a < b) (hb : b < n) (h : X a = X b) : False := by
  have h1 : X (n - b + b) = X (n - b + a) := by rw [X_add, X_add, h]
  rw [show n - b + b = n by omega, X_n] at h1
  exact X_ne_one (k := n - b + a) (by omega) (by omega) h1.symm

/-- `α^a = α^b` iff `a ≡ b (mod n)`. -/
theorem X_eq_iff (a b : Nat) : X a = X b ↔ a % n = b % n := by
  constructor
  · intro h
    rw [X_mod_eq a, X_mod_eq b] at h
    have ha : a % n < n := Nat.mod_lt _ (by decide)
    have hb : b % n < n := Nat.mod_lt _ (by decide)
    rcases Nat.lt_trichotomy (a % n) (b % n) with hlt | heq | hgt
    · exact (X_inj_lt hlt hb h).elim
    · exact heq
    · exact (X_inj_lt hgt ha h.symm).elim
  · intro h
    rw [X_mod_eq a, X_mod_eq b, h]

/-! ## Discrete logarithm and multiplication -/

/-- Search `k, k+1, …` (`f` candidates) for `X k = u`. -/
def logAux (u : Nat) : Nat → Nat → Nat
  | 0, _ => 0
  | f + 1, k => if X k = u then k else logAux u f (k + 1)

/-- The discrete logarithm of `u ≠ 0` (never evaluated; only `X_log` is used). -/
def log (u : Nat) : Nat := logAux u n 0

theorem logAux_spec (u : Nat) : ∀ f k, (∃ j, k ≤ j ∧ j < k + f ∧ X j = u) →
    X (logAux u f k) = u
  | 0, k, ⟨j, h1, h2, _⟩ => absurd h2 (by omega)
  | f + 1, k, ⟨j, h1, h2, h3⟩ => by
    simp only [logAux]
    split
    · assumption
    · rename_i hk
      apply logAux_spec u f (k + 1)
      refine ⟨j, ?_, by omega, h3⟩
      rcases Nat.lt_or_eq_of_le h1 with h | h
      · omega
      · subst h; exact absurd h3 hk

theorem X_log {u : Nat} (h0 : 0 < u) (hu : u < 2 ^ 15) : X (log u) = u := by
  obtain ⟨k, hk, hX⟩ := X_surj h0 hu
  exact logAux_spec u n 0 ⟨k, Nat.zero_le _, by omega, hX⟩

/-- `α^a · u` depends on `a` only through `α^a`. -/
theorem mxs_congr {a b : Nat} (h : X a = X b) {u : Nat} (hu : u < 2 ^ 15) :
    mxs a u = mxs b u := by
  rw [mxs_mod_eq hu a, mxs_mod_eq hu b, (X_eq_iff a b).mp h]

/-- `u · v` on remainders: `α^(log u) · v`, and `0` for `u = 0`. -/
def mul (u v : Nat) : Nat := if u = 0 then 0 else mxs (log u) v

theorem mul_lt {u v : Nat} (hv : v < 2 ^ 15) : mul u v < 2 ^ 15 := by
  unfold mul; split
  · exact two_pow_15_pos
  · exact mxs_lt hv _

theorem mul_zero_left (v : Nat) : mul 0 v = 0 := by simp [mul]

theorem mul_zero_right (u : Nat) : mul u 0 = 0 := by
  unfold mul; split
  · rfl
  · exact mxs_zero _

theorem mul_X (k : Nat) {v : Nat} (hv : v < 2 ^ 15) : mul (X k) v = mxs k v := by
  unfold mul
  rw [ite_eq_right (X_ne_zero k)]
  exact mxs_congr (X_log (Nat.pos_of_ne_zero (X_ne_zero k)) (X_lt k)) hv

theorem mul_X_X (a b : Nat) : mul (X a) (X b) = X (a + b) := by
  rw [mul_X a (X_lt b), X_add]

/-- Every element is `0` or a power of `α`. -/
theorem zero_or_X {u : Nat} (hu : u < 2 ^ 15) : u = 0 ∨ ∃ k, u = X k := by
  by_cases h0 : u = 0
  · exact Or.inl h0
  · obtain ⟨k, _, hk⟩ := X_surj (Nat.pos_of_ne_zero h0) hu
    exact Or.inr ⟨k, hk.symm⟩

theorem mul_comm' {u v : Nat} (hu : u < 2 ^ 15) (hv : v < 2 ^ 15) : mul u v = mul v u := by
  rcases zero_or_X hu with rfl | ⟨a, rfl⟩
  · rw [mul_zero_left, mul_zero_right]
  rcases zero_or_X hv with rfl | ⟨b, rfl⟩
  · rw [mul_zero_left, mul_zero_right]
  rw [mul_X_X, mul_X_X, Nat.add_comm]

theorem mul_assoc' {u v w : Nat} (hu : u < 2 ^ 15) (hv : v < 2 ^ 15) (hw : w < 2 ^ 15) :
    mul (mul u v) w = mul u (mul v w) := by
  rcases zero_or_X hu with rfl | ⟨a, rfl⟩
  · simp only [mul_zero_left]
  rcases zero_or_X hv with rfl | ⟨b, rfl⟩
  · simp only [mul_zero_left, mul_zero_right]
  rw [mul_X_X, mul_X _ hw, mul_X _ hw, mul_X _ (mxs_lt hw _), mxs_add]

theorem mul_xor_right (u v w : Nat) : mul u (v ^^^ w) = mul u v ^^^ mul u w := by
  unfold mul; split
  · rfl
  · exact mxs_xor _ _ _

theorem mul_one' {u : Nat} (hu : u < 2 ^ 15) : mul u 1 = u := by
  rcases zero_or_X hu with rfl | ⟨a, rfl⟩
  · exact mul_zero_left 1
  · exact mul_X a (by decide)

theorem mul_ne_zero {u v : Nat} (hu : u < 2 ^ 15) (hv : v < 2 ^ 15) (hu0 : u ≠ 0)
    (hv0 : v ≠ 0) : mul u v ≠ 0 := by
  rcases zero_or_X hu with rfl | ⟨a, rfl⟩
  · exact absurd rfl hu0
  rcases zero_or_X hv with rfl | ⟨b, rfl⟩
  · exact absurd rfl hv0
  rw [mul_X_X]; exact X_ne_zero _

/-! ## The field as a type -/

/-- An element of `GF(2^15)`: a remainder modulo `x^15 + x + 1`. -/
structure F where
  val : Nat
  lt : val < 2 ^ 15

namespace F

theorem ext {a b : F} (h : a.val = b.val) : a = b := by
  cases a; cases b; cases h; rfl

theorem ext_iff' {a b : F} : a = b ↔ a.val = b.val := ⟨fun h => h ▸ rfl, ext⟩

instance : Add F := ⟨fun a b => ⟨a.val ^^^ b.val, Nat.xor_lt_two_pow a.lt b.lt⟩⟩
instance : Mul F := ⟨fun a b => ⟨mul a.val b.val, mul_lt b.lt⟩⟩
instance : Neg F := ⟨fun a => a⟩
instance : Sub F := ⟨fun a b => a + b⟩
instance : NatCast F := ⟨fun k => ⟨k % 2, Nat.lt_of_lt_of_le (Nat.mod_lt k (by decide)) (by decide)⟩⟩
instance (k : Nat) : OfNat F k := ⟨⟨k % 2, Nat.lt_of_lt_of_le (Nat.mod_lt k (by decide)) (by decide)⟩⟩
instance : IntCast F := ⟨fun i => ⟨(i % 2).toNat, by omega⟩⟩
instance : SMul Nat F := ⟨fun k a => (k : F) * a⟩
instance : SMul Int F := ⟨fun i a => (i : F) * a⟩

/-- `a ^ k`, by repeated multiplication. -/
def npow (a : F) : Nat → F
  | 0 => 1
  | k + 1 => npow a k * a

instance : HPow F Nat F := ⟨npow⟩

@[simp] theorem val_add (a b : F) : (a + b).val = a.val ^^^ b.val := rfl
@[simp] theorem val_mul (a b : F) : (a * b).val = mul a.val b.val := rfl
@[simp] theorem val_neg (a : F) : (-a).val = a.val := rfl
@[simp] theorem val_sub (a b : F) : (a - b).val = a.val ^^^ b.val := rfl
@[simp] theorem val_ofNat (k : Nat) : (no_index (OfNat.ofNat k : F)).val = k % 2 := rfl
@[simp] theorem val_zero : (0 : F).val = 0 := rfl
@[simp] theorem val_one : (1 : F).val = 1 := rfl
@[simp] theorem val_natCast (k : Nat) : (k : F).val = k % 2 := rfl
@[simp] theorem val_intCast (i : Int) : (i : F).val = (i % 2).toNat := rfl

theorem pow_succ' (a : F) (k : Nat) : a ^ (k + 1) = a ^ k * a := rfl
theorem pow_zero' (a : F) : a ^ 0 = 1 := rfl

theorem mul_comm (a b : F) : a * b = b * a := ext (mul_comm' a.lt b.lt)

theorem neg_emod_two (i : Int) : (-i) % 2 = i % 2 := by omega

instance : Lean.Grind.CommRing F where
  add_zero a := ext (by simp)
  add_comm a b := ext (by simp [Nat.xor_comm])
  add_assoc a b c := ext (by simp [Nat.xor_assoc])
  mul_assoc a b c := ext (mul_assoc' a.lt b.lt c.lt)
  mul_one a := ext (by simpa using mul_one' a.lt)
  one_mul a := ext (by
    simp only [val_mul, val_one]
    rw [mul_comm' (show (1 : Nat) < 2 ^ 15 by decide) a.lt]
    exact mul_one' a.lt)
  left_distrib a b c := ext (by simp [mul_xor_right])
  right_distrib a b c := ext (by
    simp only [val_mul, val_add]
    rw [mul_comm' (Nat.xor_lt_two_pow a.lt b.lt) c.lt, mul_xor_right, mul_comm' c.lt a.lt,
      mul_comm' c.lt b.lt])
  zero_mul a := ext (by simp only [val_mul, val_zero]; exact mul_zero_left _)
  mul_zero a := ext (by simp only [val_mul, val_zero]; exact mul_zero_right _)
  pow_zero a := rfl
  pow_succ a k := rfl
  ofNat_succ k := ext (by
    simp only [val_ofNat, val_add]
    rcases Nat.mod_two_eq_zero_or_one k with h | h
    · have : (k + 1) % 2 = 1 := by omega
      rw [h, this]; rfl
    · have : (k + 1) % 2 = 0 := by omega
      rw [h, this]; rfl)
  ofNat_eq_natCast k := rfl
  nsmul_eq_natCast_mul k a := rfl
  neg_add_cancel a := ext (by simp)
  sub_eq_add_neg a b := rfl
  neg_zsmul i a := by
    show ((-i : Int) : F) * a = -((i : F) * a)
    congr 1
    apply ext
    show ((-i) % 2).toNat = (i % 2).toNat
    rw [neg_emod_two]
  zsmul_natCast_eq_nsmul k a := by
    show (((k : Int)) : F) * a = (k : F) * a
    congr 1
  intCast_ofNat k := by
    apply ext
    show ((k : Int) % 2).toNat = k % 2
    omega
  intCast_neg i := by
    apply ext
    show ((-i) % 2).toNat = (i % 2).toNat
    rw [neg_emod_two]
  mul_comm := mul_comm

instance : Lean.Grind.IsCharP F 2 where
  ofNat_ext_iff {x y} := by
    constructor
    · intro h; have := congrArg F.val h; simpa using this
    · intro h; apply ext; simpa using h

/-- No zero divisors. -/
theorem mul_eq_zero {a b : F} (h : a * b = 0) : a = 0 ∨ b = 0 := by
  by_cases ha : a.val = 0
  · exact Or.inl (ext ha)
  by_cases hb : b.val = 0
  · exact Or.inr (ext hb)
  exact absurd (congrArg F.val h) (mul_ne_zero a.lt b.lt ha hb)

/-- Characteristic 2: `a + b = 0` means `a = b`. -/
theorem eq_of_add_eq_zero {a b : F} (h : a + b = 0) : a = b :=
  ext (xor_eq_zero (by simpa using congrArg F.val h))

/-- `A k = α^k` as a field element. -/
def A (k : Nat) : F := ⟨X k, X_lt k⟩

@[simp] theorem A_val (k : Nat) : (A k).val = X k := rfl

theorem A_mul (a b : Nat) : A a * A b = A (a + b) := ext (mul_X_X a b)

theorem A_pow (a : Nat) : ∀ k, A a ^ k = A (a * k)
  | 0 => rfl
  | k + 1 => by
    rw [pow_succ', A_pow a k, A_mul, Nat.mul_succ]

theorem A_eq_iff (a b : Nat) : A a = A b ↔ a % n = b % n := by
  rw [ext_iff']; exact X_eq_iff a b

end F

end Checksum.Gf
