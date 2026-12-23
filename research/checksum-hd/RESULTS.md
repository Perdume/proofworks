# OP-20 results: Hamming distances of the CRC-64s in use

Koopman's CRC Polynomial Zoo, 64-bit page (https://users.ece.cmu.edu/~koopman/crc/crc64.html,
"UNDER CONSTRUCTION", last update 2019-11), transcribed in [koopman64.tsv](koopman64.tsv).
An entry is the longest data word, in bits, for which the CRC still has Hamming
distance HD: every error of HD - 1 or fewer bits is detected. All numbers below
are for 64-bit CRCs, so an entry is `min(L_2, ..., L_{HD-1}) - 64`, where `L_w` is
the smallest degree of a weight-`w` multiple of the generator (see
[README.md](README.md)).

## Summary

Cells of Koopman's table that were blank (`?`) or only a lower bound (`>=`),
now settled (data-word lengths in bits; each has a witness file and an
exhaustive search below it, and the ECMA-182 cells up to HD 8 also have a
search-free proof, checked in Lean):

| generator | HD | now | Koopman 2019 |
|---|---:|---:|---:|
| ECMA-182 (xz, Go `crc64.ECMA`) | 7, 8 | **65,470** (proved, below) | >= 32,768 |
| | 9, 10 | **1,339** | ? |
| | 11, 12 | **460** | ? (>= 168) / ? |
| | 13, 14 | **171** | ? |
| | 15, 16 | **88** | ? |
| | 17, 18 | **65** | ? (>= 60) / ? |
| Jones (Redis) | 8 | **4,938** | ? (>= 1,024) |
| | 9 | **1,951** | ? |
| | 10 | **653** | ? |
| | 11 | **463** | ? (>= 163) |
| | 12 | **273** | ? (>= 109) |
| | 13 | **237** | ? (>= 88) |
| | 14 | **153** | ? (>= 75) |
| | 15 | **105** | ? (>= 66) |
| | 16 | **98** | ? (>= 66) |
| ISO (Go `crc64.ISO`) | 4 | **2,302,312,099** | >= 500,000,000 |

The NVMe polynomial (CRC-64/NVME, Rocksoft `0xad93d23594c93659`) is not in
Koopman's table at all; its row is new, HD 3 to 16, all exact (HD=4 holds up
to 3,279,135,603 bits, HD=6 up to 142,570, HD=8 up to 4,434, HD=9 up to 1,676,
HD=10 up to 1,015, HD=11 up to 522, HD=12 up to 337, HD=13 up to 219, HD=14
up to 149, HD=15 up to 120 and HD=16 up to 79).

No cell of the four rows is open any more: every blank or lower-bound cell of
Koopman's ECMA-182, Jones and ISO rows is now exact, and so is the NVMe row,
HD 3 to 16. ECMA-182 HD 18 needs no search of its own: `x + 1` divides the
generator, so no weight-17 pattern is undetected and HD 18 holds exactly as
far as HD 17. Every cell of Koopman's table that this work recomputed agrees
with it (see the last section).

## Check it

```sh
make verify.checksum                                   # everything below, about a minute
python3 -I research/checksum-hd/verify_witnesses.py    # each witness divides its generator (Python)
cargo run -q --release -p checksum -- witness research/checksum-hd/witnesses/*.txt   # same, in Rust
python3 -I research/checksum-hd/ecma_bch.py            # premises of the ECMA weight-4 and -6 proofs
make -C lean checksum-sync && (cd lean && lake build Checksum --wfail)   # the Lean proofs
python3 -I research/checksum-hd/table.py --check       # the tables below follow from the files
cargo run -q --release -p checksum -- hd crc64redis -n 5000   # the crate's own HD profile
```

