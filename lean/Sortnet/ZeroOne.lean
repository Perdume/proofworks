import Sortnet.Network

/-!
# The 0-1 principle

If a comparator network sorts every 0-1 input on `n` channels, it sorts every input on `n`
channels, for every key type and every total preorder (Knuth, TAOCP vol. 3, §5.3.4,
Theorem Z). The proof is the usual one: a monotone map into `Bool` commutes with every
comparator, and an out-of-order pair in the output gives a threshold map that produces an
unsorted 0-1 output.

Also here: a network only permutes its input (`run_perm`), and an adjacent-order output is
ordered pairwise (`Sorted.le_of_le`).
-/

namespace Sortnet

universe u

section
variable {α : Type u} {le : α → α → Bool}

/-- A monotone map into `Bool` commutes with a comparator. -/
theorem map_cmp (hle : TotalPreorder le) (f : α → Bool)
    (hf : ∀ a b, le a b = true → le01 (f a) (f b) = true) (v : Nat → α) (c : Comparator) :
    (fun k => f (cmp le v c k)) = cmp le01 (fun k => f (v k)) c := by
  funext k
  unfold cmp swapAt
  by_cases h : le (v c.1) (v c.2) = true
  · simp [h, hf _ _ h]
  · have h' : le (v c.2) (v c.1) = true := (hle.total _ _).resolve_left h
    have m := hf _ _ h'
    simp only [h, Bool.false_eq_true, ite_false]
    by_cases g : le01 (f (v c.1)) (f (v c.2)) = true
    · have e : f (v c.1) = f (v c.2) := by
        revert m g; cases f (v c.1) <;> cases f (v c.2) <;> simp [le01]
      simp only [g, ite_true]
      by_cases k1 : k = c.1 <;> by_cases k2 : k = c.2 <;> simp_all
    · simp only [g, Bool.false_eq_true, ite_false]
      by_cases k1 : k = c.1 <;> by_cases k2 : k = c.2 <;> simp_all

/-- A monotone map into `Bool` commutes with a whole network. -/
theorem map_run (hle : TotalPreorder le) (f : α → Bool)
    (hf : ∀ a b, le a b = true → le01 (f a) (f b) = true) (net : List Comparator)
    (v : Nat → α) : (fun k => f (run le net v k)) = run le01 net (fun k => f (v k)) := by
  induction net generalizing v with
  | nil => rfl
  | cons c net ih => simp only [run_cons, ih, map_cmp hle f hf]

end

/-- **The 0-1 principle.** A network that sorts all 0-1 inputs on `n` channels sorts every
input on `n` channels, for every key type and every total preorder. -/
theorem zero_one_principle {n : Nat} {net : List Comparator}
    (h : ∀ v : Nat → Bool, Sorted le01 n (run le01 net v)) : Sorts.{u} n net := by
  intro α le hle v k hk
  -- threshold at the larger channel's key
  let t := run le net v (k + 1)
  let f : α → Bool := fun a => !le a t
  have hf : ∀ a b, le a b = true → le01 (f a) (f b) = true := by
    intro a b hab
    simp only [f, le01]
    cases hb : le b t
    · simp
    · simp [hle.trans a b t hab hb]
  have s := h (fun k => f (v k)) k hk
  rw [← map_run hle f hf] at s
  simp only [f, le01, t, hle.refl, Bool.not_true, Bool.or_false, Bool.not_not] at s
  exact s

/-- An adjacent-order output is ordered pairwise. -/
theorem Sorted.le_of_le {α : Type u} {le : α → α → Bool} (hle : TotalPreorder le) {n : Nat}
    {v : Nat → α} (hs : Sorted le n v) {i j : Nat} (hij : i ≤ j) (hj : j < n) :
    le (v i) (v j) = true := by
  induction j with
  | zero => cases Nat.le_zero.mp hij; exact hle.refl _
  | succ j ih =>
    rcases Nat.lt_or_eq_of_le hij with h | h
    · exact hle.trans _ _ _ (ih (Nat.le_of_lt_succ h) (by omega)) (hs j hj)
    · rw [h]; exact hle.refl _

/-! ## A network permutes its input -/

/-- The channel map of one comparator: `(i, j)` exchanged, or nothing. -/
private def swapIdx (i j k : Nat) : Nat := if k = i then j else if k = j then i else k

private theorem swapIdx_swapIdx (i j k : Nat) : swapIdx i j (swapIdx i j k) = k := by
  unfold swapIdx
  by_cases h1 : k = i <;> by_cases h2 : k = j <;> by_cases h3 : j = i <;> simp_all

/-- The output of a network is its input read through a bijection `σ` of the channels (with
inverse `τ`) that fixes every channel no comparator touches. So the output on `n` channels is
a permutation of the input on `n` channels when every comparator stays below `n`. -/
theorem run_perm {α : Type u} (le : α → α → Bool) (net : List Comparator) (v : Nat → α) :
    ∃ σ τ : Nat → Nat, (∀ k, σ (τ k) = k) ∧ (∀ k, τ (σ k) = k) ∧
      (∀ k, (∀ c ∈ net, k ≠ c.1 ∧ k ≠ c.2) → σ k = k) ∧
      ∀ k, run le net v k = v (σ k) := by
  induction net generalizing v with
  | nil => exact ⟨id, id, fun _ => rfl, fun _ => rfl, fun _ _ => rfl, fun _ => rfl⟩
  | cons c net ih =>
    let s : Nat → Nat := if le (v c.1) (v c.2) then id else swapIdx c.1 c.2
    have hs : ∀ k, s (s k) = k := by
      intro k; simp only [s]; split
      · rfl
      · exact swapIdx_swapIdx _ _ _
    have hv : ∀ k, cmp le v c k = v (s k) := by
      intro k; unfold cmp; simp only [s]; split
      · rfl
      · simp only [swapAt, swapIdx]; split
        · rfl
        · split <;> rfl
    obtain ⟨σ, τ, h1, h2, h3, h4⟩ := ih (cmp le v c)
    refine ⟨fun k => s (σ k), fun k => τ (s k), ?_, ?_, ?_, ?_⟩
    · intro k; simp [h1, hs]
    · intro k; simp [hs, h2]
    · intro k hk
      show s (σ k) = k
      rw [h3 k (fun d hd => hk d (List.mem_cons_of_mem _ hd))]
      obtain ⟨a, b⟩ := hk c List.mem_cons_self
      simp only [s]; split
      · rfl
      · simp [swapIdx, a, b]
    · intro k; rw [run_cons, h4, hv]

end Sortnet
