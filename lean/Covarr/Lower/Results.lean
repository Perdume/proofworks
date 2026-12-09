import Std.Tactic.BVDecide.Reflect
import Covarr.Catalog
import Covarr.Lower.Bounds
import Covarr.Lower.Cert

/-!
# Exact covering array numbers, proved

Each `can_*` theorem is `CANumberIs t k v N` for a range of `k`: an array with `N` rows
(a certificate from `crates/covarr/catalog/exact`, proved by the kernel through
`Covarr.check_sound`) and no array with `N - 1` rows.

The second half is a SAT refutation, checked inside Lean:

1. `Covarr.exists_normal`: if an array exists, one with row 0 zero and sorted rows exists.
2. `Covarr.Lower.not_exists_of_unsat`: such an array satisfies `encode N t k v`, so an
   unsatisfiable `encode` rules out every array.
3. `lrat_cert%` runs CaDiCaL at build time and hands its LRAT proof to
   `Std.Tactic.BVDecide.Reflect.verifyCert`, Lean's LRAT checker, whose soundness
   (`verifyCert_correct`) is proved in Lean's standard library.

Step 3 is evaluated with `native_decide`, exactly as `bv_decide` does: the checker runs as
compiled code and its `true` answer enters as an axiom (`…native_decide.ax_…`), so the Lean
compiler is trusted for these theorems. The kernel cannot run the checker itself, because
the LRAT parser is a `partial` function and the proofs reach millions of steps.

Monotonicity (`caExists_of_ge_cols`, `caExists_of_le`) extends one refutation and one
certificate to every `k` between them.
-/

namespace Covarr.Lower

open Std.Tactic.BVDecide.Reflect

/-- One refutation and one certificate give `CAN(t, k, v) = N` for `k₀ ≤ k ≤ k₁`. -/
theorem canNumberIs_range {N t v k₀ k₁ : Nat} (hno : ¬ CAExists (N - 1) t k₀ v)
    (hex : CAExists N t k₁ v) (htk : t ≤ k₀) (hv : 0 < v) :
    ∀ k, k₀ ≤ k → k ≤ k₁ → CANumberIs t k v N := by
  intro k h0 h1
  refine canNumberIs_of (caExists_of_ge_cols hex h1) (fun h => hno ?_) (by omega) hv
  exact caExists_of_ge_cols h h0

/-! ### Refutations (SAT + verified LRAT check)

`native_decide` is needed here and only here: the LRAT parser is `partial`, so the kernel
cannot evaluate `verifyCert`, and the proofs run to 157,373 steps (37 MB). Each docstring
gives the size of its check. -/

/-- No CA(3; 2, 2, 2). `native_decide` checks 19 LRAT steps (313 bytes) against 38 clauses. -/
theorem no_CA_3_2_2_2 : ¬ CAExists 3 2 2 2 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 3 2 2 2) (by native_decide))

/-- No CA(4; 2, 4, 2). `native_decide` checks 65 LRAT steps (1 KB) against 250 clauses. -/
theorem no_CA_4_2_4_2 : ¬ CAExists 4 2 4 2 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 4 2 4 2) (by native_decide))

/-- No CA(5; 2, 5, 2). `native_decide` checks 248 LRAT steps (7 KB) against 497 clauses. -/
theorem no_CA_5_2_5_2 : ¬ CAExists 5 2 5 2 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 5 2 5 2) (by native_decide))

/-- No CA(6; 2, 11, 2). `native_decide` checks 46,590 LRAT steps (5.7 MB) against 3,026 clauses. -/
theorem no_CA_6_2_11_2 : ¬ CAExists 6 2 11 2 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 6 2 11 2) (by native_decide))

/-- No CA(7; 3, 3, 2). `native_decide` checks 112 LRAT steps (3 KB) against 221 clauses. -/
theorem no_CA_7_3_3_2 : ¬ CAExists 7 3 3 2 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 7 3 3 2) (by native_decide))

/-- No CA(9; 3, 5, 2). `native_decide` checks 437 LRAT steps (13 KB) against 2,349 clauses. -/
theorem no_CA_9_3_5_2 : ¬ CAExists 9 3 5 2 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 9 3 5 2) (by native_decide))

/-- No CA(11; 3, 6, 2). `native_decide` checks 1,369 LRAT steps (95 KB) against 5,606 clauses. -/
theorem no_CA_11_3_6_2 : ¬ CAExists 11 3 6 2 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 11 3 6 2) (by native_decide))

/-- No CA(15; 4, 4, 2). `native_decide` checks 513 LRAT steps (38 KB) against 1,120 clauses. -/
theorem no_CA_15_4_4_2 : ¬ CAExists 15 4 4 2 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 15 4 4 2) (by native_decide))

