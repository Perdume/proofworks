import Covarr.Lower.Normal
import Std.Sat.CNF

/-!
A CNF that is satisfiable whenever a CA(N; t, k, v) exists.

`encode N t k v : Std.Sat.CNF Nat` has three kinds of variables:

* order bits `xAtom i q`: bit `q` of `rowBits v` of row `i` (cell `(i, c)` holds a
  symbol `≥ s + 1` iff bit `c * (v - 1) + s` is set);
* coverage witnesses `yAtom S σ i`: row `i` shows tuple `σ` in columns `S`;
* prefix flags `eAtom i q`: rows `i` and `i + 1` agree on order bits `0 .. q`.

and four kinds of clauses: order-bit consistency, coverage (some row shows each
tuple, and a witness row really shows it), row 0 is zero, and consecutive rows are
lexicographically non-decreasing. The last two are the symmetry breaking of
`Covarr.Lower.Normal`.

`not_exists_of_unsat`: if `encode N t k v` is unsatisfiable, no CA(N; t, k, v)
exists. The proof maps a normal-form array (`exists_normal`) to an assignment
(`assign`) and checks every clause, so the encoding only has to be satisfiable
when an array exists; nothing about it has to be trusted.
-/

namespace Covarr.Lower

open Std.Sat

/-- A literal: variable and polarity. -/
abbrev Lit := Nat × Bool

/-! ### Variables -/

/-- Order bits per row. -/
def rowLen (k v : Nat) : Nat := k * (v - 1)

def xAtom (k v i q : Nat) : Nat := i * rowLen k v + q

/-- End of the order-bit variables. -/
def xEnd (N k v : Nat) : Nat := N * rowLen k v

/-- A number for (columns, symbols): digit `j` is `S[j] * v + σ[j]` in base `k * v`. -/
def keyOf (k v : Nat) : List Nat → List Nat → Nat
  | c :: cs, s :: ss => (c * v + s) + k * v * keyOf k v cs ss
  | _, _ => 0

/-- End of the coverage variables. -/
def yEnd (N t k v : Nat) : Nat := xEnd N k v + (k * v) ^ t * N

def yAtom (N k v : Nat) (S σ : List Nat) (i : Nat) : Nat := xEnd N k v + keyOf k v S σ * N + i

def eAtom (N t k v i q : Nat) : Nat := yEnd N t k v + i * rowLen k v + q

/-! ### Clauses -/

/-- Increasing selections of `t` elements of `l`. -/
def combos : Nat → List Nat → List (List Nat)
  | 0, _ => [[]]
  | _ + 1, [] => []
  | t + 1, c :: cs => (combos t cs).map (c :: ·) ++ combos (t + 1) cs

/-- All tuples of length `t` over symbols `0 .. v - 1`. -/
def tuples (v : Nat) : Nat → List (List Nat)
  | 0 => [[]]
  | t + 1 => (List.range v).flatMap fun s => (tuples v t).map (s :: ·)

/-- Cell `(i, c)` holds symbol `s`. -/
def cellLits (k v i c s : Nat) : List Lit :=
  (if 1 ≤ s then [(xAtom k v i (c * (v - 1) + (s - 1)), true)] else []) ++
  (if s + 1 < v then [(xAtom k v i (c * (v - 1) + s), false)] else [])

/-- `a ≥ s + 2 → a ≥ s + 1` in every cell. -/
def orderClauses (N k v : Nat) : List (List Lit) :=
  (List.range N).flatMap fun i => (List.range k).flatMap fun c => (List.range (v - 2)).map fun s =>
    [(xAtom k v i (c * (v - 1) + (s + 1)), false), (xAtom k v i (c * (v - 1) + s), true)]

/-- Every tuple has a witness row, and a witness row shows the tuple. -/
def coverClauses (N t k v : Nat) : List (List Lit) :=
  (combos t (List.range k)).flatMap fun S => (tuples v t).flatMap fun σ =>
    ((List.range N).map fun i => (yAtom N k v S σ i, true)) ::
    ((List.range N).flatMap fun i => (List.range t).flatMap fun j =>
      (cellLits k v i (S.getD j 0) (σ.getD j 0)).map fun l => [(yAtom N k v S σ i, false), l])