An upper bound ("the entry is at most k") is one witness: `exps=0,a,...,D` in
`witnesses/<poly>_w<w>.txt` lists a weight-`w` error pattern that the CRC misses
at data length `D - 63`. Checking it is one polynomial division, done twice
(Python integers, and the crate). A lower bound ("no weight-`w` pattern below
`N`") is an exhaustive search; each one is logged in `logs/<poly>_w<w>.log` with
its command line, start time, duration and count, and the programs that ran
them are cross-checked against brute force, an independent Python search and
Koopman's published values (`cross_check.py`, run by `make verify.checksum`).

## Tables

Columns: the entry we establish; what kind of statement it is (exact, an
interval with a witness above and an exhaustive search below, or a one-sided
bound); Koopman's 2019 value (`?` = not computed, `>=` = lower bound only,
bold = best possible for any 64-bit CRC). The second table of each generator
lists the `L_w` behind the entries and their evidence.

<!-- table.py begin -->

### ECMA-182 (CRC-64/XZ, Go `crc64.ECMA`): `0x42f0e1eba9ea3693`

| HD | longest data word (bits) | | Koopman 2019 |
|---:|---:|---|---:|
| 3 | 8,589,606,850 | exact | 8,589,606,850 |
| 4 | 8,589,606,850 | exact | 8,589,606,850 |
| 5 | 126,701 | exact | 126,701 |
| 6 | 126,701 | exact | 126,701 |
| 7 | 65,470 | exact | >= 32,768 |
| 8 | 65,470 | exact | >= 32,768 |
| 9 | 1,339 | exact | ? |
| 10 | 1,339 | exact | ? |
| 11 | 460 | exact | ? (>= 168) |
| 12 | 460 | exact | ? |
| 13 | 171 | exact | ? |
| 14 | 171 | exact | ? |
| 15 | 88 | exact | ? |
| 16 | 88 | exact | ? |
| 17 | 65 | exact | ? (>= 60) |
| 18 | 65 | exact | ? |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 8,589,606,914 | order of x |
| 3 | inf | odd weight: x+1 divides g |
| 4 | 126,765 | [witness](witnesses/ecma_w4.txt), exhaustive below 126,800; also proved (no search) |
| 5 | inf | odd weight: x+1 divides g |
| 6 | 65,534 | [witness](witnesses/ecma_w6.txt), exhaustive below 65,600; also proved (no search) |
| 7 | inf | odd weight: x+1 divides g |
| 8 | 1,403 | [witness](witnesses/ecma_w8.txt), exhaustive below 1,851 |
| 9 | inf | odd weight: x+1 divides g |
| 10 | 524 | [witness](witnesses/ecma_w10.txt), exhaustive below 562 |
| 11 | inf | odd weight: x+1 divides g |
| 12 | 235 | [witness](witnesses/ecma_w12.txt), exhaustive below 278 |
| 13 | inf | odd weight: x+1 divides g |
| 14 | 152 | [witness](witnesses/ecma_w14.txt), exhaustive below 176 |
| 15 | inf | odd weight: x+1 divides g |
| 16 | 129 | [witness](witnesses/ecma_w16.txt), exhaustive below 130 |
| 17 | inf | odd weight: x+1 divides g |

### Jones (CRC-64/REDIS): `0xad93d23594c935a9`

