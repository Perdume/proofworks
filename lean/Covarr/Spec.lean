/-
The definition of a covering array that every theorem in `Covarr` is about.

This file is the trusted specification: it is short on purpose and uses only
`List`, `Nat` and `getD`, so it can be read against the textbook definition.

A covering array CA(N; t, (v_1, ..., v_k)) is an N x k array whose column c
holds symbols 0 .. v_c - 1, such that for every choice of t columns
c_1 < ... < c_t and every tuple (x_1, ..., x_t) with x_j < v_{c_j}, some row
shows x_j in column c_j for every j. The uniform case CA(N; t, k, v) has every
v_c = v.
-/

namespace Covarr

/-- `A` is a covering array of strength `t` whose column `c` has
`levels.getD c 0` symbols. Rows are lists of symbols; `A.length` is N and
`levels.length` is k. -/
def IsCA (t : Nat) (levels : List Nat) (A : List (List Nat)) : Prop :=
  -- every row has k entries, and the entry in column c is below v_c
  (∀ r ∈ A, r.length = levels.length ∧
      ∀ c, c < levels.length → r.getD c 0 < levels.getD c 0) ∧
  -- every t increasing columns and every tuple of symbols for them occur in some row
  ∀ cols x : List Nat,
    cols.length = t → cols.Pairwise (· < ·) → (∀ c ∈ cols, c < levels.length) →
    x.length = t → (∀ j, j < t → x.getD j 0 < levels.getD (cols.getD j 0) 0) →
    ∃ r ∈ A, ∀ j, j < t → r.getD (cols.getD j 0) 0 = x.getD j 0

/-- A covering array CA(N; t, k, v): `N` rows, `k` columns, `v` symbols each. -/
def IsUniformCA (N t k v : Nat) (A : List (List Nat)) : Prop :=
  A.length = N ∧ IsCA t (List.replicate k v) A

/-- Some CA(N; t, k, v) exists. -/
def CAExists (N t k v : Nat) : Prop :=
  ∃ A, IsUniformCA N t k v A

/-- The covering array number CAN(t, k, v) is `N`: a CA(N; t, k, v) exists and
every CA(M; t, k, v) has `M ≥ N`. -/
def CANumberIs (t k v N : Nat) : Prop :=
  CAExists N t k v ∧ ∀ M A, IsUniformCA M t k v A → N ≤ M

end Covarr
