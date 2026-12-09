# OP-20 results: Hamming distances of the CRC-64s in use

Koopman's CRC Polynomial Zoo, 64-bit page (https://users.ece.cmu.edu/~koopman/crc/crc64.html,
"UNDER CONSTRUCTION", last update 2019-11), transcribed in [koopman64.tsv](koopman64.tsv).
An entry is the longest data word, in bits, for which the CRC still has Hamming
distance HD: every error of HD - 1 or fewer bits is detected. All numbers below
are for 64-bit CRCs, so an entry is `min(L_2, ..., L_{HD-1}) - 64`, where `L_w` is
the smallest degree of a weight-`w` multiple of the generator (see
[README.md](README.md)).

## Summary

HEADLINE

## Check it

```sh
make verify.checksum                                   # everything below, about a minute
python3 -I research/checksum-hd/verify_witnesses.py    # each witness divides its generator (Python)
cargo run -q --release -p checksum -- witness research/checksum-hd/witnesses/*.txt   # same, in Rust
python3 -I research/checksum-hd/ecma_bch.py            # premises of the ECMA weight-6 proof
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
| 13 | <= 460 | upper bound | ? |
| 14 | <= 460 | upper bound | ? |
| 15 | <= 460 | upper bound | ? |
| 16 | <= 460 | upper bound | ? |
| 17 | <= 460 | upper bound | ? (>= 60) |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 8,589,606,914 | order of x |
| 3 | inf | odd weight, (x+1) | g |
| 4 | 126,765 | [witness](witnesses/ecma_w4.txt), exhaustive below 126,800 |
| 5 | inf | odd weight, (x+1) | g |
| 6 | 65,534 | [witness](witnesses/ecma_w6.txt), exhaustive below 65,600 |
| 7 | inf | odd weight, (x+1) | g |
| 8 | 1,403 | [witness](witnesses/ecma_w8.txt), exhaustive below 1,851 |
| 9 | inf | odd weight, (x+1) | g |
| 10 | 524 | [witness](witnesses/ecma_w10.txt), exhaustive below 562 |
| 11 | inf | odd weight, (x+1) | g |
| 12 | >= 11 | not searched |
| 13 | inf | odd weight, (x+1) | g |
| 14 | >= 13 | not searched |
| 15 | inf | odd weight, (x+1) | g |
| 16 | >= 15 | not searched |

### Jones (CRC-64/REDIS): `0xad93d23594c935a9`

| HD | longest data word (bits) | | Koopman 2019 |
|---:|---:|---|---:|
| 3 | 18,446,744,073,709,551,551 | exact | **18,446,744,073,709,551,551** |
| 4 | 1,999,999,936 .. 12,296,205,748 | interval | 12,296,205,748 |
| 5 | 1,626,758 | exact | 1,626,758 |
| 6 | 76,349 | exact | 76,349 |
| 7 | 20,947 | exact | 20,947 |
| 8 | 4,938 | exact | ? (>= 1,024) |
| 9 | 1,885 .. 4,938 | interval | ? |
| 10 | 653 | exact | ? |
| 11 | 273 .. 653 | interval | ? (>= 163) |
| 12 | 273 | exact | ? (>= 109) |
| 13 | 153 .. 273 | interval | ? (>= 88) |
| 14 | 153 | exact | ? (>= 75) |
| 15 | <= 153 | upper bound | ? (>= 66) |
| 16 | <= 153 | upper bound | ? (>= 66) |
| 17 | <= 153 | upper bound | 51 |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 18,446,744,073,709,551,615 | order of x |
| 3 | 2,000,000,000 .. 12,296,205,812 | [witness](witnesses/jones_w3.txt); [search](logs/jones_w3.log) none below 2,000,000,000 |
| 4 | 1,626,822 | [witness](witnesses/jones_w4.txt), exhaustive below 1,626,900 |
| 5 | 76,413 | [witness](witnesses/jones_w5.txt), exhaustive below 76,500 |
| 6 | 21,011 | [witness](witnesses/jones_w6.txt), exhaustive below 21,100 |
| 7 | 5,002 | [witness](witnesses/jones_w7.txt), exhaustive below 5,521 |
| 8 | >= 1,949 | [search](logs/jones_w8.log), none below 1,949 |
| 9 | 717 | [witness](witnesses/jones_w9.txt), exhaustive below 880 |
| 10 | >= 337 | [search](logs/jones_w10.log), none below 337 |
| 11 | 337 | [witness](witnesses/jones_w11.txt), exhaustive below 350 |
| 12 | >= 217 | [search](logs/jones_w12.log), none below 217 |
| 13 | 217 | [witness](witnesses/jones_w13.txt), exhaustive below 225 |
| 14 | >= 13 | not searched |
| 15 | >= 14 | not searched |
| 16 | >= 15 | not searched |

### Rocksoft (CRC-64/NVME): `0xad93d23594c93659`

| HD | longest data word (bits) | | Koopman 2019 |
|---:|---:|---|---:|
| 3 | 18,446,744,073,709,551,551 | exact | not listed |
| 4 | 3,279,135,603 | exact | not listed |
| 5 | 3,838,716 | exact | not listed |
| 6 | 142,570 | exact | not listed |
| 7 | 12,998 | exact | not listed |
| 8 | 4,434 | exact | not listed |
| 9 | 1,015 .. 4,434 | interval | not listed |
| 10 | 1,015 | exact | not listed |
| 11 | 337 .. 1,015 | interval | not listed |
| 12 | 337 | exact | not listed |
| 13 | 149 .. 337 | interval | not listed |
| 14 | 149 | exact | not listed |
| 15 | <= 149 | upper bound | not listed |
| 16 | <= 149 | upper bound | not listed |
| 17 | <= 149 | upper bound | not listed |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 18,446,744,073,709,551,615 | order of x |
| 3 | 3,279,135,667 | [witness](witnesses/nvme_w3.txt), exhaustive below 6,000,000,000 |
| 4 | 3,838,780 | [witness](witnesses/nvme_w4.txt), exhaustive below 4,500,001 |
| 5 | 142,634 | [witness](witnesses/nvme_w5.txt), exhaustive below 144,001 |
| 6 | 13,062 | [witness](witnesses/nvme_w6.txt), exhaustive below 17,000 |
| 7 | 4,498 | [witness](witnesses/nvme_w7.txt), exhaustive below 5,249 |
| 8 | >= 1,079 | [search](logs/nvme_w8.log), none below 1,079 |
| 9 | 1,079 | [witness](witnesses/nvme_w9.txt), exhaustive below 1,151 |
| 10 | >= 401 | [search](logs/nvme_w10.log), none below 401 |
| 11 | 401 | [witness](witnesses/nvme_w11.txt), exhaustive below 407 |
| 12 | >= 213 | [search](logs/nvme_w12.log), none below 213 |
| 13 | 213 | [witness](witnesses/nvme_w13.txt), exhaustive below 230 |
| 14 | >= 13 | not searched |
| 15 | >= 14 | not searched |
| 16 | >= 15 | not searched |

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

## ECMA-182: why weight 6 needs 65,534 bits

Koopman's table stops at "HD=7, HD=8: >= 32,768" for ECMA-182. The exact value
is 65,470, and it has a short proof as well as the search.

`g = (x+1)^2 * m1 * m3 * m5 * p17` where `m1 = x^15 + x + 1` is primitive (its root
`a` has order `n = 32767`), `m3` and `m5` are the minimal polynomials of `a^3` and
`a^5`, and `p17` has degree 17 (`ecma_bch.py` checks each of these facts). Let
`f` be a weight-6 multiple of `g` with lowest term `x^0` and degree `D < 2n`.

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
4,082 of them and none shorter, matching the proof. Weight 4 needs 126,765
and the odd weights are impossible (`(x+1) | g`), so HD >= 7 and HD >= 8 both
hold up to exactly `65534 - 64 = 65,470` data bits.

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
| 2026-12-09 17:50 | jones | 10 | hdsearch | 337 | none below 337 | 200 |
| 2026-12-09 17:53 | jones | 12 | hdsearch | 217 | none below 217 | 1,145 |
| 2026-12-09 18:12 | nvme | 9 | hdsearch | 1,027 | none below 1,027 | 844 |
| 2026-12-09 18:26 | nvme | 9 | hdsearch | 1,151 | **L = 1,079** | 676 |
| 2026-12-09 18:38 | nvme | 8 | hdsearch | 1,079 | none below 1,079 | 92 |
| 2026-12-09 18:39 | nvme | 11 | hdsearch | 407 | **L = 401** | 416 |
| 2026-12-09 18:46 | nvme | 10 | hdsearch | 401 | none below 401 | 155 |
| 2026-12-09 18:49 | nvme | 13 | hdsearch | 230 | **L = 213** | 752 |
| 2026-12-09 19:01 | nvme | 12 | hdsearch | 213 | none below 213 | 230 |

37 runs, 5.6 hours of wall time in all (several ran side by side on 4 cores).

<!-- runlog end -->

NOTSEARCHED

## Agreement with the published values

Every cell of Koopman's table that this work recomputed agrees with it:
ECMA-182 HD 3-6, Jones HD 3 and 5-7, ISO HD 3 and 5 (plus Jones HD 4 as an
upper bound by witness). `cross_check.py` also reproduces Koopman's complete
CRC-32 (IEEE 802.3) and CRC-32C lists. Where Koopman gives only a lower bound
(`>=`) or a `?`, the tables above are new; in each such cell the new value is
consistent with Koopman's bound.