| HD | longest data word (bits) | | Koopman 2019 |
|---:|---:|---|---:|
| 3 | 18,446,744,073,709,551,551 | exact | **18,446,744,073,709,551,551** |
| 4 | 12,296,205,748 | exact | 12,296,205,748 |
| 5 | 1,626,758 | exact | 1,626,758 |
| 6 | 76,349 | exact | 76,349 |
| 7 | 20,947 | exact | 20,947 |
| 8 | 4,938 | exact | ? (>= 1,024) |
| 9 | 1,951 | exact | ? |
| 10 | 653 | exact | ? |
| 11 | 463 | exact | ? (>= 163) |
| 12 | 273 | exact | ? (>= 109) |
| 13 | 237 | exact | ? (>= 88) |
| 14 | 153 | exact | ? (>= 75) |
| 15 | 105 | exact | ? (>= 66) |
| 16 | 98 | exact | ? (>= 66) |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 18,446,744,073,709,551,615 | order of x |
| 3 | 12,296,205,812 | [witness](witnesses/jones_w3.txt), exhaustive below 12,296,205,813 |
| 4 | 1,626,822 | [witness](witnesses/jones_w4.txt), exhaustive below 1,626,900 |
| 5 | 76,413 | [witness](witnesses/jones_w5.txt), exhaustive below 76,500 |
| 6 | 21,011 | [witness](witnesses/jones_w6.txt), exhaustive below 21,100 |
| 7 | 5,002 | [witness](witnesses/jones_w7.txt), exhaustive below 5,521 |
| 8 | 2,015 | [witness](witnesses/jones_w8.txt), exhaustive below 2,183 |
| 9 | 717 | [witness](witnesses/jones_w9.txt), exhaustive below 880 |
| 10 | 527 | [witness](witnesses/jones_w10.txt), exhaustive below 611 |
| 11 | 337 | [witness](witnesses/jones_w11.txt), exhaustive below 350 |
| 12 | 301 | [witness](witnesses/jones_w12.txt), exhaustive below 337 |
| 13 | 217 | [witness](witnesses/jones_w13.txt), exhaustive below 225 |
| 14 | 169 | [witness](witnesses/jones_w14.txt), exhaustive below 174 |
| 15 | 162 | [witness](witnesses/jones_w15.txt), exhaustive below 167 |

### Rocksoft (CRC-64/NVME): `0xad93d23594c93659`

| HD | longest data word (bits) | | Koopman 2019 |
|---:|---:|---|---:|
| 3 | 18,446,744,073,709,551,551 | exact | not listed |
| 4 | 3,279,135,603 | exact | not listed |
| 5 | 3,838,716 | exact | not listed |
| 6 | 142,570 | exact | not listed |
| 7 | 12,998 | exact | not listed |
| 8 | 4,434 | exact | not listed |
| 9 | 1,676 | exact | not listed |
| 10 | 1,015 | exact | not listed |
| 11 | 522 | exact | not listed |
| 12 | 337 | exact | not listed |
| 13 | 219 | exact | not listed |
| 14 | 149 | exact | not listed |
| 15 | 120 | exact | not listed |
| 16 | 79 | exact | not listed |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 18,446,744,073,709,551,615 | order of x |
| 3 | 3,279,135,667 | [witness](witnesses/nvme_w3.txt), exhaustive below 6,000,000,000 |
| 4 | 3,838,780 | [witness](witnesses/nvme_w4.txt), exhaustive below 4,500,001 |
| 5 | 142,634 | [witness](witnesses/nvme_w5.txt), exhaustive below 144,001 |
| 6 | 13,062 | [witness](witnesses/nvme_w6.txt), exhaustive below 17,000 |
| 7 | 4,498 | [witness](witnesses/nvme_w7.txt), exhaustive below 5,249 |
| 8 | 1,740 | [witness](witnesses/nvme_w8.txt), exhaustive below 1,759 |
| 9 | 1,079 | [witness](witnesses/nvme_w9.txt), exhaustive below 1,151 |
| 10 | 586 | [witness](witnesses/nvme_w10.txt), exhaustive below 588 |
| 11 | 401 | [witness](witnesses/nvme_w11.txt), exhaustive below 407 |
| 12 | 283 | [witness](witnesses/nvme_w12.txt), exhaustive below 292 |
| 13 | 213 | [witness](witnesses/nvme_w13.txt), exhaustive below 230 |
| 14 | 184 | [witness](witnesses/nvme_w14.txt), exhaustive below 199 |
| 15 | 143 | [witness](witnesses/nvme_w15.txt), exhaustive below 167 |

