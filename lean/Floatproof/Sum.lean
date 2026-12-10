import Floatproof.Model
/-!
# Counting residues with `floor_sum`

`#{s ∈ [lo, hi] : (s·N mod D) ∈ [ylo, yhi]}` in `O(log)` steps, proved equal to the count it
stands for. The algorithm is the AtCoder Library's `floor_sum`; the proof is the classical
lattice-point reciprocity, by induction over explicit sums (no `Finset`).

Used by the checker to prove that a list of significands is *every* significand of a binade
whose residue falls in a window: the list has no duplicates, every member is in the window,
and its length equals the count, so nothing else can be (`mem_of_count`).
-/

namespace Floatproof

/-- `Σ_{i<n} f i`. -/
def sumTo (f : Nat → Nat) : Nat → Nat
  | 0 => 0
  | n + 1 => sumTo f n + f n

/-- `Σ_{i<n} ⌊(a·i + b) / m⌋`. -/
def fsum (n m a b : Nat) : Nat := sumTo (fun i => (a * i + b) / m) n

theorem sumTo_congr {f g : Nat → Nat} {n : Nat} (h : ∀ i, i < n → f i = g i) :
    sumTo f n = sumTo g n := by
  induction n with
  | zero => rfl
  | succ n ih =>
    simp only [sumTo]
    rw [ih (fun i hi => h i (by omega)), h n (by omega)]

theorem sumTo_add (f g : Nat → Nat) (n : Nat) :
    sumTo (fun i => f i + g i) n = sumTo f n + sumTo g n := by
  induction n with
  | zero => rfl
  | succ n ih => simp only [sumTo, ih]; omega

theorem sumTo_mul (c : Nat) (f : Nat → Nat) (n : Nat) :
    sumTo (fun i => c * f i) n = c * sumTo f n := by
  induction n with
  | zero => simp [sumTo]
  | succ n ih => simp only [sumTo, ih, Nat.mul_add]

theorem sumTo_const (c n : Nat) : sumTo (fun _ => c) n = n * c := by
  induction n with
  | zero => simp [sumTo]
  | succ n ih => simp only [sumTo, ih, Nat.succ_mul]

theorem sumTo_eq_zero {f : Nat → Nat} {n : Nat} (h : ∀ i, i < n → f i = 0) : sumTo f n = 0 := by
  rw [sumTo_congr (g := fun _ => 0) h, sumTo_const]; simp

/-- Two sums over a rectangle in either order. -/
theorem sumTo_comm (f : Nat → Nat → Nat) (n p : Nat) :
    sumTo (fun i => sumTo (fun j => f i j) p) n = sumTo (fun j => sumTo (fun i => f i j) n) p := by
  induction n with
  | zero => simp [sumTo, sumTo_const]
  | succ n ih =>
    simp only [sumTo]
    rw [ih, ← sumTo_add]

/-- A sum read backwards. -/
theorem sumTo_reverse (f : Nat → Nat) (n : Nat) :
    sumTo f n = sumTo (fun j => f (n - 1 - j)) n := by
  induction n generalizing f with
  | zero => rfl
  | succ n ih =>
    -- Σ_{i<n+1} f i = f 0 + Σ_{i<n} f (i+1)
    have shift : ∀ g : Nat → Nat, ∀ n, sumTo g (n + 1) = g 0 + sumTo (fun i => g (i + 1)) n := by
      intro g n
      induction n with
      | zero => simp [sumTo]
      | succ n ihn => simp only [sumTo] at ihn ⊢; omega
    rw [shift f n, ih (fun i => f (i + 1))]
    simp only [sumTo]
    have : n + 1 - 1 - n = 0 := by omega
    rw [this, Nat.add_comm]
    congr 1
    apply sumTo_congr
    intro i hi
    congr 1
    omega

/-- `#{j < p : (j+1)·m ≤ c}` as an indicator sum. -/
def countLe (m c p : Nat) : Nat := sumTo (fun j => if (j + 1) * m ≤ c then 1 else 0) p

theorem countLe_eq (m c p : Nat) (hm : 0 < m) : countLe m c p = min p (c / m) := by
  induction p with
  | zero => simp [countLe, sumTo]
  | succ p ih =>
    simp only [countLe, sumTo] at ih ⊢
    rw [ih]
    have key : (p + 1) * m ≤ c ↔ p + 1 ≤ c / m := (Nat.le_div_iff_mul_le hm).symm
    by_cases h : (p + 1) * m ≤ c
    · simp only [h, ite_true]; have := key.mp h; omega
    · simp only [h, ite_false]; have : ¬ p + 1 ≤ c / m := fun h' => h (key.mpr h'); omega

