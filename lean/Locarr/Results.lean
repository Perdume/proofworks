import Locarr.Arrays
import Locarr.Bounds

/-!
The locating array numbers for 13 and 14 binary columns.

`crates/locarr/catalog/records/LA_13_2^14.la` (checked here by the kernel) gives 13 rows for
14 columns and, by dropping a column, for 13 columns. Konishi et al. (2019) left both values
open between 12 and 14. The other direction is "no binary (1bar, 2)-LA with 12 rows and 13
columns", which this repository settles by a certified SAT computation outside Lean
(`research/locarr/k13n12/`: one formula from `research/locarr/encode_la.py 13 12 --minrow`,
split into 1,030 cubes whose cover is UNSAT, every cube refuted by CaDiCaL 3.1.0 with an LRAT
proof checked by `lrat-check`). That statement enters below as the hypothesis of
`lanumber_13_14`, so the theorem says exactly what the computation has to establish and
nothing about the encoding or the symmetry breaking is assumed inside Lean.
-/

namespace Locarr

/-- A binary (1bar, 2)-LA with 13 rows and 14 columns exists. -/
theorem laExists_13_14 : LAExists 13 14 2 := ⟨_, la13x14_isLA⟩

/-- A binary (1bar, 2)-LA with 13 rows and 13 columns exists (first 13 columns). -/
theorem laExists_13_13 : LAExists 13 13 2 := laExists_take laExists_13_14 (by decide)

/-- Any binary (1bar, 2)-LA with 14 columns and at most 12 rows would give one with 12 rows and
13 columns. -/
theorem laExists_12_13_of_le {M : Nat} (hM : M ≤ 12) (h : LAExists M 14 2) : LAExists 12 13 2 :=
  laExists_take (laExists_of_le h hM (by decide)) (by decide)

/-- If there is no binary (1bar, 2)-LA with 12 rows and 13 columns, then the smallest
binary (1bar, 2)-locating arrays with 13 and with 14 columns have 13 rows. -/
theorem lanumber_13_14 (h : ¬ LAExists 12 13 2) : LANumberIs 13 2 13 ∧ LANumberIs 14 2 13 :=
  ⟨laNumberIs_of laExists_13_13 h (by decide),
   laNumberIs_of laExists_13_14 (fun h14 => h (laExists_12_13_of_le (by decide) h14))
     (by decide)⟩

end Locarr