### ISO 3309 (CRC-64/GO-ISO): `0x000000000000001b`

| HD | longest data word (bits) | | Koopman 2019 |
|---:|---:|---|---:|
| 3 | 18,446,744,073,709,551,551 | exact | **18,446,744,073,709,551,551** |
| 4 | 2,302,312,099 | exact | >= 500,000,000 |
| 5 | 6,082,497 | exact | 6,082,497 |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 18,446,744,073,709,551,615 | order of x |
| 3 | 2,302,312,163 | [witness](witnesses/iso_w3.txt), exhaustive below 7,500,000,000 |
| 4 | 6,082,561 | [witness](witnesses/iso_w4.txt), exhaustive below 6,082,600 |

<!-- table.py end -->

## ECMA-182: weights 4 and 6, proved

Koopman's table stops at "HD=7, HD=8: >= 32,768" for ECMA-182. The exact value
is 65,470, and it has a short proof as well as the search; so does the HD 5
and 6 value, 126,701. Both proofs are checked in Lean (`Checksum.Bch.ecma_w6`
and `ecma_w4`), so the Lean theorems for ECMA-182 HD 3 to 8 have no search
hypothesis.

`g = (x+1)^2 * m1 * m3 * m5 * p17` where `m1 = x^15 + x + 1` is primitive (its root
`a` has order `n = 32767`), `m3` and `m5` are the minimal polynomials of `a^3` and
`a^5`, and `p17` has degree 17 and is primitive too: `x` has order
`2^17 - 1 = 131071`, a prime, modulo `p17` (`ecma_bch.py` checks each of these
facts). Let `f` be a weight-6 multiple of `g` with lowest term `x^0` and degree
`D < 2n`.

1. Reduce the exponents of `f` mod `n`. Since `a^n = 1`, the reduced word `f'`
   still vanishes at `a^1 .. a^6`, so it lies in the length-`n` BCH code with
   designed distance 7. It has weight at most 6, so `f' = 0`: the exponents of
   `f` cancel in pairs mod `n`.
2. With every exponent in `[0, 2n)`, a residue class holds at most `r` and
   `r + n`, so `f = (1 + x^n) * h` with `h` a sum of three distinct powers.
3. `n` is odd, so `x + 1` divides `1 + x^n` exactly once; `(x+1)^2 | f` then needs
   `(x+1) | h`, i.e. `h(1) = 0`. But `h` has three terms: `h(1) = 1`.

So every weight-6 multiple has degree at least `2n = 65534`. Multiples of degree
exactly 65534 exist (`1 + x^n + x^a + x^b` times `1 + x^n`, when `p17` and `x+1`
divide the second factor); the exhaustive `crtlog` search below 65,600 found
4,082 of them and none shorter, matching the proof.

**Weight 4.** Step 1 pairs four exponents too, but below `4n` the two
exponents of a pair can be `n`, `2n` or `3n` apart. So a weight-4 multiple of
degree `D < 4n` is `f = 1 + x^(k*n) + x^b + x^(b + j*n)` with `k, j` in
`{1, 2, 3}`, and `m1 * m3 * m5` divides it automatically (it divides
`1 + x^n`). `(x+1)^2 | f` exactly when the sum of the exponents,
`(k + j)*n + 2b`, is even, i.e. when `k + j` is even. The rest is decided
modulo `p17`, where `x` generates every nonzero residue: `x^b * (1 + x^(j*n)) =
1 + x^(k*n)` fixes `b` modulo 131071, and `b < 4n < 131071`. The solutions are
`b = 0` for `k = j` (the terms cancel: no pattern), `b = 28464` for
`(k, j) = (1, 3)` and `b = 102607` for `(3, 1)`. The first is the witness, of
degree `28464 + 3n = 126765`; the second has degree 135,374 (beyond `4n`). So
`L_4 = 126765` with no search, and the exhaustive search below 126,800 agrees.