/-- Row 0 is all zeros. -/
def row0Clauses (k v : Nat) : List (List Lit) :=
  (List.range (rowLen k v)).map fun q => [(xAtom k v 0 q, false)]

/-- "Rows `i` and `i + 1` agree before bit `q`" as a clause prefix: empty for `q = 0`. -/
def preLits (N t k v i q : Nat) : List Lit :=
  if q = 0 then [] else [(eAtom N t k v i (q - 1), false)]

/-- Consecutive rows are lexicographically non-decreasing in their order bits. -/
def lexClauses (N t k v : Nat) : List (List Lit) :=
  (List.range (N - 1)).flatMap fun i => (List.range (rowLen k v)).flatMap fun q =>
    let a := xAtom k v i q
    let b := xAtom k v (i + 1) q
    let pre := preLits N t k v i q
    (pre ++ [(a, false), (b, true)]) ::
    (if q + 1 < rowLen k v then
      [pre ++ [(a, true), (b, true), (eAtom N t k v i q, true)],
       pre ++ [(a, false), (b, false), (eAtom N t k v i q, true)]]
    else [])

def clauses (N t k v : Nat) : List (List Lit) :=
  orderClauses N k v ++ coverClauses N t k v ++ row0Clauses k v ++ lexClauses N t k v

/-- The CNF. Clause `j` (from 0) is LRAT clause `j + 1`, variable `x` is DIMACS `x + 1`. -/
def encode (N t k v : Nat) : CNF Nat :=
  ⟨(clauses N t k v).toArray.map CNF.Clause.ofLiterals⟩

/-- DIMACS text of `encode N t k v`, for the SAT solver. -/
def dimacs (N t k v : Nat) : String :=
  let cls := clauses N t k v
  let lit (l : Lit) : String := if l.2 then toString (l.1 + 1) else "-" ++ toString (l.1 + 1)
  let body := cls.foldl (fun acc c => acc ++ " ".intercalate (c.map lit) ++ " 0\n") ""
  s!"p cnf {yEnd N t k v + N * rowLen k v} {cls.length}\n" ++ body

/-! ### The assignment of a normal-form array -/

/-- Digits of a key, as (column, symbol) pairs. -/
def decodeKey (k v : Nat) : Nat → Nat → List (Nat × Nat)
  | 0, _ => []
  | t + 1, key => ((key % (k * v)) / v, (key % (k * v)) % v) :: decodeKey k v t (key / (k * v))

def cellIs (C : List (List Nat)) (i c s : Nat) : Bool := (C.getD i []).getD c 0 == s

def assign (C : List (List Nat)) (N t k v : Nat) (a : Nat) : Bool :=
  if a < xEnd N k v then
    (rowBits v (C.getD (a / rowLen k v) [])).getD (a % rowLen k v) false
  else if a < yEnd N t k v then
    (decodeKey k v t ((a - xEnd N k v) / N)).all fun cs => cellIs C ((a - xEnd N k v) % N) cs.1 cs.2
  else
    let p := a - yEnd N t k v
    (rowBits v (C.getD (p / rowLen k v) [])).take (p % rowLen k v + 1) ==
      (rowBits v (C.getD (p / rowLen k v + 1) [])).take (p % rowLen k v + 1)

/-! ### Lemmas about the variables -/

theorem div_mod_of_lt {L i q : Nat} (h : q < L) : (i * L + q) / L = i ∧ (i * L + q) % L = q := by
  have hL : 0 < L := by omega
  constructor
  · rw [Nat.add_comm, Nat.add_mul_div_right _ _ hL, Nat.div_eq_of_lt h, Nat.zero_add]
  · rw [Nat.add_comm, Nat.add_mul_mod_self_right, Nat.mod_eq_of_lt h]

