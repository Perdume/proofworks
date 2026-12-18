import Locarr.Checker

/-!
Upper bounds from the catalog of `crates/locarr`, proved by running the checker in the kernel.

* `la13x14`: the 13 x 14 array `crates/locarr/catalog/records/LA_13_2^14.la` (rows copied
  verbatim). Its first 13 columns are `LA_13_2^13.la`.
-/

namespace Locarr

/-- `crates/locarr/catalog/records/LA_13_2^14.la`: a (1bar, 2)-LA(13; 14, 2). -/
def la13x14 : List (List Nat) := [
  [0, 1, 1, 0, 1, 0, 1, 0, 1, 1, 1, 1, 1, 1],
  [1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 1, 1],
  [1, 0, 1, 0, 0, 0, 0, 1, 1, 1, 1, 0, 0, 1],
  [1, 1, 0, 1, 1, 1, 0, 0, 0, 1, 1, 0, 0, 1],
  [0, 0, 1, 0, 1, 1, 0, 0, 0, 1, 0, 0, 1, 0],
  [1, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 0, 0],
  [0, 1, 0, 0, 0, 1, 0, 1, 0, 0, 1, 1, 1, 1],
  [1, 1, 0, 0, 0, 1, 1, 1, 0, 1, 0, 0, 0, 0],
  [0, 1, 1, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0],
  [0, 0, 0, 1, 1, 0, 1, 1, 0, 1, 0, 1, 0, 1],
  [0, 0, 0, 1, 0, 0, 0, 1, 1, 0, 0, 0, 1, 0],
  [1, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1],
  [0, 0, 1, 0, 1, 1, 1, 1, 1, 0, 1, 1, 0, 0]]

/-- `la13x14` is a binary (1bar, 2)-locating array with 13 rows and 14 columns. -/
theorem la13x14_isLA : IsLA 13 14 2 la13x14 :=
  check_sound (by decide +kernel)

end Locarr