The odd weights are impossible (`(x+1) | g`), so HD >= 5 and HD >= 6 hold up to
exactly `126765 - 64 = 126,701` data bits, and HD >= 7 and HD >= 8 up to
exactly `65534 - 64 = 65,470`. Weight 8 is out of this argument's reach: the
BCH code of designed distance 7 has words of weight 8.

In Lean (`lean/Checksum/Gf.lean`, `Bch.lean`): `GF(2^15)` is built as a
commutative ring of characteristic 2 on 15-bit words, `ev` evaluates a
polynomial at a field element and is a ring map on the `mulx` remainders, and
`grind` checks the Newton identities that force a weight-4 or weight-6 word
vanishing at `a, a^3, a^5` (hence at `a .. a^6`) to pair up. The order of `x`
modulo `p17` is a kernel computation plus a primality certificate for 131071;
`b` is then unique because the period of `x` divides every exponent it fixes
(a `Nat.gcd` induction).

## What was searched, and what was not

Every search run, found or not (from `logs/`; a "none below N" run is the
lower bound for that weight). Commands are in the logs and witness headers;
`rerun.sh all` repeats the ones behind the witnesses.

<!-- runlog begin -->

| started (UTC) | generator | w | program | N | result | seconds |
|---|---|---:|---|---:|---|---:|
| 2026-12-09 15:51 | jones | 7 | hdsearch | 4,400 | none below 4,400 | 63 |
| 2026-12-09 15:52 | jones | 7 | hdsearch | 4,929 | none below 4,929 | 75 |
| 2026-12-09 15:53 | jones | 7 | hdsearch | 5,521 | **L = 5,002** | 126 |
| 2026-12-09 15:55 | jones | 9 | hdsearch | 880 | **L = 717** | 107 |
| 2026-12-09 15:57 | jones | 11 | hdsearch | 350 | **L = 337** | 168 |
| 2026-12-09 16:00 | jones | 13 | hdsearch | 200 | none below 200 | 377 |
| 2026-12-09 16:04 | ecma | 6 | crtlog | 20,000 | none below 20,000 | 33 |
| 2026-12-09 16:06 | ecma | 6 | crtlog | 40,000 | none below 40,000 | 270 |
| 2026-12-09 16:06 | jones | 13 | hdsearch | 225 | **L = 217** | 880 |
| 2026-12-09 16:21 | jones | 8 | hdsearch | 1,740 | none below 1,740 | 2,553 |
| 2026-12-09 16:23 | ecma | 6 | crtlog | 65,600 | **L = 65,534** | 2,227 |
| 2026-12-09 16:35 | jones | 4 | zech | 1,626,900 | **L = 1,626,822** | 5 |
| 2026-12-09 16:35 | jones | 6 | zech | 21,100 | **L = 21,011** | 455 |
| 2026-12-09 16:43 | nvme | 4 | zech | 3,000,000 | none below 3,000,000 | 6 |
| 2026-12-09 16:43 | nvme | 4 | zech | 4,500,001 | **L = 3,838,780** | 9 |
| 2026-12-09 16:43 | nvme | 5 | hdsearch | 120,000 | none below 120,000 | 83 |
| 2026-12-09 16:44 | nvme | 5 | hdsearch | 144,001 | **L = 142,634** | 135 |
| 2026-12-09 16:45 | ecma | 4 | crtlog | 126,800 | **L = 126,765** | 0 |
| 2026-12-09 16:45 | iso | 4 | zech | 6,082,600 | **L = 6,082,561** | 15 |
| 2026-12-09 16:45 | jones | 5 | hdsearch | 76,500 | **L = 76,413** | 46 |
| 2026-12-09 16:47 | nvme | 6 | zech | 17,000 | **L = 13,062** | 328 |
| 2026-12-09 16:52 | nvme | 3 | hdsearch | 6,000,000,000 | **L = 3,279,135,667** | 411 |
| 2026-12-09 17:03 | jones | 8 | hdsearch | 1,949 | none below 1,949 | 2,750 |
| 2026-12-09 17:04 | jones | 3 | hdsearch | 2,000,000,000 | none below 2,000,000,000 | 114 |
| 2026-12-09 17:05 | iso | 3 | hdsearch | 7,500,000,000 | **L = 2,302,312,163** | 623 |
| 2026-12-09 17:05 | ecma | 8 | crtlog | 1,851 | **L = 1,403** | 560 |
| 2026-12-09 17:15 | ecma | 10 | hdsearch | 562 | **L = 524** | 2,869 |
| 2026-12-09 17:45 | nvme | 7 | hdsearch | 5,249 | **L = 4,498** | 289 |
| 2026-12-09 17:49 | jones | 8 | hdsearch | 2,183 | **L = 2,015** | 11,858 |
| 2026-12-09 17:50 | jones | 10 | hdsearch | 337 | none below 337 | 200 |
| 2026-12-09 17:53 | jones | 12 | hdsearch | 217 | none below 217 | 1,145 |
| 2026-12-09 18:04 | ecma | 12 | hdsearch | 278 | **L = 235** | 5,788 |
| 2026-12-09 18:12 | nvme | 9 | hdsearch | 1,027 | none below 1,027 | 844 |
| 2026-12-09 18:26 | nvme | 9 | hdsearch | 1,151 | **L = 1,079** | 676 |
| 2026-12-09 18:38 | nvme | 8 | hdsearch | 1,079 | none below 1,079 | 92 |
| 2026-12-09 18:39 | nvme | 11 | hdsearch | 407 | **L = 401** | 416 |
| 2026-12-09 18:46 | nvme | 10 | hdsearch | 401 | none below 401 | 155 |
| 2026-12-09 18:49 | nvme | 13 | hdsearch | 230 | **L = 213** | 752 |
| 2026-12-09 19:01 | nvme | 12 | hdsearch | 213 | none below 213 | 230 |
| 2026-12-09 19:05 | jones | 10 | hdsearch | 611 | **L = 527** | 9,066 |
| 2026-12-09 19:41 | ecma | 14 | hdsearch | 176 | **L = 152** | 3,779 |
| 2026-12-09 21:36 | jones | 12 | hdsearch | 296 | none below 296 | 4,274 |
| 2026-12-18 01:06 | nvme | 10 | hdfast | 430 | none in [401, 430) | 48 |
| 2026-12-18 01:07 | nvme | 10 | hdfast | 465 | none in [430, 465) | 73 |
| 2026-12-18 01:08 | nvme | 10 | hdfast | 503 | none in [465, 503) | 129 |
| 2026-12-18 01:10 | nvme | 10 | hdfast | 544 | none in [503, 544) | 177 |
| 2026-12-18 01:13 | nvme | 10 | hdfast | 588 | **L = 586** | 332 |
| 2026-12-18 01:18 | nvme | 12 | hdfast | 230 | none in [213, 230) | 120 |
| 2026-12-18 01:20 | nvme | 12 | hdfast | 244 | none in [230, 244) | 148 |
| 2026-12-18 01:23 | nvme | 12 | hdfast | 259 | none in [244, 259) | 329 |
| 2026-12-18 01:28 | nvme | 12 | hdfast | 275 | none in [259, 275) | 605 |
| 2026-12-18 01:39 | nvme | 12 | hdfast | 292 | **L = 283** | 766 |
| 2026-12-18 01:51 | jones | 12 | hdfast | 337 | **L = 301** | 2,795 |
| 2026-12-18 02:38 | nvme | 8 | hdfast | 1,250 | none in [1,079, 1,250) | 52 |
| 2026-12-18 02:39 | nvme | 8 | hdfast | 1,401 | none in [1,250, 1,401) | 70 |
| 2026-12-18 02:40 | nvme | 8 | hdfast | 1,570 | none in [1,401, 1,570) | 70 |
| 2026-12-18 02:41 | nvme | 8 | hdfast | 1,759 | **L = 1,740** | 95 |
| 2026-12-18 02:43 | ecma | 16 | hdfast | 100 | none below 100 | 1,012 |
| 2026-12-18 03:07 | nvme | 14 | hdfast | 120 | none below 120 | 93 |
| 2026-12-18 03:09 | nvme | 14 | hdfast | 127 | none in [120, 127) | 99 |
| 2026-12-18 03:11 | nvme | 14 | hdfast | 134 | none in [127, 134) | 140 |
| 2026-12-18 03:13 | nvme | 14 | hdfast | 141 | none in [134, 141) | 191 |
| 2026-12-18 03:16 | ecma | 16 | hdfast | 101 | none in [100, 101) | 244 |
| 2026-12-18 03:20 | ecma | 16 | hdfast | 107 | none in [101, 107) | 596 |
| 2026-12-18 03:30 | ecma | 16 | hdfast | 113 | none in [107, 113) | 3,295 |
| 2026-12-18 04:25 | jones | 3 | hdsearch | 12,296,205,813 | **L = 12,296,205,812** | 662 |
| 2026-12-18 04:36 | ecma | 16 | hdfast | 116 | none in [113, 116) | 1,000 |
| 2026-12-18 04:53 | ecma | 16 | hdfast | 119 | none in [116, 119) | 1,132 |
| 2026-12-18 05:12 | ecma | 16 | hdfast | 122 | none in [119, 122) | 1,600 |
| 2026-12-18 06:02 | nvme | 14 | hdfast | 149 | none in [141, 149) | 315 |
| 2026-12-18 06:03 | jones | 14 | hdfast | 120 | none below 120 | 90 |
| 2026-12-18 06:04 | jones | 14 | hdfast | 127 | none in [120, 127) | 97 |
| 2026-12-18 06:06 | jones | 14 | hdfast | 134 | none in [127, 134) | 138 |
| 2026-12-18 06:08 | nvme | 14 | hdfast | 157 | none in [149, 157) | 670 |
| 2026-12-18 06:08 | jones | 14 | hdfast | 141 | none in [134, 141) | 207 |
| 2026-12-18 06:11 | jones | 14 | hdfast | 149 | none in [141, 149) | 281 |
| 2026-12-18 06:16 | jones | 14 | hdfast | 157 | none in [149, 157) | 659 |
| 2026-12-18 06:19 | nvme | 14 | hdfast | 165 | none in [157, 165) | 786 |
| 2026-12-18 06:27 | jones | 14 | hdfast | 165 | none in [157, 165) | 830 |
| 2026-12-18 06:32 | nvme | 14 | hdfast | 174 | none in [165, 174) | 1,421 |
| 2026-12-18 06:32 | ecma | 16 | hdfast | 124 | none in [122, 124) | 1,690 |
| 2026-12-18 06:41 | jones | 14 | hdfast | 174 | **L = 169** | 1,606 |
| 2026-12-18 06:47 | ecma | 16 | hdfast | 126 | none in [125, 126) | 1,610 |
| 2026-12-18 06:47 | ecma | 16 | hdfast | 128 | none in [127, 128) | 1,843 |
| 2026-12-18 06:47 | ecma | 16 | hdfast | 127 | none in [126, 127) | 1,254 |
| 2026-12-18 06:48 | ecma | 16 | hdfast | 125 | none in [124, 125) | 1,395 |
| 2026-12-18 06:56 | nvme | 14 | hdfast | 183 | none in [174, 183) | 1,748 |
| 2026-12-18 07:01 | ecma | 16 | hdfast | 129 | none in [128, 129) | 1,857 |
| 2026-12-18 07:08 | jones | 15 | hdfast | 110 | none below 110 | 482 |
| 2026-12-18 07:08 | ecma | 16 | hdfast | 132 | none in [131, 132) | 1,695 |
| 2026-12-18 07:16 | jones | 15 | hdfast | 116 | none in [110, 116) | 666 |
| 2026-12-19 06:34 | ecma | 16 | hdfast | 130 | **L = 129** | 5,017 |
| 2026-12-19 07:59 | jones | 15 | hdfast | 122 | none in [116, 122) | 1,325 |
| 2026-12-19 08:21 | jones | 15 | hdfast | 129 | none in [122, 129) | 1,643 |
| 2026-12-19 08:49 | jones | 15 | hdfast | 136 | none in [129, 136) | 2,967 |
| 2026-12-19 09:38 | jones | 15 | hdfast | 143 | none in [136, 143) | 4,562 |
| 2026-12-19 10:54 | jones | 15 | hdfast | 151 | none in [143, 151) | 8,304 |
| 2026-12-19 13:13 | jones | 15 | hdfast | 159 | none in [151, 159) | 11,560 |
| 2026-12-19 22:08 | jones | 15 | hdfast | 167 | **L = 162** | 6,020 |
| 2026-12-19 23:52 | nvme | 14 | hdfast | 199 | **L = 184** | 1,931 |
| 2026-12-20 00:25 | nvme | 15 | hdfast | 167 | **L = 143** | 5,440 |