theorem assign_x (C : List (List Nat)) {N t k v i q : Nat} (hi : i < N) (hq : q < rowLen k v) :
    assign C N t k v (xAtom k v i q) = (rowBits v (C.getD i [])).getD q false := by
  have hlt : xAtom k v i q < xEnd N k v := by
    unfold xAtom xEnd
    have : (i + 1) * rowLen k v ≤ N * rowLen k v := Nat.mul_le_mul_right _ hi
    rw [Nat.succ_mul] at this
    omega
  obtain ⟨h1, h2⟩ := div_mod_of_lt (i := i) hq
  simp only [assign, xAtom] at hlt ⊢
  simp only [hlt, ↓reduceIte, h1, h2]

theorem keyOf_lt (k v : Nat) (hB : 0 < k * v) : ∀ S σ : List Nat, S.length = σ.length →
    (∀ c ∈ S, c < k) → (∀ s ∈ σ, s < v) → keyOf k v S σ < (k * v) ^ S.length
  | [], [], _, _, _ => by simp [keyOf]
  | c :: cs, s :: ss, hl, hc, hs => by
    have ih := keyOf_lt k v hB cs ss (by simpa using hl) (fun c' h => hc c' (by simp [h]))
      (fun s' h => hs s' (by simp [h]))
    have hc0 : c < k := hc c (by simp)
    have hs0 : s < v := hs s (by simp)
    have hd : c * v + s < k * v := by
      have : (c + 1) * v ≤ k * v := Nat.mul_le_mul_right _ hc0
      rw [Nat.succ_mul] at this
      omega
    simp only [keyOf, List.length_cons, Nat.pow_succ]
    have : k * v * (keyOf k v cs ss + 1) ≤ k * v * (k * v) ^ cs.length :=
      Nat.mul_le_mul_left _ ih
    rw [Nat.mul_add, Nat.mul_one] at this
    rw [Nat.mul_comm ((k * v) ^ cs.length)]
    omega
  | [], _ :: _, hl, _, _ => by simp at hl
  | _ :: _, [], hl, _, _ => by simp at hl

theorem decodeKey_keyOf (k v : Nat) (hv : 0 < v) (hB : 0 < k * v) : ∀ S σ : List Nat,
    S.length = σ.length → (∀ c ∈ S, c < k) → (∀ s ∈ σ, s < v) →
    decodeKey k v S.length (keyOf k v S σ) = S.zip σ
  | [], [], _, _, _ => by simp [decodeKey]
  | c :: cs, s :: ss, hl, hc, hs => by
    have ih := decodeKey_keyOf k v hv hB cs ss (by simpa using hl)
      (fun c' h => hc c' (by simp [h])) (fun s' h => hs s' (by simp [h]))
    have hc0 : c < k := hc c (by simp)
    have hs0 : s < v := hs s (by simp)
    have hd : c * v + s < k * v := by
      have : (c + 1) * v ≤ k * v := Nat.mul_le_mul_right _ hc0
      rw [Nat.succ_mul] at this
      omega
    simp only [keyOf, List.length_cons, decodeKey, List.zip_cons_cons]
    rw [Nat.add_mul_mod_self_left, Nat.mod_eq_of_lt hd, Nat.add_mul_div_left _ _ hB,
      Nat.div_eq_of_lt hd, Nat.zero_add, ih]
    have h1 : (c * v + s) / v = c := by
      rw [Nat.add_comm, Nat.add_mul_div_right _ _ hv, Nat.div_eq_of_lt hs0, Nat.zero_add]
    have h2 : (c * v + s) % v = s := by
      rw [Nat.add_comm, Nat.add_mul_mod_self_right, Nat.mod_eq_of_lt hs0]
    rw [h1, h2]
  | [], _ :: _, hl, _, _ => by simp at hl
  | _ :: _, [], hl, _, _ => by simp at hl

