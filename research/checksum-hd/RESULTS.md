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
| 9 | <= 65,470 | upper bound | ? |
| 10 | <= 65,470 | upper bound | ? |
| 11 | <= 65,470 | upper bound | ? (>= 168) |
| 12 | <= 65,470 | upper bound | ? |
| 13 | <= 65,470 | upper bound | ? |
| 14 | <= 65,470 | upper bound | ? |
| 15 | <= 65,470 | upper bound | ? |
| 16 | <= 65,470 | upper bound | ? |
| 17 | <= 65,470 | upper bound | ? (>= 60) |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 8,589,606,914 | order of x |
| 3 | inf | odd weight, (x+1) | g |
| 4 | 126,765 | [witness](witnesses/ecma_w4.txt), exhaustive below 126,800 |
| 5 | inf | odd weight, (x+1) | g |
| 6 | 65,534 | [witness](witnesses/ecma_w6.txt), exhaustive below 65,600 |
| 7 | inf | odd weight, (x+1) | g |
| 8 | >= 7 | not searched |
| 9 | inf | odd weight, (x+1) | g |
| 10 | >= 9 | not searched |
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
| 9 | 1,676 .. 4,938 | interval | ? |
| 10 | 653 | exact | ? |
| 11 | <= 653 | upper bound | ? (>= 163) |
| 12 | <= 273 | upper bound | ? (>= 109) |
| 13 | <= 273 | upper bound | ? (>= 88) |
| 14 | <= 153 | upper bound | ? (>= 75) |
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
| 8 | >= 1,740 | [search](logs/jones_w8.log), none below 1,740 |
| 9 | 717 | [witness](witnesses/jones_w9.txt), exhaustive below 880 |
| 10 | >= 9 | not searched |
| 11 | 337 | [witness](witnesses/jones_w11.txt), exhaustive below 350 |
| 12 | >= 11 | not searched |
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
| 8 | <= 12,998 | upper bound | not listed |
| 9 | <= 12,998 | upper bound | not listed |
| 10 | <= 12,998 | upper bound | not listed |
| 11 | <= 12,998 | upper bound | not listed |
| 12 | <= 12,998 | upper bound | not listed |
| 13 | <= 12,998 | upper bound | not listed |
| 14 | <= 12,998 | upper bound | not listed |
| 15 | <= 12,998 | upper bound | not listed |
| 16 | <= 12,998 | upper bound | not listed |
| 17 | <= 12,998 | upper bound | not listed |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 18,446,744,073,709,551,615 | order of x |
| 3 | 3,279,135,667 | [witness](witnesses/nvme_w3.txt), exhaustive below 6,000,000,000 |
| 4 | 3,838,780 | [witness](witnesses/nvme_w4.txt), exhaustive below 4,500,001 |
| 5 | 142,634 | [witness](witnesses/nvme_w5.txt), exhaustive below 144,001 |
| 6 | 13,062 | [witness](witnesses/nvme_w6.txt), exhaustive below 17,000 |
| 7 | >= 6 | not searched |
| 8 | >= 7 | not searched |
| 9 | >= 8 | not searched |
| 10 | >= 9 | not searched |
| 11 | >= 10 | not searched |
| 12 | >= 11 | not searched |
| 13 | >= 12 | not searched |
| 14 | >= 13 | not searched |
| 15 | >= 14 | not searched |
| 16 | >= 15 | not searched |

### ISO 3309 (CRC-64/GO-ISO): `0x000000000000001b`

| HD | longest data word (bits) | | Koopman 2019 |
|---:|---:|---|---:|
| 3 | 18,446,744,073,709,551,551 | exact | **18,446,744,073,709,551,551** |
| 4 | <= 18,446,744,073,709,551,551 | upper bound | >= 500,000,000 |
| 5 | <= 6,082,497 | upper bound | 6,082,497 |

| w | L_w (min. degree) | evidence |
|---:|---:|---|
| 2 | 18,446,744,073,709,551,615 | order of x |
| 3 | >= 2 | not searched |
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

RUNLOG

## Agreement with the published values

Every cell of Koopman's table that this work recomputed agrees with it:
ECMA-182 HD 3-6, Jones HD 3 and 5-7, ISO HD 3 and 5 (plus Jones HD 4 as an
upper bound by witness). `cross_check.py` also reproduces Koopman's complete
CRC-32 (IEEE 802.3) and CRC-32C lists. Where Koopman gives only a lower bound
(`>=`) or a `?`, the tables above are new; in each such cell the new value is
consistent with Koopman's bound.