101 runs; their wall times add up to 39.1 hours on 4 cores. The runs of 2026-12-09 overlapped (and some were paused while another ran), so those took about 7 hours of elapsed time; the later ones ran one at a time on each machine. From 2026-12-18 06:00 UTC the searches were split over up to nine 4-core machines: the NVMe weight-14 and the Jones weight-14 and -15 searches range by range, and the ECMA-182 weight-16 search one degree per run (`run_range.py`), each machine taking every fifth degree from 124 (degree 129, which holds the minimum, finished on 2026-12-19). The last three runs (2026-12-19 and 20, one after another on one machine) settled the last cells: Jones and NVMe weight 15 below degree 167, each one run from degree 0 in which both halves of the meet-in-the-middle share one table of 988 million entries (13.8 GB, `--b2 5 --a2 5`), and NVMe weight 14 in [183, 199). The logs of all machines are merged, and a lower bound counts only degrees some logged run enumerated.

<!-- runlog end -->

Round 1 (2026-12-09) stopped at the 8-hour budget the brief set (about 7 hours
of searching on 4 cores, 15:50 to 22:48 UTC). Round 2 (2026-12-18 to
2026-12-20) added `hdfast` and continued the open cells until none was left;
the last, NVMe HD 16, was settled on 2026-12-20 at 01:56 UTC. Cells still open
(generated from the tables above, with the range each is known to lie in and
the search that would settle it):

<!-- open begin -->

None: every cell of the four tables above is exact.

<!-- open end -->

ISO 3309 is tabulated to HD=5 only, as in Koopman's table; its HD=4 cell was
the open one.

Run times in the run table are wall-clock and include time a search spent
paused: on 2026-12-09, from 18:35 UTC, a small scheduler ran one search at a
time (SIGSTOP on the others), because several 4-thread searches on 4 cores were
evicting each other's tables and getting less done in total.

## Agreement with the published values

Every cell of Koopman's table that this work recomputed agrees with it:
ECMA-182 HD 3-6, Jones HD 3-7, ISO HD 3 and 5. Jones HD 4 (12,296,205,748)
took the longest single search: `hdsearch tri` enumerated every weight-3
multiple below 12,296,205,813 in 11 minutes and found only Koopman's
pattern. `cross_check.py` also reproduces Koopman's complete
CRC-32 (IEEE 802.3) and CRC-32C lists. Where Koopman gives only a lower bound
(`>=`) or a `?`, the tables above are new; in each such cell the new value is
consistent with Koopman's bound.