theorem assign_y (C : List (List Nat)) {N t k v : Nat} (hv : 0 < v) (hB : 0 < k * v)
    {S σ : List Nat} (hS : S.length = t) (hσ : σ.length = t)
    (hSk : ∀ c ∈ S, c < k) (hσv : ∀ s ∈ σ, s < v) {i : Nat} (hi : i < N) :
    assign C N t k v (yAtom N k v S σ i) = (S.zip σ).all fun cs => cellIs C i cs.1 cs.2 := by
  have hkey := keyOf_lt k v hB S σ (by omega) hSk hσv
  rw [hS] at hkey
  have hge : ¬ yAtom N k v S σ i < xEnd N k v := by unfold yAtom; omega
  have hlt : yAtom N k v S σ i < yEnd N t k v := by
    unfold yAtom yEnd
    have : (keyOf k v S σ + 1) * N ≤ (k * v) ^ t * N := Nat.mul_le_mul_right _ hkey
    rw [Nat.succ_mul] at this
    omega
  have hp : yAtom N k v S σ i - xEnd N k v = keyOf k v S σ * N + i := by unfold yAtom; omega
  obtain ⟨h1, h2⟩ := div_mod_of_lt (i := keyOf k v S σ) hi
  simp only [assign, hge, hlt, ↓reduceIte, hp, h1, h2]
  rw [← hS, decodeKey_keyOf k v hv hB S σ (by omega) hSk hσv]

theorem assign_e (C : List (List Nat)) {N t k v i q : Nat} (hq : q < rowLen k v) :
    assign C N t k v (eAtom N t k v i q) =
      ((rowBits v (C.getD i [])).take (q + 1) == (rowBits v (C.getD (i + 1) [])).take (q + 1)) := by
  have h1 : ¬ eAtom N t k v i q < xEnd N k v := by unfold eAtom yEnd; omega
  have h2 : ¬ eAtom N t k v i q < yEnd N t k v := by unfold eAtom; omega
  have hp : eAtom N t k v i q - yEnd N t k v = i * rowLen k v + q := by unfold eAtom; omega
  obtain ⟨h3, h4⟩ := div_mod_of_lt (i := i) hq
  simp only [assign, h1, h2, ↓reduceIte, hp, h3, h4]

/-! ### Order bits of a cell -/

theorem getD_append_left' {α : Type} {l₁ l₂ : List α} {i : Nat} (d : α) (h : i < l₁.length) :
    (l₁ ++ l₂).getD i d = l₁.getD i d := by
  simp [List.getD_eq_getElem?_getD, List.getElem?_append_left h]

theorem getD_append_right' {α : Type} {l₁ l₂ : List α} {i : Nat} (d : α) (h : l₁.length ≤ i) :
    (l₁ ++ l₂).getD i d = l₂.getD (i - l₁.length) d := by
  simp [List.getD_eq_getElem?_getD, List.getElem?_append_right h]

