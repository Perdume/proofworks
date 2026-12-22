# lean/ — Lean 4 proofs for the proofworks crates

One Lake package for every machine-checked proof in this repository.

| | |
|---|---|
| Toolchain | `lean/lean-toolchain` (`leanprover/lean4:v4.36.0`), installed by [elan](https://github.com/leanprover/elan) |
| Dependencies | none: core Lean and `Std` only, no Mathlib (`make deps` fails if `lake-manifest.json` lists a package) |
| Build file | `lakefile.toml` |
| Gate | `make lean` at the repository root, or `make verify` here: `lake build --wfail` |
| CI | `.github/workflows/lean.yml` (installs elan, runs `make lean`) |

## Setup

```sh
curl -sSfL https://raw.githubusercontent.com/leanprover/elan/master/elan-init.sh | sh -s -- -y --default-toolchain none
export PATH="$HOME/.elan/bin:$PATH"
make lean          # elan fetches the pinned toolchain on first use
```

## Libraries

| lib | crate | what is proved | cost |
|---|---|---|---|
| `Floatproof` | `crates/floatproof` | zmij 1.0.23 (serde_json's float printer, as `crates/floatproof/src/zmij.rs` transcribes it) returns the shortest round-trip decimal, correctly rounded, for every positive finite `f64` and `f32` (`zmij_f64_correct`, `zmij_f32_correct`; [details](../crates/floatproof/PROOF.md#13-the-zmij-result-in-lean)) | ~95 s on 4 cores, under 1 GB per module (`Floatproof.Cert.*`) |
| `Medianet` | `crates/medianet` | every kernel in `crates/medianet/kernels/*.mm` returns the median (or sorts) for every input of every lawful linear order; the separable 3x3, 5x5 and 7x7 filters return the median of the window ([details](../crates/medianet/README.md#lean-proof)) | ~20 s, 3.8 GB peak (`Medianet.Proofs`) |
| `Sortnet` | `crates/sortnet` | the 0-1 principle, a sound checker, and that the stored networks for 28 to 32 keys and the 8-, 16- and 32-key kernel networks sort every input of every total preorder ([details](Sortnet/README.md)) | ~17 s |
| `Covarr` | `crates/covarr` | every certificate in `catalog/` up to 50,000 cells is the covering array its header names; 16 exact covering array numbers ([details](Covarr/README.md)) | under a minute |
| `Locarr` | `crates/locarr` | the 13 x 14 record array is a binary (1bar, 2)-locating array; more rows and fewer columns keep one; if no 12-row array with 13 columns exists (the certified SAT run of `research/locarr/k13n12`), the smallest arrays for 13 and 14 binary columns have 13 rows (`lanumber_13_14`; [details](Locarr/README.md)) | ~15 s |
| `Minmax` | `research/minmax-sort` | a program that sorts `n` values with `m` min/max operations gives an AND/OR circuit with `m` gates computing `THR_1..THR_n` (`circuit_of_sorts`); so if no 17-gate circuit computes `THR_1..THR_5` (the exhaustive search of OP-14), `M(5) = 18` (`minOps5`); `M(3) = 6` outright, by a kernel search (`minOps3_eq`); median programs give `MAJ_n` circuits (`circuit_of_median`): the median of 3 takes 4 operations outright, of 5 takes 10 and of 7 takes 19 or 20 given the DRAT circuit bounds (OP-01; [details](Minmax/README.md)) | ~1 min on top of `Medianet` |
| `Checkdigit` | `research/checkdigit` | the decimal length-4 code `codes/q10_L4_TW_z9.txt` (one check digit, 1,000 codewords) detects every single error, adjacent transposition and twin error, the case Verhoeff (1969) left open (`z9_detects`); its ten slices are pairwise disjoint length-3 codes with the same properties that cover all 1,000 words (`z9_slices`); `Checkdigit/Table.lean` is generated from the code file by `Checkdigit/gen_table.py`, and `make verify` fails if it is stale ([details](../research/checkdigit/RESULTS.md)) | ~15 s |
| `Srscert` | `crates/srscert` | 45 residue-class theorems for the Collatz map and the `S` map, from the definition of the maps ([details](../research/collatz/RESULTS.md)) | ~4 min |
| `Checksum` | `crates/checksum` (research OP-20) | the CRC-64 Hamming distance table rows of ECMA-182, Jones, NVMe and ISO: HD reduces to minimal multiples, every witness and the order of `x` are checked by the kernel, no odd weights for ECMA-182, and ECMA-182's HD 3 to 8 are proved with no search (a BCH argument in `GF(2^15)` and its degree-17 factor); the other lower bounds take the logged exhaustive searches as hypotheses ([details](Checksum/README.md)) | ~40 s |

Generated sources: `Medianet/Kernels.lean` is generated from the `.mm` files by
`Medianet/gen_kernels.py`; `make verify` here (target `medianet-sync`) and the medianet
crate gate fail if it is stale. `Checksum/{Ecma,Jones,Nvme,Iso}.lean` come from
`research/checksum-hd/gen_lean.py` (target `checksum-sync`, also in the checksum gate). `Floatproof/Hits.lean` and `Floatproof/Cert*.lean` come from
`crates/floatproof/tools/lean_hits.py` and `lean_certs.py` (target `floatproof-sync`).

## Layout: one `lean_lib` per crate

`crates/<crate>` maps to the root module `lean/<Crate>.lean` and its modules under
`lean/<Crate>/`. To add a crate, append to `lakefile.toml`:

```toml
[[lean_lib]]
name = "<Crate>"
```

and add `"<Crate>"` to `defaultTargets`, so `lake build` (and therefore CI) builds it.
Keep each library self-contained; import another crate's library only for a stated reason.

## Trust rules

- `lake build --wfail` turns warnings into errors, so `sorry` cannot pass the gate.
- Every headline theorem pins its axioms with
  ```lean
  /-- info: 'Foo.bar' depends on axioms: [propext] -/
  #guard_msgs in #print axioms Foo.bar
  ```
  so a change in the trust base fails the build and shows in review.
- `native_decide` (axiom `Lean.ofReduceBool`: trusts the Lean compiler and the code it
  runs) is allowed only where kernel reduction is out of reach, and only with a comment
  that says why and how large the computation is. Prefer `decide` / `decide +kernel`.
