import Checkdigit.Z9

/-!
# The definitions are not vacuous, and the code is not stronger than claimed

Simple codes fail each detection property, with explicit codewords; and `z9` misses some jump
transpositions and jump twin errors (`verify_code.py` counts 162 and 216 of 1,800 each).
-/

namespace Checkdigit

/-- The check digit `a + b + c mod 10`. -/
def sumCheck (a b c : Fin 10) : Fin 10 := ⟨(a.val + b.val + c.val) % 10, Nat.mod_lt _ (by decide)⟩

/-- The check digit `0`: no check at all. -/
def zeroCheck (_ _ _ : Fin 10) : Fin 10 := 0

theorem zeroCheck_misses_single : ¬ Detects (CheckCode zeroCheck) SingleError :=
  fun h => h (word4 0 0 0 0) (word4 1 0 0 0) (by decide) (by decide) (by decide)

theorem sumCheck_misses_transposition : ¬ Detects (CheckCode sumCheck) Transposition :=
  fun h => h (word4 0 1 0 1) (word4 1 0 0 1) (by decide) (by decide) (by decide)

theorem sumCheck_misses_twin : ¬ Detects (CheckCode sumCheck) TwinError :=
  fun h => h (word4 0 0 0 0) (word4 5 5 0 0) (by decide) (by decide) (by decide)

/-- `0108 ↦ 0801` and `0004 ↦ 2024` turn codewords of `z9` into codewords. -/
theorem z9_misses_jump :
    ¬ Detects (CheckCode z9) JumpTransposition ∧ ¬ Detects (CheckCode z9) JumpTwin :=
  ⟨fun h => h (word4 0 1 0 8) (word4 0 8 0 1) (by decide +kernel) (by decide +kernel) (by decide),
    fun h => h (word4 0 0 0 4) (word4 2 0 2 4) (by decide +kernel) (by decide +kernel) (by decide)⟩

end Checkdigit
