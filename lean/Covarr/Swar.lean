/-!
Many mask tests in one big-number operation ("SIMD within a register").

`allMeet N bs m` decides `∀ b ∈ bs, m &&& b ≠ 0` for masks below `2 ^ N` with
five operations on numbers that hold one `N + 1`-bit field per mask: replicate
`m` into every field (a multiplication), AND with the packed masks, add
`2 ^ N - 1` to every field (bit `N` of a field is then set iff the field was
not 0, and no carry crosses a field), and compare bit `N` of every field with
the expected pattern. The kernel evaluates each step with GMP, so one call
replaces `bs.length` separate tests.
-/

namespace Covarr

/-- `pack w [x₀, x₁, …] = x₀ + 2^w * x₁ + 2^(2w) * x₂ + …`: one field of `w`
bits per entry when every entry is below `2 ^ w`. -/
def pack (w : Nat) : List Nat → Nat
  | [] => 0
  | x :: xs => 2 ^ w * pack w xs + x

/-- `∀ b ∈ bs, m &&& b ≠ 0`, for `m` and every `b` below `2 ^ N`. -/
def allMeet (N : Nat) (bs : List Nat) (m : Nat) : Bool :=
  let w := N + 1
  let R := pack w (List.replicate bs.length 1)
  let H := pack w (List.replicate bs.length (2 ^ N))
  ((m * R &&& pack w bs) + (2 ^ N - 1) * R) &&& H == H

theorem pack_mul (w m : Nat) : ∀ xs : List Nat, m * pack w xs = pack w (xs.map (m * ·))
  | [] => by simp [pack]
  | x :: xs => by
    simp only [pack, List.map_cons]
    rw [← pack_mul w m xs, Nat.mul_add, Nat.mul_left_comm]

theorem pack_add_replicate (w c : Nat) : ∀ zs : List Nat,
    pack w zs + pack w (List.replicate zs.length c) = pack w (zs.map (· + c))
  | [] => by simp [pack]
  | z :: zs => by
    simp only [pack, List.length_cons, List.replicate_succ, List.map_cons]
    rw [← pack_add_replicate w c zs, Nat.mul_add]
    omega

theorem and_two_pow_mul_add (w P Q a b : Nat) (ha : a < 2 ^ w) (hb : b < 2 ^ w) :
    (2 ^ w * P + a) &&& (2 ^ w * Q + b) = 2 ^ w * (P &&& Q) + (a &&& b) := by
  apply Nat.eq_of_testBit_eq
  intro j
  rw [Nat.testBit_and, Nat.testBit_two_pow_mul_add _ ha, Nat.testBit_two_pow_mul_add _ hb,
    Nat.testBit_two_pow_mul_add _ (Nat.and_lt_two_pow a hb)]
  split <;> simp [Nat.testBit_and]

theorem pack_lt_two_pow_field (w : Nat) (xs : List Nat) (c : Nat) :
    (∀ x ∈ xs, x < 2 ^ w) → c < 2 ^ w →
    pack w xs &&& pack w (List.replicate xs.length c) = pack w (xs.map (· &&& c)) := by
  induction xs with
  | nil => intros; simp [pack]
  | cons x xs ih =>
    intro hx hc
    simp only [pack, List.length_cons, List.replicate_succ, List.map_cons]
    rw [and_two_pow_mul_add w _ _ _ _ (hx x (by simp)) hc,
      ih (fun y hy => hx y (by simp [hy])) hc]

