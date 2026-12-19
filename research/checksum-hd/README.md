# checksum-hd: Hamming distances of the CRC-64s in use (OP-20)

Koopman's CRC Polynomial Zoo is where engineers look up how many bit errors a CRC
is guaranteed to catch at a given data length. Its 64-bit page has been marked
"UNDER CONSTRUCTION" since 2019: the rows for ECMA-182 (xz, Go `crc64.ECMA`) and
Jones (Redis) have red `?HD=n?` cells and `>=` lower bounds, and the NVMe
polynomial is not listed at all. This folder fills those cells by exhaustive
search, leaves a witness for every upper bound, and keeps the logs of every
search that came back empty (those are the lower bounds).

Results: [RESULTS.md](RESULTS.md). Koopman's table as transcribed:
[koopman64.tsv](koopman64.tsv).

## What a table entry is

A CRC with generator `g` (degree `r`) misses an error pattern `e(x)` exactly when
`g` divides `e`. Shifting a pattern does not change that, so every undetected
pattern is a shift of a multiple of `g` whose lowest term is `x^0`. Let `L_w` be
the smallest degree of a multiple of weight `w` with lowest term `x^0`. A
codeword with `k` data bits has `k + r` bits, so

    HD >= h for every data word of 1..k bits   <=>   k <= min(L_2, ..., L_{h-1}) - r

and Koopman's entry for `HD = h` is `min(L_2, ..., L_{h-1}) - r`.

- An **upper bound** on an entry is one multiple: `exps=0,a,b,...,D` in
  `witnesses/<poly>_w<w>.txt`. Checking it is one polynomial division.
- An **exact** entry also needs "no weight-`w` multiple of degree below `D`",
  which is what the searches below establish exhaustively. A search that finds
  nothing below `N` proves `L_w >= N`; its log line is the record.

## Search programs (no dependencies, `./build.sh` compiles them with rustc)

| program | for | idea | cost |
|---|---|---|---|
| `hdsearch mitm` | any generator, w >= 4 | `{0} + X` against `Y` (sizes `(w-1)/2` and the rest), both generated one value partition (top bits) at a time from bucketed sub-tables; odd `w` uses one list (`A_t = B_t ^ 1`), even `w` an L2-sized hash plus bit filter | `C(N, ceil((w-1)/2))` lookups, ~10^9/s even, ~2.5*10^8/s odd on 4 cores |
| `hdsearch tri` | any generator, w = 3 | stream `x^i mod g`, `i < N`, in passes keyed by top bits; sort; a pair differing only in bit 0 is `1 + x^a + x^b` | N per pass, `8N` bytes over all passes |
| `zech` | primitive degree-64 generators (Jones, NVMe, ISO) | write the multiple as `(1 + sum_{Z1} x^z) + x^c (1 + sum_{Z2} x^z)`; with `g` primitive both brackets are powers of `x`, so `c = log(...) - log(...)` and matching is a near-collision of sorted logs. Logs by Pohlig-Hellman over `2^64 - 1 = 3*5*17*257*641*65537*6700417` with full subgroup tables and `pclmulqdq` | `C(N, (w-2)/2)` logarithms instead of `C(N, w/2)` lookups |
| `crtlog` | generators made of small factors (ECMA-182 = (x+1)^2 * three degree-15 * one degree-17) | the same split, with `F2[x]/h` a product of small fields where logs are table lookups: equal coset keys plus a CRT difference give `c` | `C(N, (w-2)/2)` records, sorted |
| `hdfast` | any generator, w >= 4 | the `mitm` split with independent code: values mixed by a fixed `x^M` (keys of small exponent sets no longer collide), one L2-sized fingerprint filter per value partition, probed with AVX-512 gathers (scalar fallback), candidates re-checked exactly; `--lo LO` enumerates only degrees in `[LO, N)`, so a long search is a chain of short logged runs | `C(N, ceil((w-1)/2))` probes, ~10^9/s on 4 cores |

Every reported multiple is re-checked against `x^e mod g` inside the program,
then by `verify_witnesses.py` (Python integers) and `checksum witness` (the
crate). `run_search.py` grows `N` by a fixed factor until the shortest multiple
appears and writes the witness file; every run, found or not, is appended to
`logs/<poly>_w<w>.log` with its command line, time and count. With `hdfast` it
continues from what the log already covers: `logcov.py` merges the degree
ranges of all logged runs (`none of degree < N`, `none of degree in [LO, N)`),
and a lower bound is claimed only for degrees some run enumerated.

## Checks (run by `make verify.checksum`)

```sh
python3 -I research/checksum-hd/verify_witnesses.py        # every witness divides (Python)
cargo run -q -p checksum -- witness research/checksum-hd/witnesses/*.txt   # same, Rust
python3 -I research/checksum-hd/orders.py                  # HD=3 lengths: order of x, prime certificate
python3 -I research/checksum-hd/ecma_bch.py               # premises of the ECMA-182 weight-4 and -6 proofs
python3 -I research/checksum-hd/gen_known.py --check       # the crate's built-in table matches
python3 -I research/checksum-hd/table.py --check           # RESULTS.md and the crate README tables match
python3 -I research/checksum-hd/gen_lean.py --check        # the Lean table rows match
python3 -I research/checksum-hd/cross_check.py $(research/checksum-hd/build.sh)/hdsearch
python3 -I research/checksum-hd/hdfast_brute.py $(research/checksum-hd/build.sh)/hdfast
```

`table.py` derives every table entry from the witness files and logs (an entry
is exact only when a witness and an exhaustive search below it meet);
`dlog.py` (Pohlig-Hellman in pure Python) turns a published weight-3 length
into a witness; it gave the first witness for Koopman's Jones HD=4 value, which
the weight-3 search up to that degree then confirmed as the minimum.

`cross_check.py` compares the search programs with (1) plain enumeration of every
subset up to degree 40 on nine 8- to 16-bit CRCs, (2) an independent incremental
Python search below 2,000 bits on the CRC-64s, CRC-32 and CRC-32C, (3) Koopman's
published CRC-32 and CRC-32C lists entry by entry, (4) `crtlog` and `zech`
against `hdsearch` and against Koopman's ECMA HD=5 (126701) and Jones HD=5
(1626758) values, and (5) `hdfast` against `hdsearch` on 32-bit CRCs, weights
4 to 12, including its `--lo` continuation (also one-degree chunks). `hdfast_brute.py` compares `hdfast`
with plain enumeration on twelve small CRCs: every minimum-degree multiple, on
both kernels, with forced partitions and table splits.

## Lean proof and paper

`lean/Checksum` (see [its README](../../lean/Checksum/README.md)) proves the
reduction from Hamming distance to minimal multiples, checks every witness and
the order of `x` in the kernel, and states each row of the table as a theorem
whose only hypotheses are the logged searches. For ECMA-182 the weight-4 and
weight-6 bounds, and so HD 3 to 8, need no search: `Checksum.Bch` proves them
from the BCH structure of the generator (RESULTS.md, "ECMA-182: weights 4 and
6"). `gen_lean.py` writes the four table files from the same function as
`table.py`.

[paper/](paper/) is the write-up (`paper.md`, built into `paper.pdf` by
`paper/build.py`, which fills the tables from `table.py`).

`rerun.sh quick` (in `make verify-full`) repeats the shorter exact searches;
`rerun.sh all` repeats every search behind the table (hours on 4 cores).