/-- `#{i < n : J ≤ a·i + b} = ⌊(a·n + b − J) / a⌋` when `b < J`. -/
theorem countGe_eq (a b J : Nat) (ha : 0 < a) (hJ : b < J) :
    ∀ n, sumTo (fun i => if J ≤ a * i + b then 1 else 0) n = (a * n + b - J) / a := by
  intro n
  induction n with
  | zero => simp only [sumTo, Nat.mul_zero, Nat.zero_add]; rw [Nat.sub_eq_zero_of_le (by omega)]; simp
  | succ n ih =>
    simp only [sumTo]
    rw [ih]
    by_cases h : J ≤ a * n + b
    · simp only [h, ite_true]
      have : a * (n + 1) + b - J = (a * n + b - J) + a := by rw [Nat.mul_succ]; omega
      rw [this, Nat.add_div_right _ ha]
    · simp only [h, ite_false, Nat.add_zero]
      have h1 : a * n + b - J = 0 := by omega
      have h2 : a * (n + 1) + b - J < a := by rw [Nat.mul_succ]; omega
      rw [h1, Nat.zero_div, Nat.div_eq_of_lt h2]

theorem fsum_split_a (n m a b : Nat) (hm : 0 < m) :
    fsum n m a b = a / m * (n * (n - 1) / 2) + fsum n m (a % m) b := by
  induction n with
  | zero => simp [fsum, sumTo]
  | succ n ih =>
    simp only [fsum, sumTo] at ih ⊢
    rw [ih]
    have e1 : a * n + b = (a % m * n + b) + m * (a / m * n) := by
      have := Nat.div_add_mod a m
      rw [← Nat.mul_assoc]
      grind
    rw [e1, Nat.add_mul_div_left _ _ hm]
    have tri : (n + 1) * (n + 1 - 1) / 2 = n * (n - 1) / 2 + n := by
      rw [Nat.add_sub_cancel]
      cases n with
      | zero => rfl
      | succ k =>
        rw [Nat.add_sub_cancel]
        have h2 : (k + 1 + 1) * (k + 1) = (k + 1) * k + 2 * (k + 1) := by grind
        rw [h2, Nat.add_mul_div_left _ _ (by decide)]
    rw [tri, Nat.mul_add]
    omega

theorem fsum_split_b (n m a b : Nat) (hm : 0 < m) :
    fsum n m a b = n * (b / m) + fsum n m a (b % m) := by
  induction n with
  | zero => simp [fsum, sumTo]
  | succ n ih =>
    simp only [fsum, sumTo] at ih ⊢
    rw [ih]
    have e1 : a * n + b = (a * n + b % m) + m * (b / m) := by
      have := Nat.div_add_mod b m; omega
    rw [e1, Nat.add_mul_div_left _ _ hm, Nat.succ_mul]
    omega

theorem fsum_small (n m a b : Nat) (h : a * n + b < m) : fsum n m a b = 0 := by
  apply sumTo_eq_zero
  intro i hi
  apply Nat.div_eq_of_lt
  have : a * i ≤ a * n := Nat.mul_le_mul_left a (by omega)
  omega

/-- The reciprocity step of `floor_sum`. -/
theorem fsum_swap (n m a b : Nat) (ha : a < m) (hb : b < m) (hy : m ≤ a * n + b) :
    fsum n m a b = fsum ((a * n + b) / m) a m ((a * n + b) % m) := by
  have hm : 0 < m := by omega
  have hapos : 0 < a := by
    rcases Nat.eq_zero_or_pos a with h | h
    · subst h; omega
    · exact h
  let y := a * n + b
  let Y := y / m
  -- each term is a count of grid lines below it
  have h1 : fsum n m a b =
      sumTo (fun i => sumTo (fun j => if (j + 1) * m ≤ a * i + b then 1 else 0) Y) n := by
    apply sumTo_congr
    intro i hi
    show (a * i + b) / m = countLe m (a * i + b) Y
    rw [countLe_eq _ _ _ hm]
    have : (a * i + b) / m ≤ Y := Nat.div_le_div_right (by
      have : a * i ≤ a * n := Nat.mul_le_mul_left a (by omega)
      omega)
    omega
  rw [h1, sumTo_comm]
  -- each column is a count of significands above a grid line
  have h2 : ∀ j, j < Y →
      sumTo (fun i => if (j + 1) * m ≤ a * i + b then 1 else 0) n = (y - (j + 1) * m) / a := by
    intro j hj
    rw [countGe_eq a b ((j + 1) * m) hapos (by
      have : m ≤ (j + 1) * m := Nat.le_mul_of_pos_left m (by omega)
      omega)]
  rw [sumTo_congr h2, sumTo_reverse]
  apply sumTo_congr
  intro j hj
  show (y - (Y - 1 - j + 1) * m) / a = (m * j + y % m) / a
  congr 1
  have hY : m * Y + y % m = y := Nat.div_add_mod y m
  have : Y - 1 - j + 1 = Y - j := by omega
  rw [this, Nat.sub_mul]
  have : j * m ≤ Y * m := Nat.mul_le_mul_right m (by omega)
  have : Y * m ≤ y := by rw [Nat.mul_comm]; omega
  grind