/-- No CA(20; 4, 6, 2). `native_decide` checks 3,439 LRAT steps (687 KB) against 19,750 clauses. -/
theorem no_CA_20_4_6_2 : ¬ CAExists 20 4 6 2 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 20 4 6 2) (by native_decide))

/-- No CA(23; 4, 7, 2). `native_decide` checks 8,459 LRAT steps (1.3 MB) against 52,505 clauses. -/
theorem no_CA_23_4_7_2 : ¬ CAExists 23 4 7 2 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 23 4 7 2) (by native_decide))

/-- No CA(8; 2, 2, 3). `native_decide` checks 153 LRAT steps (6 KB) against 291 clauses. -/
theorem no_CA_8_2_2_3 : ¬ CAExists 8 2 2 3 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 8 2 2 3) (by native_decide))

/-- No CA(10; 2, 5, 3). `native_decide` checks 3,591 LRAT steps (684 KB) against 2,802 clauses. -/
theorem no_CA_10_2_5_3 : ¬ CAExists 10 2 5 3 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 10 2 5 3) (by native_decide))

/-- No CA(11; 2, 6, 3). `native_decide` checks 157,373 LRAT steps (36.7 MB) against 4,513 clauses. -/
theorem no_CA_11_2_6_3 : ¬ CAExists 11 2 6 3 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 11 2 6 3) (by native_decide))

/-- No CA(26; 3, 3, 3). `native_decide` checks 2,807 LRAT steps (513 KB) against 3,319 clauses. -/
theorem no_CA_26_3_3_3 : ¬ CAExists 26 3 3 3 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 26 3 3 3) (by native_decide))

/-- No CA(15; 2, 2, 4). `native_decide` checks 764 LRAT steps (42 KB) against 1,026 clauses. -/
theorem no_CA_15_2_2_4 : ¬ CAExists 15 2 2 4 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 15 2 2 4) (by native_decide))

/-- No CA(24; 2, 2, 5). `native_decide` checks 2,810 LRAT steps (414 KB) against 2,603 clauses. -/
theorem no_CA_24_2_2_5 : ¬ CAExists 24 2 2 5 :=
  not_exists_of_unsat (by decide) (by decide) (by decide)
    (verifyCert_correct _ (lrat_cert% 24 2 2 5) (by native_decide))

/-! ### Exact values -/

open Covarr.Catalog

theorem can_2_k_2_eq_4 : ∀ k, 2 ≤ k → k ≤ 3 → CANumberIs 2 k 2 4 :=
  canNumberIs_range no_CA_3_2_2_2 ⟨_, CA_4_2_3_2_isCA⟩ (by decide) (by decide)

theorem can_2_4_2_eq_5 : CANumberIs 2 4 2 5 :=
  canNumberIs_range no_CA_4_2_4_2 ⟨_, CA_5_2_4_2_isCA⟩ (by decide) (by decide) 4 (by decide) (by decide)

theorem can_2_k_2_eq_6 : ∀ k, 5 ≤ k → k ≤ 10 → CANumberIs 2 k 2 6 :=
  canNumberIs_range no_CA_5_2_5_2 ⟨_, CA_6_2_10_2_isCA⟩ (by decide) (by decide)

theorem can_2_k_2_eq_7 : ∀ k, 11 ≤ k → k ≤ 15 → CANumberIs 2 k 2 7 :=
  canNumberIs_range no_CA_6_2_11_2 ⟨_, CA_7_2_15_2_isCA⟩ (by decide) (by decide)

theorem can_3_k_2_eq_8 : ∀ k, 3 ≤ k → k ≤ 4 → CANumberIs 3 k 2 8 :=
  canNumberIs_range no_CA_7_3_3_2 ⟨_, CA_8_3_4_2_isCA⟩ (by decide) (by decide)

theorem can_3_5_2_eq_10 : CANumberIs 3 5 2 10 :=
  canNumberIs_range no_CA_9_3_5_2 ⟨_, CA_10_3_5_2_isCA⟩ (by decide) (by decide) 5 (by decide) (by decide)

/-- CAN(3, k, 2) = 12 for 6 ≤ k ≤ 11 (`research/covarr/REPORT.md` quotes k = 11). -/
theorem can_3_k_2_eq_12 : ∀ k, 6 ≤ k → k ≤ 11 → CANumberIs 3 k 2 12 :=
  canNumberIs_range no_CA_11_3_6_2 ⟨_, CA_12_3_11_2_isCA⟩ (by decide) (by decide)

theorem can_4_k_2_eq_16 : ∀ k, 4 ≤ k → k ≤ 5 → CANumberIs 4 k 2 16 :=
  canNumberIs_range no_CA_15_4_4_2 ⟨_, CA_16_4_5_2_isCA⟩ (by decide) (by decide)

