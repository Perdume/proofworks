# checkdigit research: one check symbol that catches transpositions and twin errors

A code of length L over q symbols "with one check symbol" has q^(L-1) codewords and detects every single
error, which means each line (all coordinates but one fixed) holds exactly one codeword. The question is which
other typing errors it can also detect:

| class | example (decimal) |
|---|---|
| adjacent transposition (T) | 12 -> 21 |
| twin (W) | 11 -> 22 |
| jump transposition (JT) | 123 -> 321 |
| jump twin (JW) | 121 -> 323 |

Verhoeff (*Error detecting decimal codes*, Mathematisch Centrum, 1969, section 1.5) gave a 3-digit decimal code
that detects all of these and wrote that no decimal code of 4 or more digits with one check digit detecting all
single errors, transpositions and twin errors was known, that extending the 3-digit code "is a tremendous task"
and that "it will be hard to prove that such codes cannot exist". Dunning (arXiv 2501.06641 and 2504.05326, 2025)
still quotes the question as open. Group-based schemes (Luhn, Verhoeff D5, Damm quasigroups) are known to miss
some twin errors in base 10; the question here is about every code, not only group-based ones.

## Results so far

| q | L | classes | answer | evidence |
|---|---|---|---|---|
| 6 | 3 | T, W | exists | `codes/q6_L3_TW.txt` |
| 6 | 4 | T | exists | `codes/q6_L4_T.txt` |
| **6** | **4** | **T, W** | **does not exist** | `certs/Q6_L4_T_W.cert`: 2 symmetry cubes, kissat DRAT proofs checked by drat-trim |
| **6** | **4** | **W at 2-3 and 3-4, T at 3-4 only** | **does not exist** | `certs/Q6_L4_Ta2_Wa1_Wa2.cert` (stronger: three of the six pair conditions already clash) |
| 6 | 4 | T and W at 1-2 and 3-4 only | exists | `codes/q6_L4_TW_pairs12_34.txt` (verify_code.py counts the 2-3 errors it misses) |
| 10 | 3 | T, W, JT, JW | exists | `codes/q10_L3_all.txt` (Verhoeff's 1969 result, re-found by SAT in 0.04 s) |
| **10** | **4** | **T, W** | **exists** (answers Verhoeff 1969) | found by the checkdigit thread with a symmetry-forced search (code invariant under 0->1->...->8->0, 9 fixed; kissat 258 s), on branch `claude/checkdigit-core`. Reproduced independently here with the same symmetry and another seed (kissat about 4 min): `codes/q10_L4_TW_z9_independent.txt`, a different code, `verify_code.py` reports 0 undetected single, transposition and twin errors |

## Method

- `cd_cnf.py q L CLASSES OUT.cnf`: one variable per word (classes may be limited to one pair, `T@2`); exactly one codeword per line; a binary clause for
  every pair of words related by an error in CLASSES. With W it also adds an implied clause per slice: along
  each adjacent pair of positions every slice holds exactly one twin codeword (the slices hold q^(L-2) twin
  codewords in total by the Latin property, and W allows at most one per slice).
- `mkcubes.py`: relabelling all symbols by one permutation keeps every error class. For a length-4 code the
  slice permutation sigma_ab(c) = check symbol of (a, b, c) has no 2-cycle (T) and exactly one fixed point (W),
  so after relabelling sigma_00 is one of a few canonical cycle forms. Each cube fixes one form;
  `mkcubes.py --check-cover q` checks by brute force that every admissible sigma and every choice of the symbol
  sent to 0 is mapped onto a cube by an explicit relabelling (q = 6: 144 permutations, 2 cubes;
  q = 10: 808,640 permutations, 10 cubes).
- `prove_cubes.sh q OUTDIR [CLASSES]`: builds the CNF and the cubes, refutes each cube with kissat writing DRAT, checks
  every proof with drat-trim and writes the certificate (cube, status, times, CNF hash, proof hash, verdict).
  CLASSES defaults to `T,W`; `T@i` / `W@i` limit a class to adjacent pair i (0 = positions 1-2).
- `verify_code.py q CODE.txt`: independent checker for a found code (counts undetected errors per class).

Calibration (4 vCPU): without the symmetry cubes kissat did not decide q = 6, L = 4 in 300 s; with them each
cube takes under 1 s. For q = 10, L = 4 the whole instance was undecided after 40 minutes in two solver
configurations, and the unrestricted symmetry cubes were still open after 20 minutes when the symmetry-forced
search found codes, so they were stopped.
