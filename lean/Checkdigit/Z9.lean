import Checkdigit.Reduce
import Checkdigit.Table

/-!
# A decimal code of length 4 that detects single errors, transpositions and twin errors

Verhoeff (*Error detecting decimal codes*, Mathematisch Centrum 1969, §1.5) gave decimal codes of
length 3 with one check digit that detect all single errors, adjacent transpositions and twin
errors, and wrote that none of length 4 was known. Dunning (arXiv:2312.12116) still lists the
length-4 case as open. `research/checkdigit` found one by SAT under a symmetry
(`codes/q10_L4_TW_z9.txt`, RESULTS.md section 1); this file proves its properties from the
definitions, with every finite check run by the kernel (`decide +kernel`, no `native_decide`).

* `z9_detects`: `CheckCode z9` detects every single error, adjacent transposition and twin error.
* `z9_slices`: fixing the first digit gives ten length-3 codes with the same three properties;
  they are pairwise disjoint and together contain every word of length 3.
* `z9_shift`: the symmetry the search imposed, `f (a+1) (b+1) (c+1) = f a b c + 1` with `+1`
  cyclic on `0, …, 8` and fixing `9`.
-/

namespace Checkdigit

/-- Hex digit `c` (from the left) of row `10 a + b` of `z9Rows`; always below 10
(`z9Digit_lt`). -/
def z9Digit (a b c : Nat) : Nat := (z9Rows.getD (10 * a + b) 0 >>> (4 * (9 - c))) % 16

theorem z9Digit_lt : ∀ a b c : Fin 10, z9Digit a b c < 10 := by decide +kernel

/-- The check function of the code `codes/q10_L4_TW_z9.txt`. -/
def z9 (a b c : Fin 10) : Fin 10 := ⟨z9Digit a b c % 10, Nat.mod_lt _ (by decide)⟩

theorem z9_val (a b c : Fin 10) : (z9 a b c).val = z9Digit a b c :=
  Nat.mod_eq_of_lt (z9Digit_lt a b c)

/-! The conditions of `Checkdigit.Reduce`, each a finite check. -/

theorem z9_inj0 : ∀ a a' b c : Fin 10, a ≠ a' → z9 a b c ≠ z9 a' b c := by decide +kernel
theorem z9_inj1 : ∀ a b b' c : Fin 10, b ≠ b' → z9 a b c ≠ z9 a b' c := by decide +kernel
theorem z9_inj2 : ∀ a b c c' : Fin 10, c ≠ c' → z9 a b c ≠ z9 a b c' := by decide +kernel
theorem z9_t01 : ∀ a b c : Fin 10, a ≠ b → z9 a b c ≠ z9 b a c := by decide +kernel
theorem z9_t12 : ∀ a b c : Fin 10, b ≠ c → z9 a b c ≠ z9 a c b := by decide +kernel
theorem z9_t23 : ∀ a b c : Fin 10, z9 a b c ≠ c → z9 a b (z9 a b c) ≠ c := by decide +kernel
theorem z9_w01 : ∀ a b c : Fin 10, a ≠ b → z9 a a c ≠ z9 b b c := by decide +kernel
theorem z9_w12 : ∀ a b c : Fin 10, b ≠ c → z9 a b b ≠ z9 a c c := by decide +kernel
theorem z9_w23 : ∀ a b c d : Fin 10, z9 a b c = c → z9 a b d = d → c = d := by decide +kernel
theorem z9_onto : ∀ b c d : Fin 10, ∃ a, z9 a b c = d := by decide +kernel

/-- The decimal length-4 code `codes/q10_L4_TW_z9.txt` (1,000 codewords `a b c (z9 a b c)`)
detects every single error, every adjacent transposition and every twin error. -/
theorem z9_detects :
    Detects (CheckCode z9) SingleError ∧ Detects (CheckCode z9) Transposition ∧
      Detects (CheckCode z9) TwinError :=
  ⟨detects_single z9_inj0 z9_inj1 z9_inj2, detects_transposition z9_t01 z9_t12 z9_t23,
    detects_twin z9_w01 z9_w12 z9_w23⟩

/-- Its ten slices (first digit fixed) are length-3 codes of 100 words that detect the same
errors, are pairwise disjoint and together hold all 1,000 words of length 3. -/
theorem z9_slices :
    (∀ a, Detects (Slice z9 a) SingleError ∧ Detects (Slice z9 a) Transposition ∧
      Detects (Slice z9 a) TwinError) ∧
    (∀ a a' v, Slice z9 a v → Slice z9 a' v → a = a') ∧
    (∀ v, ∃ a, Slice z9 a v) :=
  ⟨fun a => ⟨slice_detects_single a z9_inj1 z9_inj2, slice_detects_transposition a z9_t12 z9_t23,
      slice_detects_twin a z9_w12 z9_w23⟩,
    slices_disjoint z9_inj0, slices_cover z9_onto⟩

/-- `x ↦ x + 1 mod 9` on `0, …, 8`, fixing `9`. -/
def shift (x : Fin 10) : Fin 10 := if x.val = 9 then x else ⟨(x.val + 1) % 9, by omega⟩

/-- The symmetry imposed in the search: the code is invariant under `shift` on every digit. -/
theorem z9_shift : ∀ a b c : Fin 10, z9 (shift a) (shift b) (shift c) = shift (z9 a b c) := by
  decide +kernel

end Checkdigit