theorem can_4_6_2_eq_21 : CANumberIs 4 6 2 21 :=
  canNumberIs_range no_CA_20_4_6_2 ⟨_, CA_21_4_6_2_isCA⟩ (by decide) (by decide) 6 (by decide) (by decide)

theorem can_4_k_2_eq_24 : ∀ k, 7 ≤ k → k ≤ 12 → CANumberIs 4 k 2 24 :=
  canNumberIs_range no_CA_23_4_7_2 ⟨_, CA_24_4_12_2_isCA⟩ (by decide) (by decide)

theorem can_2_k_3_eq_9 : ∀ k, 2 ≤ k → k ≤ 4 → CANumberIs 2 k 3 9 :=
  canNumberIs_range no_CA_8_2_2_3 ⟨_, CA_9_2_4_3_isCA⟩ (by decide) (by decide)

theorem can_2_5_3_eq_11 : CANumberIs 2 5 3 11 :=
  canNumberIs_range no_CA_10_2_5_3 ⟨_, CA_11_2_5_3_isCA⟩ (by decide) (by decide) 5 (by decide) (by decide)

theorem can_2_k_3_eq_12 : ∀ k, 6 ≤ k → k ≤ 7 → CANumberIs 2 k 3 12 :=
  canNumberIs_range no_CA_11_2_6_3 ⟨_, CA_12_2_7_3_isCA⟩ (by decide) (by decide)

theorem can_3_k_3_eq_27 : ∀ k, 3 ≤ k → k ≤ 4 → CANumberIs 3 k 3 27 :=
  canNumberIs_range no_CA_26_3_3_3 ⟨_, CA_27_3_4_3_isCA⟩ (by decide) (by decide)

theorem can_2_k_4_eq_16 : ∀ k, 2 ≤ k → k ≤ 5 → CANumberIs 2 k 4 16 :=
  canNumberIs_range no_CA_15_2_2_4 ⟨_, CA_16_2_5_4_isCA⟩ (by decide) (by decide)

theorem can_2_k_5_eq_25 : ∀ k, 2 ≤ k → k ≤ 6 → CANumberIs 2 k 5 25 :=
  canNumberIs_range no_CA_24_2_2_5 ⟨_, CA_25_2_6_5_isCA⟩ (by decide) (by decide)

end Covarr.Lower

/-! ### Trust base of each result: the three standard axioms plus the one `native_decide`
axiom of its SAT refutation. -/

/--
info: 'Covarr.Lower.can_2_k_2_eq_4' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_3_2_2_2._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_2_k_2_eq_4

/--
info: 'Covarr.Lower.can_2_4_2_eq_5' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_4_2_4_2._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_2_4_2_eq_5

/--
info: 'Covarr.Lower.can_2_k_2_eq_6' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_5_2_5_2._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_2_k_2_eq_6

/--
info: 'Covarr.Lower.can_2_k_2_eq_7' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_6_2_11_2._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_2_k_2_eq_7

/--
info: 'Covarr.Lower.can_3_k_2_eq_8' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_7_3_3_2._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_3_k_2_eq_8

/--
info: 'Covarr.Lower.can_3_5_2_eq_10' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_9_3_5_2._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_3_5_2_eq_10

/--
info: 'Covarr.Lower.can_3_k_2_eq_12' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_11_3_6_2._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_3_k_2_eq_12

/--
info: 'Covarr.Lower.can_4_k_2_eq_16' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_15_4_4_2._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_4_k_2_eq_16

/--
info: 'Covarr.Lower.can_4_6_2_eq_21' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_20_4_6_2._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_4_6_2_eq_21

/--
info: 'Covarr.Lower.can_4_k_2_eq_24' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_23_4_7_2._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_4_k_2_eq_24

/--
info: 'Covarr.Lower.can_2_k_3_eq_9' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_8_2_2_3._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_2_k_3_eq_9

/--
info: 'Covarr.Lower.can_2_5_3_eq_11' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_10_2_5_3._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_2_5_3_eq_11

/--
info: 'Covarr.Lower.can_2_k_3_eq_12' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_11_2_6_3._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_2_k_3_eq_12

/--
info: 'Covarr.Lower.can_3_k_3_eq_27' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_26_3_3_3._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_3_k_3_eq_27

/--
info: 'Covarr.Lower.can_2_k_4_eq_16' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_15_2_2_4._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_2_k_4_eq_16

/--
info: 'Covarr.Lower.can_2_k_5_eq_25' depends on axioms: [propext,
 Classical.choice,
 Quot.sound,
 Covarr.Lower.no_CA_24_2_2_5._native.native_decide.ax_1_1]
-/
#guard_msgs in #print axioms Covarr.Lower.can_2_k_5_eq_25