theorem rowBits_getD (v : Nat) : ∀ (r : List Nat) (c s : Nat), c < r.length → s < v - 1 →
    (rowBits v r).getD (c * (v - 1) + s) false = decide (s + 1 ≤ r.getD c 0)
  | [], c, _, h, _ => absurd h (Nat.not_lt_zero c)
  | a :: r, 0, s, _, hs => by
    simp only [rowBits, List.flatMap_cons, Nat.zero_mul, Nat.zero_add, List.getD_cons_zero]
    rw [getD_append_left' _ (by rw [length_ordBits]; exact hs)]
    simp [ordBits, List.getD_eq_getElem?_getD, hs]
  | a :: r, c + 1, s, hc, hs => by
    simp only [rowBits, List.flatMap_cons, List.getD_cons_succ, List.length_cons] at *
    rw [getD_append_right' _ (by rw [length_ordBits, Nat.succ_mul]; omega), length_ordBits]
    have : (c + 1) * (v - 1) + s - (v - 1) = c * (v - 1) + s := by rw [Nat.succ_mul]; omega
    rw [this]
    exact rowBits_getD v r c s (by omega) hs

/-- When cell `(i, c)` holds `s`, every literal of `cellLits k v i c s` is true. -/
theorem cellLits_true (C : List (List Nat)) {N t k v i c s : Nat} (hv : 2 ≤ v) (hi : i < N)
    (hrow : (C.getD i []).length = k) (hc : c < k) (hs : s < v)
    (hcell : (C.getD i []).getD c 0 = s) :
    ∀ l ∈ cellLits k v i c s, assign C N t k v l.1 = l.2 := by
  have hcol : ∀ s', s' < v - 1 → c * (v - 1) + s' < rowLen k v := by
    intro s' hs'
    unfold rowLen
    have : (c + 1) * (v - 1) ≤ k * (v - 1) := Nat.mul_le_mul_right _ hc
    rw [Nat.succ_mul] at this
    omega
  intro l hl
  simp only [cellLits, List.mem_append] at hl
  rcases hl with hl | hl
  · split at hl
    · simp only [List.mem_singleton] at hl
      subst hl
      rw [assign_x C hi (hcol _ (by omega)), rowBits_getD v _ c _ (by omega) (by omega), hcell]
      simp
      omega
    · simp at hl
  · split at hl
    · simp only [List.mem_singleton] at hl
      subst hl
      rw [assign_x C hi (hcol _ (by omega)), rowBits_getD v _ c _ (by omega) (by omega), hcell]
      simp
    · simp at hl

/-! ### Lexicographic facts -/

theorem lexLe_step : ∀ (a b : List Bool) (q : Nat), lexLe a b = true → a.take q = b.take q →
    q < a.length → q < b.length → a.getD q false = true → b.getD q false = true
  | [], _, q, _, _, h, _, _ => absurd h (Nat.not_lt_zero q)
  | _ :: _, [], q, _, _, _, h, _ => absurd h (Nat.not_lt_zero q)
  | x :: xs, y :: ys, 0, hle, _, _, _, hx => by
    simp only [List.getD_cons_zero] at *
    subst hx
    cases y <;> simp_all [lexLe]
  | x :: xs, y :: ys, q + 1, hle, htake, h1, h2, hx => by
    simp only [List.take_succ_cons, List.cons.injEq] at htake
    obtain ⟨rfl, htake⟩ := htake
    simp only [List.getD_cons_succ, List.length_cons] at *
    have hle' : lexLe xs ys = true := by cases x <;> simp_all [lexLe]
    exact lexLe_step xs ys q hle' htake (by omega) (by omega) hx

theorem take_succ_eq {a b : List Bool} {q : Nat} (h : a.take q = b.take q) (ha : q < a.length)
    (hb : q < b.length) (heq : a.getD q false = b.getD q false) :
    a.take (q + 1) = b.take (q + 1) := by
  rw [List.take_add_one, List.take_add_one, h, List.getElem?_eq_getElem ha, List.getElem?_eq_getElem hb]
  simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem ha,
    List.getElem?_eq_getElem hb, Option.getD_some] at heq
  rw [heq]

/-! ### Soundness of the encoding -/

theorem mem_combos : ∀ (t : Nat) (l S : List Nat), S ∈ combos t l → S.length = t ∧ S.Sublist l
  | 0, _, S, h => by simp [combos] at h; subst h; simp
  | _ + 1, [], S, h => by simp [combos] at h
  | t + 1, c :: cs, S, h => by
    simp only [combos, List.mem_append, List.mem_map] at h
    rcases h with ⟨S', hS', rfl⟩ | h
    · obtain ⟨h1, h2⟩ := mem_combos t cs S' hS'
      exact ⟨by simp [h1], h2.cons_cons c⟩
    · obtain ⟨h1, h2⟩ := mem_combos (t + 1) cs S h
      exact ⟨h1, h2.cons c⟩

theorem mem_tuples (v : Nat) : ∀ (t : Nat) (σ : List Nat), σ ∈ tuples v t →
    σ.length = t ∧ ∀ s ∈ σ, s < v
  | 0, σ, h => by simp [tuples] at h; subst h; simp
  | t + 1, σ, h => by
    simp only [tuples, List.mem_flatMap, List.mem_range, List.mem_map] at h
    obtain ⟨s, hs, σ', hσ', rfl⟩ := h
    obtain ⟨h1, h2⟩ := mem_tuples v t σ' hσ'
    refine ⟨by simp [h1], fun x hx => ?_⟩
    simp only [List.mem_cons] at hx
    rcases hx with rfl | hx
    · exact hs
    · exact h2 x hx

theorem getD_mem'' {α : Type} {l : List α} {i : Nat} (d : α) (h : i < l.length) :
    l.getD i d ∈ l := getD_mem' d h

theorem clauses_sat {N t k v : Nat} {C : List (List Nat)} (hN : 0 < N) (hk : 0 < k) (hv : 2 ≤ v)
    (hC : IsUniformCA N t k v C) (hn : Normal v C) :
    ∀ cl ∈ clauses N t k v, ∃ l ∈ cl, assign C N t k v l.1 = l.2 := by
  obtain ⟨hlen, hrows, hcov⟩ := hC
  have hB : 0 < k * v := Nat.mul_pos hk (by omega)
  have hrowk : ∀ i, i < N → (C.getD i []).length = k := fun i hi => by
    simpa using (hrows _ (getD_mem' (i := i) [] (by omega))).1
  have hrowv : ∀ i c, i < N → c < k → (C.getD i []).getD c 0 < v := fun i c hi hc => by
    have := (hrows _ (getD_mem' (i := i) [] (by omega))).2 c (by simpa using hc)
    rwa [getD_replicate_of_lt k v 0 hc] at this
  have hbitsLen : ∀ i, i < N → (rowBits v (C.getD i [])).length = rowLen k v := fun i hi => by
    rw [length_rowBits, hrowk i hi]; rfl
  intro cl hcl
  simp only [clauses, List.mem_append] at hcl
  rcases hcl with ((hcl | hcl) | hcl) | hcl
  · -- order bits are consistent
    simp only [orderClauses, List.mem_flatMap, List.mem_range, List.mem_map] at hcl
    obtain ⟨i, hi, c, hc, s, hs, rfl⟩ := hcl
    have hcol : ∀ s', s' < v - 1 → c * (v - 1) + s' < rowLen k v := by
      intro s' hs'
      unfold rowLen
      have : (c + 1) * (v - 1) ≤ k * (v - 1) := Nat.mul_le_mul_right _ hc
      rw [Nat.succ_mul] at this
      omega
    by_cases hbit : (C.getD i []).getD c 0 ≥ s + 2
    · refine ⟨_, List.mem_cons_of_mem _ (List.mem_singleton_self _), ?_⟩
      rw [assign_x C hi (hcol s (by omega)),
        rowBits_getD v _ c s (by rw [hrowk i hi]; exact hc) (by omega)]
      exact decide_eq_true (by omega)
    · refine ⟨_, List.mem_cons_self .., ?_⟩
      rw [assign_x C hi (hcol (s + 1) (by omega)),
        rowBits_getD v _ c (s + 1) (by rw [hrowk i hi]; exact hc) (by omega)]
      exact decide_eq_false (by omega)
  · -- coverage
    simp only [coverClauses, List.mem_flatMap, List.mem_cons] at hcl
    obtain ⟨S, hS, σ, hσ, hcl⟩ := hcl
    obtain ⟨hSl, hSsub⟩ := mem_combos t _ S hS
    obtain ⟨hσl, hσv⟩ := mem_tuples v t σ hσ
    have hSk : ∀ c ∈ S, c < k := fun c hc => List.mem_range.mp (hSsub.subset hc)
    have hSpw : S.Pairwise (· < ·) := List.Pairwise.sublist hSsub List.pairwise_lt_range
    have hSj : ∀ j, j < t → S.getD j 0 < k := fun j hj => hSk _ (getD_mem' _ (by omega))
    have hσj : ∀ j, j < t → σ.getD j 0 < v := fun j hj => hσv _ (getD_mem' _ (by omega))
    -- the witness variable of row `i` is true iff row `i` shows `σ` on `S`
    have hy : ∀ i, i < N → (assign C N t k v (yAtom N k v S σ i) = true ↔
        ∀ j, j < t → (C.getD i []).getD (S.getD j 0) 0 = σ.getD j 0) := by
      intro i hi
      rw [assign_y C (by omega) hB hSl hσl hSk hσv hi, List.all_eq_true]
      constructor
      · intro h j hj
        have hmem : (S.getD j 0, σ.getD j 0) ∈ S.zip σ := by
          simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (by omega : j < S.length),
            List.getElem?_eq_getElem (by omega : j < σ.length), Option.getD_some]
          exact List.mem_iff_getElem.mpr ⟨j, by simp; omega, by simp⟩
        simpa [cellIs] using h _ hmem
      · intro h cs hcs
        obtain ⟨j, hj, rfl⟩ := List.mem_iff_getElem.mp hcs
        simp only [List.length_zip] at hj
        have := h j (by omega)
        simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (by omega : j < S.length),
          List.getElem?_eq_getElem (by omega : j < σ.length), Option.getD_some] at this
        simp [cellIs, this]
    rcases hcl with rfl | hcl
    · -- some row is a witness
      obtain ⟨r, hr, hm⟩ := hcov S σ hSl hSpw (by simpa using hSk) hσl (fun j hj => by
        rw [getD_replicate_of_lt k v 0 (hSj j hj)]; exact hσj j hj)
      obtain ⟨i, hi, rfl⟩ := List.getElem_of_mem hr
      refine ⟨(yAtom N k v S σ i, true), List.mem_map.mpr ⟨i, List.mem_range.mpr (by omega), rfl⟩, ?_⟩
      apply (hy i (by omega)).mpr
      intro j hj
      rw [getD_eq_getElem'' [] hi]
      exact hm j hj
    · -- a witness row shows the tuple
      simp only [List.mem_range, List.mem_map] at hcl
      obtain ⟨i, hi, j, hj, l, hl, rfl⟩ := hcl
      by_cases hyi : assign C N t k v (yAtom N k v S σ i) = true
      · refine ⟨l, List.mem_cons_of_mem _ (List.mem_singleton_self _), ?_⟩
        exact cellLits_true C hv hi (hrowk i hi) (hSj j hj) (hσj j hj) ((hy i hi).mp hyi j hj) l hl
      · exact ⟨_, List.mem_cons_self .., by simpa using hyi⟩
  · -- row 0 is zero
    simp only [row0Clauses, List.mem_map, List.mem_range] at hcl
    obtain ⟨q, hq, rfl⟩ := hcl
    refine ⟨_, List.mem_singleton_self _, ?_⟩
    rw [assign_x C hN hq]
    have hq' : q < (rowBits v (C.getD 0 [])).length := by rw [hbitsLen 0 hN]; exact hq
    exact hn.1 _ (getD_mem' _ hq')
  · -- lexicographic order
    simp only [lexClauses, List.mem_flatMap, List.mem_range] at hcl
    obtain ⟨i, hi, q, hq, hcl⟩ := hcl
    obtain ⟨a, ha_eq⟩ : ∃ a, rowBits v (C.getD i []) = a := ⟨_, rfl⟩
    obtain ⟨b, hb_eq⟩ : ∃ b, rowBits v (C.getD (i + 1) []) = b := ⟨_, rfl⟩
    have hle : lexLe a b = true := by rw [← ha_eq, ← hb_eq]; exact hn.2 i (by omega)
    have ha : a.length = rowLen k v := by rw [← ha_eq]; exact hbitsLen i (by omega)
    have hb : b.length = rowLen k v := by rw [← hb_eq]; exact hbitsLen (i + 1) (by omega)
    have hxa : assign C N t k v (xAtom k v i q) = a.getD q false := by
      rw [assign_x C (by omega) hq, ha_eq]
    have hxb : assign C N t k v (xAtom k v (i + 1) q) = b.getD q false := by
      rw [assign_x C (by omega) hq, hb_eq]
    have hea : ∀ q', q' < rowLen k v →
        assign C N t k v (eAtom N t k v i q') = (a.take (q' + 1) == b.take (q' + 1)) := by
      intro q' hq'
      rw [assign_e C hq', ha_eq, hb_eq]
    -- either rows `i` and `i + 1` differ before `q` (a `pre` literal is true) or they agree
    have hpre : ∀ rest : List Lit, (a.take q = b.take q → ∃ l ∈ rest, assign C N t k v l.1 = l.2) →
        ∃ l ∈ preLits N t k v i q ++ rest, assign C N t k v l.1 = l.2 := by
      intro rest hrest
      by_cases htq : a.take q = b.take q
      · obtain ⟨l, hl, h⟩ := hrest htq
        exact ⟨l, List.mem_append_right _ hl, h⟩
      · have hq0 : q ≠ 0 := by intro h; subst h; simp at htq
        refine ⟨(eAtom N t k v i (q - 1), false), by simp [preLits, hq0], ?_⟩
        rw [hea (q - 1) (by omega)]
        have : q - 1 + 1 = q := by omega
        rw [this]
        simpa using htq
    have hagree : ∀ (h : a.take q = b.take q), a.getD q false = b.getD q false →
        assign C N t k v (eAtom N t k v i q) = true := by
      intro h heq
      rw [hea q hq]
      simpa using take_succ_eq h (by omega) (by omega) heq
    simp only [List.mem_cons] at hcl
    rcases hcl with rfl | hcl
    · apply hpre
      intro htq
      by_cases haq : a.getD q false = true
      · exact ⟨(xAtom k v (i + 1) q, true), by simp,
          by rw [hxb]; exact lexLe_step a b q hle htq (by omega) (by omega) haq⟩
      · exact ⟨(xAtom k v i q, false), by simp, by rw [hxa]; simpa using haq⟩
    · split at hcl
      · simp only [List.mem_cons, List.not_mem_nil, or_false] at hcl
        rcases hcl with rfl | rfl
        · apply hpre
          intro htq
          by_cases haq : a.getD q false = true
          · exact ⟨(xAtom k v i q, true), by simp, by rw [hxa]; exact haq⟩
          · by_cases hbq : b.getD q false = true
            · exact ⟨(xAtom k v (i + 1) q, true), by simp, by rw [hxb]; exact hbq⟩
            · exact ⟨(eAtom N t k v i q, true), by simp,
                hagree htq (by rw [Bool.eq_false_iff.mpr haq, Bool.eq_false_iff.mpr hbq])⟩
        · apply hpre
          intro htq
          by_cases haq : a.getD q false = true
          · by_cases hbq : b.getD q false = true
            · exact ⟨(eAtom N t k v i q, true), by simp, hagree htq (by rw [haq, hbq])⟩
            · exact ⟨(xAtom k v (i + 1) q, false), by simp, by rw [hxb]; simpa using hbq⟩
          · exact ⟨(xAtom k v i q, false), by simp, by rw [hxa]; simpa using haq⟩
      · simp at hcl

theorem encode_sat {N t k v : Nat} {C : List (List Nat)} (hN : 0 < N) (hk : 0 < k) (hv : 2 ≤ v)
    (hC : IsUniformCA N t k v C) (hn : Normal v C) :
    (encode N t k v).eval (assign C N t k v) = true := by
  simp only [encode, CNF.eval, Array.all_map, List.all_toArray, List.all_eq_true]
  intro cl hcl
  obtain ⟨l, hl, h⟩ := clauses_sat hN hk hv hC hn cl hcl
  simp only [Function.comp, CNF.Clause.eval, CNF.Clause.literals_ofLiterals, List.any_eq_true]
  exact ⟨l, hl, by simp [h]⟩

/-- If the CNF is unsatisfiable, no CA(N; t, k, v) exists. -/
theorem not_exists_of_unsat {N t k v : Nat} (hN : 0 < N) (hk : 0 < k) (hv : 2 ≤ v)
    (h : (encode N t k v).Unsat) : ¬ CAExists N t k v := by
  rintro ⟨A, hA⟩
  obtain ⟨C, hC, hn⟩ := exists_normal hA hN
  have := h (assign C N t k v)
  rw [encode_sat hN hk hv hC hn] at this
  exact Bool.noConfusion this

end Covarr.Lower
