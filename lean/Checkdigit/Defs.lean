/-!
# Check-digit codes and the errors they must detect

Words of length `L` over the alphabet `Fin q`, the error types of Verhoeff (1969) that a code
with one check digit is asked to detect, and what "detects" means: no error of the type turns a
codeword into another codeword. These are the error types the checker
`research/checkdigit/verify_code.py` counts (single, transposition, twin, jump transposition,
jump twin).
-/

namespace Checkdigit

/-- Words of length `L` over the alphabet `Fin q`. -/
abbrev Word (q L : Nat) := Fin L → Fin q

/-- The word `a b c d`. -/
def word4 {q : Nat} (a b c d : Fin q) : Word q 4 := fun i =>
  if i.val = 0 then a else if i.val = 1 then b else if i.val = 2 then c else d

variable {q L : Nat}

/-- A single error: `w'` differs from `w` in exactly one position. -/
def SingleError (w w' : Word q L) : Prop :=
  ∃ i, w' i ≠ w i ∧ ∀ j, j ≠ i → w' j = w j

/-- An adjacent transposition: `… a b … ↦ … b a …` with `a ≠ b`. -/
def Transposition (w w' : Word q L) : Prop :=
  ∃ i j : Fin L, j.val = i.val + 1 ∧ w i ≠ w j ∧ w' i = w j ∧ w' j = w i ∧
    ∀ k, k ≠ i → k ≠ j → w' k = w k

/-- A twin error: `… a a … ↦ … b b …` with `a ≠ b`. -/
def TwinError (w w' : Word q L) : Prop :=
  ∃ i j : Fin L, j.val = i.val + 1 ∧ w i = w j ∧ w' i = w' j ∧ w' i ≠ w i ∧
    ∀ k, k ≠ i → k ≠ j → w' k = w k

/-- A jump transposition: `… a x c … ↦ … c x a …` with `a ≠ c`. -/
def JumpTransposition (w w' : Word q L) : Prop :=
  ∃ i j : Fin L, j.val = i.val + 2 ∧ w i ≠ w j ∧ w' i = w j ∧ w' j = w i ∧
    ∀ k, k ≠ i → k ≠ j → w' k = w k

/-- A jump twin error: `… a x a … ↦ … b x b …` with `a ≠ b`. -/
def JumpTwin (w w' : Word q L) : Prop :=
  ∃ i j : Fin L, j.val = i.val + 2 ∧ w i = w j ∧ w' i = w' j ∧ w' i ≠ w i ∧
    ∀ k, k ≠ i → k ≠ j → w' k = w k

/-- The code `C` (a set of words) detects the errors `E`: no error of that type turns a codeword
into a codeword. -/
def Detects (C : Word q L → Prop) (E : Word q L → Word q L → Prop) : Prop :=
  ∀ w w', C w → C w' → ¬ E w w'

/-- The length-4 code with check function `f`: the words `a b c (f a b c)`. It has `q ^ 3`
codewords, one for each choice of the information digits `a b c`. -/
def CheckCode (f : Fin q → Fin q → Fin q → Fin q) (w : Word q 4) : Prop :=
  w 3 = f (w 0) (w 1) (w 2)

/-- The length-3 code obtained from `CheckCode f` by fixing the first digit to `a`: the words
`b c (f a b c)`. -/
def Slice (f : Fin q → Fin q → Fin q → Fin q) (a : Fin q) (v : Word q 3) : Prop :=
  v 2 = f a (v 0) (v 1)

/-! Every property above is decidable, so a claim about given words is checked by `decide`. -/

instance (w w' : Word q L) : Decidable (SingleError w w') :=
  inferInstanceAs (Decidable (∃ i, w' i ≠ w i ∧ ∀ j, j ≠ i → w' j = w j))

instance (w w' : Word q L) : Decidable (Transposition w w') :=
  inferInstanceAs (Decidable (∃ i j : Fin L, j.val = i.val + 1 ∧ w i ≠ w j ∧ w' i = w j ∧
    w' j = w i ∧ ∀ k, k ≠ i → k ≠ j → w' k = w k))

instance (w w' : Word q L) : Decidable (TwinError w w') :=
  inferInstanceAs (Decidable (∃ i j : Fin L, j.val = i.val + 1 ∧ w i = w j ∧ w' i = w' j ∧
    w' i ≠ w i ∧ ∀ k, k ≠ i → k ≠ j → w' k = w k))

instance (w w' : Word q L) : Decidable (JumpTransposition w w') :=
  inferInstanceAs (Decidable (∃ i j : Fin L, j.val = i.val + 2 ∧ w i ≠ w j ∧ w' i = w j ∧
    w' j = w i ∧ ∀ k, k ≠ i → k ≠ j → w' k = w k))

instance (w w' : Word q L) : Decidable (JumpTwin w w') :=
  inferInstanceAs (Decidable (∃ i j : Fin L, j.val = i.val + 2 ∧ w i = w j ∧ w' i = w' j ∧
    w' i ≠ w i ∧ ∀ k, k ≠ i → k ≠ j → w' k = w k))

instance (f : Fin q → Fin q → Fin q → Fin q) (w : Word q 4) : Decidable (CheckCode f w) :=
  inferInstanceAs (Decidable (w 3 = f (w 0) (w 1) (w 2)))

instance (f : Fin q → Fin q → Fin q → Fin q) (a : Fin q) (v : Word q 3) :
    Decidable (Slice f a v) :=
  inferInstanceAs (Decidable (v 2 = f a (v 0) (v 1)))

end Checkdigit