theorem eq_of_pack_eq_replicate (w : Nat) (xs : List Nat) (c : Nat) :
    (∀ x ∈ xs, x < 2 ^ w) → c < 2 ^ w →
    pack w xs = pack w (List.replicate xs.length c) → ∀ x ∈ xs, x = c := by
  induction xs with
  | nil => intros; simp_all
  | cons x xs ih =>
    intro hx hc h y hy
    simp only [pack, List.length_cons, List.replicate_succ] at h
    have hx0 := hx x (by simp)
    have hlow : x = c := by
      have := congrArg (· % 2 ^ w) h
      simp only [Nat.mul_add_mod, Nat.mod_eq_of_lt hx0, Nat.mod_eq_of_lt hc] at this
      exact this
    have hhigh : pack w xs = pack w (List.replicate xs.length c) := by
      have := congrArg (· / 2 ^ w) h
      simp only [Nat.mul_add_div (Nat.two_pow_pos w), Nat.div_eq_of_lt hx0,
        Nat.div_eq_of_lt hc, Nat.add_zero] at this
      exact this
    simp only [List.mem_cons] at hy
    rcases hy with rfl | hy
    · exact hlow
    · exact ih (fun z hz => hx z (by simp [hz])) hc hhigh y hy

theorem allMeet_sound (N : Nat) (bs : List Nat) (m : Nat) (hm : m < 2 ^ N)
    (hbs : ∀ b ∈ bs, b < 2 ^ N) (h : allMeet N bs m = true) : ∀ b ∈ bs, m &&& b ≠ 0 := by
  have hpow : 2 ^ N < 2 ^ (N + 1) := Nat.pow_lt_pow_right (by decide) (by omega)
  have hpos : 0 < 2 ^ N := Nat.two_pow_pos N
  have hw : ∀ y, y < 2 ^ N → y < 2 ^ (N + 1) := fun y hy => Nat.lt_trans hy hpow
  simp only [allMeet, beq_iff_eq] at h
  rw [pack_mul, pack_mul, List.map_replicate, List.map_replicate, Nat.mul_one, Nat.mul_one,
    Nat.and_comm (pack (N + 1) (List.replicate bs.length m)), pack_lt_two_pow_field _ _ _ (fun b hb => hw b (hbs b hb)) (hw m hm)] at h
  -- the fields after the AND and the add
  let zs := (bs.map (· &&& m)).map (· + (2 ^ N - 1))
  have hlen : (bs.map (· &&& m)).length = bs.length := List.length_map ..
  have hzlen : zs.length = bs.length := by simp [zs]
  have hzs : ∀ z ∈ zs, z < 2 ^ (N + 1) := by
    intro z hz
    simp only [zs, List.mem_map] at hz
    obtain ⟨y, ⟨b, hb, rfl⟩, rfl⟩ := hz
    have := Nat.and_lt_two_pow m (hbs b hb)
    rw [Nat.and_comm] at this
    rw [Nat.pow_succ]
    omega
  have hadd : pack (N + 1) (bs.map (· &&& m)) + pack (N + 1) (List.replicate bs.length (2 ^ N - 1))
      = pack (N + 1) zs := by
    rw [← hlen]
    exact pack_add_replicate _ _ _
  rw [hadd, ← hzlen, pack_lt_two_pow_field _ _ _ hzs hpow] at h
  have hall := eq_of_pack_eq_replicate (N + 1) (zs.map (· &&& 2 ^ N)) (2 ^ N)
    (fun z hz => by
      simp only [List.mem_map] at hz
      obtain ⟨y, _, rfl⟩ := hz
      exact Nat.and_lt_two_pow _ hpow)
    hpow (by simpa using h)
  intro b hb h0
  have hmem : ((b &&& m) + (2 ^ N - 1)) &&& 2 ^ N ∈ zs.map (· &&& 2 ^ N) := by
    simp only [zs, List.mem_map]
    exact ⟨_, ⟨_, ⟨b, hb, rfl⟩, rfl⟩, rfl⟩
  have hf := hall _ hmem
  have hbit : ((b &&& m) + (2 ^ N - 1)).testBit N = true := by
    have := congrArg (fun z => z.testBit N) hf
    simp only [Nat.testBit_and, Nat.testBit_two_pow_self, Bool.and_true] at this
    exact this
  have hge := Nat.ge_two_pow_of_testBit hbit
  rw [Nat.and_comm, h0] at hge
  omega

end Covarr
