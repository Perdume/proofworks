import Locarr.Spec
import Locarr.Checker
import Locarr.Arrays
import Locarr.Bounds
import Locarr.Results
import Locarr.Audit

/-!
# Locarr

Machine-checked proofs for `crates/locarr` (binary (1bar, 2)-locating arrays).

* `Locarr.Spec`: what a (1bar, 2)-locating array is (`IsLA`, `LAExists`, `LANumberIs`).
* `Locarr.Checker`: a bitmask checker and `check_sound : check N k v A = true → IsLA N k v A`.
* `Locarr.Arrays`: the 13 x 14 record array, proved locating by `decide +kernel`.
* `Locarr.Bounds`: more rows and fewer columns keep an array; `laNumberIs_of`.
* `Locarr.Results`: `lanumber_13_14`: if no LA(12; 13, 2) exists (the certified SAT
  computation of `research/locarr/k13n12`), the locating array numbers for 13 and 14 binary
  columns are both 13.
* `Locarr.Audit`: pinned axioms.
-/
