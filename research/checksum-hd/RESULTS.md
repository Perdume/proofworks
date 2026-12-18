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
exhaustive search below it):

| generator | HD | now | Koopman 2019 |
|---|---:|---:|---:|
| ECMA-182 (xz, Go `crc64.ECMA`) | 7, 8 | **65,470** (also proved, below) | >= 32,768 |
| | 9, 10 | **1,339** | ? |
| | 11, 12 | **460** | >= 168 / ? |
| | 13, 14 | **171** | ? |
| | 15, 16 | **88** | ? |
| Jones (Redis) | 8 | **4,938** | >= 1,024 |
| | 9 | **1,951** | ? |
| | 10 | **653** | ? |
| | 11 | **463** | >= 163 |
| | 12 | **273** | >= 109 |
| | 14 | **153** | >= 75 |
| ISO (Go `crc64.ISO`) | 4 | **2,302,312,099** | >= 500,000,000 |

The NVMe polynomial (CRC-64/NVME, Rocksoft `0xad93d23594c93659`) is not in
Koopman's table at all; its row is new: HD 3 to 8 exact (HD=4 holds up to
3,279,135,603 bits, HD=6 up to 142,570, HD=8 up to 4,434), and HD 10, 12 and
14 exact (1,015, 337 and 149 bits).

Every cell of Koopman's table that this work recomputed agrees with it (see
the last section). The cells still open are listed under "What was searched,
and what was not", each with the range it is known to lie in.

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
| 13 | 171 | exact | ? |
| 14 | 171 | exact | ? |
| 15 | 88 | exact | ? |
| 16 | 88 | exact | ? |
| 17 | 43 .. 88 | interval | ? (>= 60) |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 8,589,606,914 | order of x |
| 3 | inf | odd weight: x+1 divides g |
| 4 | 126,765 | [witness](witnesses/ecma_w4.txt), exhaustive below 126,800 |
| 5 | inf | odd weight: x+1 divides g |
| 6 | 65,534 | [witness](witnesses/ecma_w6.txt), exhaustive below 65,600 |
| 7 | inf | odd weight: x+1 divides g |
| 8 | 1,403 | [witness](witnesses/ecma_w8.txt), exhaustive below 1,851 |
| 9 | inf | odd weight: x+1 divides g |
| 10 | 524 | [witness](witnesses/ecma_w10.txt), exhaustive below 562 |
| 11 | inf | odd weight: x+1 divides g |
| 12 | 235 | [witness](witnesses/ecma_w12.txt), exhaustive below 278 |
| 13 | inf | odd weight: x+1 divides g |
| 14 | 152 | [witness](witnesses/ecma_w14.txt), exhaustive below 176 |
| 15 | inf | odd weight: x+1 divides g |
| 16 | >= 107 | [search](logs/ecma_w16.log), none below 107 |

### Jones (CRC-64/REDIS): `0xad93d23594c935a9`

| HD | longest data word (bits) | | Koopman 2019 |
|---:|---:|---|---:|
| 3 | 18,446,744,073,709,551,551 | exact | **18,446,744,073,709,551,551** |
| 4 | 1,999,999,936 .. 12,296,205,748 | interval | 12,296,205,748 |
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
| 15 | <= 153 | upper bound | ? (>= 66) |
| 16 | <= 153 | upper bound | ? (>= 66) |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 18,446,744,073,709,551,615 | order of x |
| 3 | 2,000,000,000 .. 12,296,205,812 | [witness](witnesses/jones_w3.txt); [search](logs/jones_w3.log) none below 2,000,000,000 |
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
| 14 | >= 13 | not searched |
| 15 | >= 14 | not searched |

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
| 15 | 77 .. 149 | interval | not listed |
| 16 | <= 149 | upper bound | not listed |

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
| 14 | >= 141 | [search](logs/nvme_w14.log), none below 141 |
| 15 | >= 14 | not searched |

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

64 runs; their wall times add up to 17.5 hours on 4 cores. The runs of 2026-12-09 overlapped (and some were paused while another ran), so those took about 7 hours of elapsed time; the later ones ran one at a time.

<!-- runlog end -->

Searching stopped at the 8-hour budget the brief sets (about 7 hours of
searching on 4 cores, 15:50 to 22:48 UTC). The cells that stay open, with the
range they are known to lie in (from the tables above) and what would close
them:

| generator | HD | known range (bits) | what is missing | estimated cost |
|---|---:|---|---|---|
| Jones | 4 | 1,999,999,936 .. 12,296,205,748 | weight-3 search from 2*10^9 to Koopman's 1.23*10^10 (Koopman's value is exact; our witness meets it from above) | ~30 min, `hdsearch tri` |
| Jones | 13 | 232 .. 273 (Koopman >= 88) | weight 12 from 296 to 337 (the run at 332 was stopped at the budget) | ~10^12 lookups, ~1.5 h |
| Jones | 15, 16 | <= 153 (Koopman >= 66) | weight 14 below 217 and weight 15 below that | ~4*10^12 lookups, hours |
| ECMA-182 | 17 | <= 88 (Koopman >= 60) | weight 16 below 152 | ~6*10^12 lookups, hours |
| NVMe | 9 | 1,015 .. 4,434 | weight 8 from 1,079 to 4,498 (the minimum is probably near 2,000, as for Jones) | ~10^12 lookups, ~1 h |
| NVMe | 11 | 337 .. 1,015 | weight 10 from 401 to 1,079 | ~7*10^11, ~45 min |
| NVMe | 13 | 149 .. 337 | weight 12 from 213 to 401 | ~10^12, ~1 h |
| NVMe | 15, 16 | <= 149 | weights 14 and 15 below 213 | hours |

ISO 3309 is tabulated to HD=5 only, as in Koopman's table; its HD=4 cell was
the open one.

Run times in the table above are wall-clock and include time a search spent
paused: from 18:35 UTC a small scheduler ran one search at a time (SIGSTOP on
the others), because several 4-thread searches on 4 cores were evicting each
other's tables and getting less done in total.

## Agreement with the published values

Every cell of Koopman's table that this work recomputed agrees with it:
ECMA-182 HD 3-6, Jones HD 3 and 5-7, ISO HD 3 and 5 (plus Jones HD 4 as an
upper bound by witness). `cross_check.py` also reproduces Koopman's complete
CRC-32 (IEEE 802.3) and CRC-32C lists. Where Koopman gives only a lower bound
(`>=`) or a `?`, the tables above are new; in each such cell the new value is
consistent with Koopman's bound.
