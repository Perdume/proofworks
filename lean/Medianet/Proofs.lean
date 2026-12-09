import Medianet.Correct
import Medianet.Kernels

/-!
# Every kernel in `crates/medianet/kernels/` is correct

`<kernel>_check` runs the exhaustive bit-packed check of `Medianet.Packed` inside the Lean
kernel (`decide +kernel`: no compiled code is trusted). `<kernel>_correct` turns it into
`Program.Correct`: the kernel returns the median (or sorts) for every input of every lawful
linear order, under the precondition in its `.mm` header.

Sizes (0-1 states checked): `median25` 2^25 (in two boxes of 2^24 to stay under the
kernel's numeral size limit), `sel7x7` 8^7, `sel5x5` 6^5, `median9` 2^9, `sel3x3` 4^3.
-/

namespace Medianet.Kernels
open Medianet

theorem sort3_check : checkProgram sort3 0 = true := by decide +kernel
theorem sort5_check : checkProgram sort5 0 = true := by decide +kernel
theorem sort7_check : checkProgram sort7 0 = true := by decide +kernel
theorem median3_check : checkProgram median3 0 = true := by decide +kernel
theorem median5_check : checkProgram median5 0 = true := by decide +kernel
theorem median5_exact_check : checkProgram median5_exact 0 = true := by decide +kernel
theorem median7_check : checkProgram median7 0 = true := by decide +kernel
theorem median9_check : checkProgram median9 0 = true := by decide +kernel
theorem median25_check : checkProgram median25 1 = true := by decide +kernel
theorem sel3x3_check : checkProgram sel3x3 0 = true := by decide +kernel
theorem sel5x5_check : checkProgram sel5x5 0 = true := by decide +kernel
theorem sel7x7_check : checkProgram sel7x7 0 = true := by decide +kernel

theorem sort3_correct : sort3.Correct := correct_of_check sort3_check
theorem sort5_correct : sort5.Correct := correct_of_check sort5_check
theorem sort7_correct : sort7.Correct := correct_of_check sort7_check
theorem median3_correct : median3.Correct := correct_of_check median3_check
theorem median5_correct : median5.Correct := correct_of_check median5_check
theorem median5_exact_correct : median5_exact.Correct := correct_of_check median5_exact_check
theorem median7_correct : median7.Correct := correct_of_check median7_check
theorem median9_correct : median9.Correct := correct_of_check median9_check
theorem median25_correct : median25.Correct := correct_of_check median25_check
theorem sel3x3_correct : sel3x3.Correct := correct_of_check sel3x3_check
theorem sel5x5_correct : sel5x5.Correct := correct_of_check sel5x5_check
theorem sel7x7_correct : sel7x7.Correct := correct_of_check sel7x7_check

end Medianet.Kernels
