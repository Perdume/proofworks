/-!
# Comparator networks

A network is a list of comparators `(i, j)` applied in order to the channels of a vector
`v : Nat → α`. Keys are compared with a Boolean `le : α → α → Bool` (like a `sort_by`
comparator); the theorems assume only that `le` is a total preorder (`TotalPreorder`).

A comparator `(i, j)` leaves `v` alone when `le (v i) (v j)` and otherwise swaps channels
`i` and `j`, so afterwards channel `i` holds the smaller key and `j` the larger.
-/

namespace Sortnet

universe u

/-- A comparator `(i, j)`: channel `i` receives the smaller key, channel `j` the larger. -/
abbrev Comparator := Nat × Nat

/-- `v` with channels `i` and `j` exchanged. -/
def swapAt {α : Type u} (v : Nat → α) (i j : Nat) : Nat → α :=
  fun k => if k = i then v j else if k = j then v i else v k

/-- Apply one comparator. -/
def cmp {α : Type u} (le : α → α → Bool) (v : Nat → α) (c : Comparator) : Nat → α :=
  if le (v c.1) (v c.2) then v else swapAt v c.1 c.2

/-- Apply a network: its comparators, in list order. -/
def run {α : Type u} (le : α → α → Bool) (net : List Comparator) (v : Nat → α) : Nat → α :=
  net.foldl (cmp le) v

/-- The first `n` channels of `v` are in non-decreasing order. -/
def Sorted {α : Type u} (le : α → α → Bool) (n : Nat) (v : Nat → α) : Prop :=
  ∀ k, k + 1 < n → le (v k) (v (k + 1)) = true

/-- `le` is a total preorder (reflexivity follows from totality). -/
structure TotalPreorder {α : Type u} (le : α → α → Bool) : Prop where
  total : ∀ a b, le a b = true ∨ le b a = true
  trans : ∀ a b c, le a b = true → le b c = true → le a c = true

/-- `net` sorts `n` channels: for every key type, every total preorder and every input,
the first `n` output channels are in order. -/
def Sorts (n : Nat) (net : List Comparator) : Prop :=
  ∀ (α : Type u) (le : α → α → Bool), TotalPreorder le →
    ∀ v : Nat → α, Sorted le n (run le net v)

/-- Every comparator `(i, j)` of `net` has `i < j < n`. -/
def Valid (n : Nat) (net : List Comparator) : Bool :=
  net.all fun c => c.1 < c.2 && c.2 < n

/-- The order on `Bool` used for 0-1 inputs: `false < true`. -/
def le01 (a b : Bool) : Bool := !a || b

theorem TotalPreorder.refl {α : Type u} {le : α → α → Bool} (h : TotalPreorder le) (a : α) :
    le a a = true := by
  rcases h.total a a with h | h <;> exact h

theorem le01_total : TotalPreorder le01 where
  total a b := by cases a <;> cases b <;> decide
  trans a b c := by cases a <;> cases b <;> cases c <;> decide

/-! ## Basic lemmas -/

section
variable {α : Type u} (le : α → α → Bool)

@[simp] theorem run_nil (v : Nat → α) : run le [] v = v := rfl

@[simp] theorem run_cons (c : Comparator) (net : List Comparator) (v : Nat → α) :
    run le (c :: net) v = run le net (cmp le v c) := rfl

theorem run_append (a b : List Comparator) (v : Nat → α) :
    run le (a ++ b) v = run le b (run le a v) := by
  simp [run, List.foldl_append]

theorem run_flatten_cons (L : List Comparator) (Ls : List (List Comparator)) (v : Nat → α) :
    run le (L :: Ls).flatten v = run le Ls.flatten (run le L v) := by
  simp [List.flatten_cons, run_append]

theorem cmp_of_ne {v : Nat → α} {c : Comparator} {k : Nat} (h1 : k ≠ c.1) (h2 : k ≠ c.2) :
    cmp le v c k = v k := by
  unfold cmp swapAt; split <;> simp [h1, h2]

/-- A channel that no comparator touches keeps its key. -/
theorem run_of_untouched {net : List Comparator} {k : Nat}
    (h : ∀ c ∈ net, k ≠ c.1 ∧ k ≠ c.2) (v : Nat → α) : run le net v k = v k := by
  induction net generalizing v with
  | nil => rfl
  | cons c net ih =>
    rw [run_cons, ih (fun d hd => h d (List.mem_cons_of_mem _ hd))]
    exact cmp_of_ne le (h c List.mem_cons_self).1 (h c List.mem_cons_self).2

/-- Outputs on channels `< n` depend only on inputs on channels `< n` when every comparator
stays below `n`. -/
theorem run_congr {n : Nat} {net : List Comparator} (hv : ∀ c ∈ net, c.1 < n ∧ c.2 < n)
    {v w : Nat → α} (h : ∀ k, k < n → v k = w k) : ∀ k, k < n → run le net v k = run le net w k := by
  induction net generalizing v w with
  | nil => exact h
  | cons c net ih =>
    simp only [run_cons]
    apply ih (fun d hd => hv d (List.mem_cons_of_mem _ hd))
    intro k hk
    obtain ⟨h1, h2⟩ := hv c List.mem_cons_self
    unfold cmp swapAt
    rw [h c.1 h1, h c.2 h2]
    split
    · exact h k hk
    · simp only
      split
      · rfl
      · split
        · rfl
        · exact h k hk

/-- After a comparator `(i, j)`, channel `i` is `le` channel `j`. -/
theorem cmp_ordered {le : α → α → Bool} (hle : TotalPreorder le) (v : Nat → α) (c : Comparator) :
    le (cmp le v c c.1) (cmp le v c c.2) = true := by
  unfold cmp swapAt
  by_cases h : le (v c.1) (v c.2) = true
  · simp [h]
  · simp only [h]
    by_cases e : c.2 = c.1
    · rw [e]; simp [hle.refl]
    · simp [e]
      rcases hle.total (v c.1) (v c.2) with h' | h'
      · exact absurd h' h
      · exact h'

end

end Sortnet
