import Medianet.Packed

/-!
# What a kernel computes

`Program.Correct p`: for every type with a lawful linear order, every input allowed by
`p.pre`, and every value of the unwritten registers, the outputs of `p` are the entries of the
sorted input at the ranks `p.spec` asks for. `correct_of_check` derives it from one Boolean
computation, `checkProgram p k = true`, which `decide +kernel` evaluates in the Lean kernel.
-/

namespace Medianet

section
variable {α : Type} [LE α]

/-- `xs` is a list of columns of height `h` in column-major order, each sorted ascending. -/
def ColsSorted (h : Nat) (xs : List α) : Prop :=
  ∃ cols : List (List α), xs = cols.flatten ∧
    ∀ col ∈ cols, col.length = h ∧ col.Pairwise (· ≤ ·)

/-- The precondition of a `.mm` header. -/
def Pre.Holds : Pre → List α → Prop
  | .none, _ => True
  | .cols _ h, xs => ColsSorted h xs

end

/-- **Kernel correctness.** For every lawfully ordered `α`, every input `xs` of `p.n` values
allowed by `p.pre` and every initial value `d` of the non-input registers, output `i` of `p`
is element `ranks[i]` of `sort xs`, where `ranks = p.spec.ranks? p.n` (`[n / 2]` for a median
kernel, `[0, ..., n-1]` for a sorting network). -/
def Program.Correct (p : Program) : Prop :=
  ∀ (α : Type) [LE α] [DecidableLE α] [Min α] [Max α] [Std.IsLinearOrder α]
    [Std.LawfulOrderMin α] [Std.LawfulOrderMax α]
    (xs : List α), xs.length = p.n → p.pre.Holds xs → ∀ d : α,
      run min max p xs d = (p.spec.ranks? p.n).map (fun r => (sort xs).getD r d)

/-- How many threshold counts the check needs: outputs of rank `r` compare against `n - r`. -/
def Spec.tmax : Spec → Nat → Nat
  | .median, n => n - n / 2
  | _, n => n

/-- The whole check for one kernel. `k` columns are enumerated one count at a time instead of
bit-packed (`cover`), to keep every packed `Nat` under the kernel's size limit. -/
def checkProgram (p : Program) (k : Nat) : Bool :=
  let ranks := p.spec.ranks? p.n
  ranks.all (· < p.n) &&
    match p.pre with
    | .none => decide (k ≤ p.n) && check p ranks 1 p.n k (p.spec.tmax p.n)
    | .cols c h => c * h == p.n && decide (0 < h) && decide (k ≤ c) &&
        check p ranks h c k (p.spec.tmax p.n)

theorem length_flatten_const {β : Type} (h : Nat) :
    ∀ cols : List (List β), (∀ col ∈ cols, col.length = h) → cols.flatten.length = cols.length * h
  | [], _ => by simp
  | col :: cols, hc => by
    have := length_flatten_const h cols (fun c hc' => hc c (by simp [hc']))
    simp only [List.flatten_cons, List.length_append, List.length_cons, hc col (by simp), this]
    rw [Nat.succ_mul]; omega

theorem flatten_singletons {β : Type} : ∀ l : List β, (l.map (fun b => [b])).flatten = l
  | [] => rfl
  | b :: l => by simp [flatten_singletons l]

/-- The 0-1 half: what `checkProgram` establishes about 0-1 inputs. -/
theorem bool_of_check {p : Program} {k : Nat} (h : checkProgram p k = true) :
    ∀ bs : List Bool, bs.length = p.n →
      (match p.pre with
        | .none => True
        | .cols _ hgt => ∃ cols : List (List Bool), bs = cols.flatten ∧
            ∀ col ∈ cols, col.length = hgt ∧ col.Pairwise (fun a b => a = true → b = true)) →
      ∀ d, runBool p bs d = want01 bs.length (p.spec.ranks? p.n) bs := by
  intro bs hlen hpre d
  unfold checkProgram at h
  simp only [Bool.and_eq_true] at h
  obtain ⟨_, h⟩ := h
  cases hp : p.pre with
  | none =>
    rw [hp] at h
    simp only [Bool.and_eq_true, decide_eq_true_eq] at h
    have hflat : (bs.map (fun b => [b])).flatten = bs := flatten_singletons bs
    have := check_sound h.2 h.1 (bs.map (fun b => [b])) (by simp [hlen])
      (by
        intro col hcol
        rw [List.mem_map] at hcol
        obtain ⟨b, _, rfl⟩ := hcol
        exact ⟨rfl, List.pairwise_singleton _ _⟩) d
    rwa [hflat] at this
  | cols c hgt =>
    rw [hp] at h hpre
    simp only [Bool.and_eq_true, beq_iff_eq, decide_eq_true_eq] at h
    obtain ⟨⟨⟨hn, hpos⟩, hk⟩, hc⟩ := h
    obtain ⟨cols, rfl, hcols⟩ := hpre
    have hl := length_flatten_const hgt cols (fun col hcol => (hcols col hcol).1)
    have hC : cols.length = c := by
      rw [hl, ← hn] at hlen
      exact Nat.eq_of_mul_eq_mul_right hpos hlen
    exact check_sound hc hk cols hC hcols d

section
variable {α : Type} [LE α] [DecidableLE α] [Min α] [Max α] [Std.IsLinearOrder α]
  [Std.LawfulOrderMin α] [Std.LawfulOrderMax α]

/-- The rank form of correctness, for one input. -/
theorem rank_of_check {p : Program} {k : Nat} (h : checkProgram p k = true)
    (xs : List α) (hlen : xs.length = p.n) (hpre : p.pre.Holds xs) (d : α) :
    (run min max p xs d).length = (p.spec.ranks? p.n).length ∧
      ∀ i (hi : i < (run min max p xs d).length) (hr : i < (p.spec.ranks? p.n).length),
        IsRank xs (p.spec.ranks? p.n)[i] (run min max p xs d)[i] := by
  apply rank_of_bool
  intro f hf
  have hb := bool_of_check h (xs.map f) (by simp [hlen])
  rw [List.length_map] at hb
  apply hb
  cases hp : p.pre with
  | none => trivial
  | cols c hgt =>
    rw [hp] at hpre
    obtain ⟨cols, rfl, hcols⟩ := hpre
    refine ⟨cols.map (List.map f), by simp [List.map_flatten], ?_⟩
    intro col hcol
    simp only [List.mem_map] at hcol
    obtain ⟨col', hcol', rfl⟩ := hcol
    obtain ⟨hl, hs⟩ := hcols col' hcol'
    exact ⟨by simp [hl], List.Pairwise.map f (fun a b hab => hf a b hab) hs⟩

theorem ranks_lt_of_check {p : Program} {k : Nat} (h : checkProgram p k = true) :
    ∀ r ∈ p.spec.ranks? p.n, r < p.n := by
  unfold checkProgram at h
  simp only [Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at h
  exact h.1

end

/-- **`checkProgram p k = true` proves `p.Correct`.** -/
theorem correct_of_check {p : Program} {k : Nat} (h : checkProgram p k = true) : p.Correct := by
  intro α _ _ _ _ _ _ _ xs hlen hpre d
  obtain ⟨hl, hr⟩ := rank_of_check h xs hlen hpre d
  apply List.ext_getElem
  · simp [hl]
  · intro i h1 h2
    have hrank := hr i h1 (by simpa [hl] using h1)
    have hlt := ranks_lt_of_check h _ (List.getElem_mem (by simpa [hl] using h1))
    rw [← hrank.eq_sort (by omega)]
    simp [List.getD_eq_getElem?_getD, length_sort, hlen, hlt]

end Medianet
