/-
The definition of a locating array that every theorem in `Locarr` is about.

This file is the trusted specification: it is short on purpose and uses only `List`,
`Nat`, `Option` and `getD`, so it can be read against the definition in the literature.

Colbourn and McClary (2008): for an N x k array A whose column c holds symbols 0 .. v-1, a
2-way interaction is a choice of two columns a < b with a symbol u for column a and a
symbol w for column b; its row set rho(A, t) is the set of rows showing u in column a and
w in column b. For a set T of interactions, rho(A, T) is the union of the row sets of its
members (so rho(A, {}) is empty). A is a (1bar, 2)-locating array if for all sets T1, T2 of
interactions with |T1| <= 1 and |T2| <= 1,

    rho(A, T1) = rho(A, T2)  implies  T1 = T2.

A set of at most one interaction is an `Option Inter` here: `none` is the empty set and
`some t` is {t}. Taking T1 = {} shows that every interaction appears in some row, so a
(1bar, 2)-locating array is in particular a covering array of strength 2.
-/

namespace Locarr

/-- A 2-way interaction: column `a` shows symbol `u` and column `b` shows symbol `w`. -/
structure Inter where
  a : Nat
  b : Nat
  u : Nat
  w : Nat
  deriving DecidableEq, Repr

/-- `t` is an interaction of an array with `k` columns of `v` symbols: `a < b < k`, `u, w < v`.
(Requiring `a < b` makes each interaction, a set of two (column, symbol) pairs, appear once.) -/
def Inter.Valid (k v : Nat) (t : Inter) : Prop :=
  t.a < t.b ∧ t.b < k ∧ t.u < v ∧ t.w < v

/-- The row `r` shows the interaction `t`. -/
def Shows (r : List Nat) (t : Inter) : Prop :=
  r.getD t.a 0 = t.u ∧ r.getD t.b 0 = t.w

/-- Row `i` of `A` belongs to the row set of `T`, a set of at most one interaction
(`none` = the empty set, whose row set is empty). -/
def InRho (A : List (List Nat)) : Option Inter → Nat → Prop
  | none, _ => False
  | some t, i => Shows (A.getD i []) t

/-- A binary-or-larger (1bar, 2)-locating array LA(N; k, v): `N` rows of `k` symbols below `v`,
and any two sets of at most one interaction with the same row set are equal. -/
def IsLA (N k v : Nat) (A : List (List Nat)) : Prop :=
  A.length = N ∧
  (∀ r ∈ A, r.length = k ∧ ∀ c, c < k → r.getD c 0 < v) ∧
  ∀ T₁ T₂ : Option Inter,
    (∀ t, T₁ = some t → t.Valid k v) → (∀ t, T₂ = some t → t.Valid k v) →
    (∀ i, i < N → (InRho A T₁ i ↔ InRho A T₂ i)) → T₁ = T₂

/-- Some (1bar, 2)-LA(N; k, v) exists. -/
def LAExists (N k v : Nat) : Prop :=
  ∃ A, IsLA N k v A

/-- The smallest number of rows of a (1bar, 2)-locating array with `k` columns of `v` symbols
is `N`: an LA(N; k, v) exists and every LA(M; k, v) has `N ≤ M`. -/
def LANumberIs (k v N : Nat) : Prop :=
  LAExists N k v ∧ ∀ M A, IsLA M k v A → N ≤ M

end Locarr
