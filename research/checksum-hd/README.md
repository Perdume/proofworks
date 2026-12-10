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

Every reported multiple is re-checked against `x^e mod g` inside the program,
then by `verify_witnesses.py` (Python integers) and `checksum witness` (the
crate). `run_search.py` grows `N` by a fixed factor until the shortest multiple
appears and writes the witness file; every run, found or not, is appended to
`logs/<poly>_w<w>.log` with its command line, time and count.

## Checks (run by `make verify.checksum`)

```sh
python3 -I research/checksum-hd/verify_witnesses.py        # every witness divides (Python)
cargo run -q -p checksum -- witness research/checksum-hd/witnesses/*.txt   # same, Rust
python3 -I research/checksum-hd/orders.py                  # HD=3 lengths: order of x, prime certificate
python3 -I research/checksum-hd/ecma_bch.py               # premises of the ECMA-182 weight-6 proof
python3 -I research/checksum-hd/gen_known.py --check       # the crate's built-in table matches
python3 -I research/checksum-hd/table.py --check           # RESULTS.md and the crate README tables match
python3 -I research/checksum-hd/cross_check.py $(research/checksum-hd/build.sh)/hdsearch
```

`table.py` derives every table entry from the witness files and logs (an entry
is exact only when a witness and an exhaustive search below it meet);
`dlog.py` (Pohlig-Hellman in pure Python) turns a published weight-3 length
into a witness, as for Koopman's Jones HD=4 value.

`cross_check.py` compares the search programs with (1) plain enumeration of every
subset up to degree 40 on nine 8- to 16-bit CRCs, (2) an independent incremental
Python search below 2,000 bits on the CRC-64s, CRC-32 and CRC-32C, (3) Koopman's
published CRC-32 and CRC-32C lists entry by entry, and (4) `crtlog` and `zech`
against `hdsearch` and against Koopman's ECMA HD=5 (126701) and Jones HD=5
(1626758) values.

`rerun.sh quick` (in `make verify-full`) repeats the shorter exact searches;
`rerun.sh all` repeats every search behind the table (hours on 4 cores).