/-- Compiled counterpart of `floorSum` (for `#eval` only; the kernel and every proof see
    `floorSum`). -/
partial def floorSumImpl (fuel n m a b : Nat) : Nat :=
  let s := a / m * (n * (n - 1) / 2) + n * (b / m)
  let a' := a % m
  let y := a' * n + b % m
  if y < m then s else s + floorSumImpl fuel (y / m) a' m (y % m)

/-- AtCoder Library `floor_sum`, written with `Nat.rec` on fuel so the kernel evaluates it
    quickly. The modulus strictly decreases each round, so fuel `m` always suffices
    (`floorSum_eq`). -/
@[implemented_by floorSumImpl]
def floorSum (fuel : Nat) : Nat → Nat → Nat → Nat → Nat :=
  Nat.rec (motive := fun _ => Nat → Nat → Nat → Nat → Nat) (fun _ _ _ _ => 0)
    (fun _ ih n m a b =>
      let s := Nat.add (Nat.mul (Nat.div a m) (Nat.div (Nat.mul n (Nat.sub n 1)) 2))
        (Nat.mul n (Nat.div b m))
      let a' := Nat.mod a m
      let y := Nat.add (Nat.mul a' n) (Nat.mod b m)
      cond (Nat.blt y m) s (Nat.add s (ih (Nat.div y m) a' m (Nat.mod y m)))) fuel

theorem floorSum_succ (fuel n m a b : Nat) :
    floorSum (fuel + 1) n m a b =
      cond (Nat.blt (a % m * n + b % m) m) (a / m * (n * (n - 1) / 2) + n * (b / m))
        (a / m * (n * (n - 1) / 2) + n * (b / m) +
          floorSum fuel ((a % m * n + b % m) / m) (a % m) m ((a % m * n + b % m) % m)) := rfl

theorem floorSum_eq (fuel n m a b : Nat) (hm : 0 < m) (hf : m ≤ fuel) :
    floorSum fuel n m a b = fsum n m a b := by
  induction fuel generalizing n m a b with
  | zero => omega
  | succ fuel ih =>
    rw [floorSum_succ, fsum_split_a _ _ _ _ hm, fsum_split_b _ _ _ _ hm]
    have ham : a % m < m := Nat.mod_lt _ hm
    have hbm : b % m < m := Nat.mod_lt _ hm
    by_cases hy : a % m * n + b % m < m
    · rw [Nat.blt_eq.mpr hy, fsum_small _ _ _ _ hy]
      simp
    · have : Nat.blt (a % m * n + b % m) m = false := by
        cases h : Nat.blt (a % m * n + b % m) m
        · rfl
        · exact absurd (Nat.blt_eq.mp h) hy
      rw [this]
      have hpos : 0 < a % m := by
        rcases Nat.eq_zero_or_pos (a % m) with h | h
        · rw [h] at hy; omega
        · exact h
      rw [fsum_swap _ _ _ _ ham hbm (by omega)]
      simp only [Bool.cond_false]
      rw [ih _ _ _ _ hpos (by omega)]
      omega


/-! ### Counting significands in a residue window -/

/-- `#{i < B : P (lo + i)}`. -/
def countP (P : Nat → Bool) (lo B : Nat) : Nat := sumTo (fun i => if P (lo + i) then 1 else 0) B

/-- A list without duplicates, all of whose members satisfy `P` in `[lo, lo + B)`, is no
    longer than the count. -/
theorem length_le_countP (P : Nat → Bool) (lo : Nat) :
    ∀ (B : Nat) (L : List Nat), L.Nodup → (∀ x ∈ L, lo ≤ x ∧ x < lo + B ∧ P x = true) →
      L.length ≤ countP P lo B := by
  intro B
  induction B with
  | zero =>
    intro L _ hL
    cases L with
    | nil => simp
    | cons x _ => have := hL x (by simp); omega
  | succ B ih =>
    intro L hnd hL
    simp only [countP, sumTo] at ih ⊢
    have hL' : ∀ x ∈ L.erase (lo + B), lo ≤ x ∧ x < lo + B ∧ P x = true := by
      intro x hx
      rw [List.Nodup.mem_erase_iff hnd] at hx
      have := hL x hx.2
      exact ⟨this.1, by omega, this.2.2⟩
    have hle := ih _ (List.Nodup.erase _ hnd) hL'
    by_cases hmem : lo + B ∈ L
    · rw [List.length_erase_of_mem hmem] at hle
      have hP := (hL _ hmem).2.2
      simp only [hP, ite_true]
      omega
    · rw [List.erase_of_not_mem hmem] at hle
      omega

/-- If the list holds as many members as the count, it holds every member. -/
theorem mem_of_countP (P : Nat → Bool) (lo B : Nat) (L : List Nat) (hnd : L.Nodup)
    (hL : ∀ x ∈ L, lo ≤ x ∧ x < lo + B ∧ P x = true) (hlen : countP P lo B ≤ L.length)
    (s : Nat) (hs1 : lo ≤ s) (hs2 : s < lo + B) (hs : P s = true) : s ∈ L := by
  refine Classical.byContradiction fun hns => ?_
  have := length_le_countP P lo B (s :: L) (List.nodup_cons.mpr ⟨hns, hnd⟩) (by
    intro x hx
    rcases List.mem_cons.mp hx with h | h
    · subst h; exact ⟨hs1, hs2, hs⟩
    · exact hL x h)
  simp at this
  omega

/-- `⌊(x + D − c) / D⌋ = ⌊x / D⌋ + [c ≤ x mod D]` for `c ≤ D`. -/
theorem div_shift (x D c : Nat) (hD : 0 < D) (hc : c ≤ D) :
    (x + D - c) / D = x / D + (if c ≤ x % D then 1 else 0) := by
  have hx := Nat.div_add_mod x D
  have hr := Nat.mod_lt x hD
  have e : x + D - c = (x % D + D - c) + D * (x / D) := by omega
  rw [e, Nat.add_mul_div_left _ _ hD]
  by_cases h : c ≤ x % D
  · simp only [h, ite_true]
    have : (x % D + D - c) / D = 1 := by
      rw [show x % D + D - c = (x % D - c) + D * 1 by omega, Nat.add_mul_div_left _ _ hD,
        Nat.div_eq_of_lt (by omega)]
    omega
  · simp only [h, ite_false]
    rw [Nat.div_eq_of_lt (by omega)]
    omega

/-- The window predicate: the residue `s·N mod D` lies in `[ylo, yhi]`. -/
def inWindow (N D ylo yhi s : Nat) : Bool := ylo ≤ s * N % D && s * N % D ≤ yhi

/-- `floor_sum` counts a residue window: `fsum(c1) = fsum(c2) + count`. -/
theorem fsum_window (N D lo ylo yhi B : Nat) (hD : 0 < D) (hlo : ylo ≤ yhi + 1) (hhi : yhi < D) :
    fsum B D N (N * lo + D - ylo) = fsum B D N (N * lo + D - (yhi + 1)) +
      countP (inWindow N D ylo yhi) lo B := by
  induction B with
  | zero => simp [fsum, countP, sumTo]
  | succ B ih =>
    simp only [fsum, countP, sumTo] at ih ⊢
    rw [ih]
    have e : ∀ c, c ≤ D → (N * B + (N * lo + D - c)) / D = ((lo + B) * N + D - c) / D := by
      intro c hc; congr 1; rw [Nat.add_mul]; grind
    rw [e _ (by omega), e _ (by omega), div_shift _ _ _ hD (by omega), div_shift _ _ _ hD (by omega)]
    have hA : (if ylo ≤ (lo + B) * N % D then 1 else 0) = (if yhi + 1 ≤ (lo + B) * N % D then 1 else 0) +
        (if inWindow N D ylo yhi (lo + B) = true then 1 else 0) := by
      simp only [inWindow]
      by_cases h1 : ylo ≤ (lo + B) * N % D <;> by_cases h2 : (lo + B) * N % D ≤ yhi <;>
        simp [h1, h2] <;> omega
    omega

/-- Booleans: a strictly increasing list. -/
def sortedLt : List Nat → Bool
  | a :: b :: t => Nat.blt a b && sortedLt (b :: t)
  | _ => true

theorem sortedLt_pairwise : ∀ L : List Nat, sortedLt L = true → L.Pairwise (· < ·)
  | [] => fun _ => List.Pairwise.nil
  | [_] => fun _ => List.pairwise_singleton _ _
  | a :: b :: t => by
    intro h
    simp only [sortedLt, Bool.and_eq_true, Nat.blt_eq] at h
    have ih := sortedLt_pairwise (b :: t) h.2
    refine List.Pairwise.cons ?_ ih
    intro x hx
    rcases List.mem_cons.mp hx with hx | hx
    · omega
    · have := List.rel_of_pairwise_cons ih hx; omega

end Floatproof
