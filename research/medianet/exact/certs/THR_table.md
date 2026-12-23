# Exact monotone circuit sizes of small threshold functions

s(k, n) = minimum number of fan-in-2 AND/OR gates in a circuit computing THR_k^n (1 iff at least
k of the n inputs are 1) = minimum number of min/max operations that return the k-th largest of
n values (0-1 principle). Duality (LEMMAS.md L2): s(k, n) = s(n-k+1, n). MAJ_n = THR_{(n+1)/2}^n.

| n \ k | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 2 | 1 | 1 | | | | | |
| 3 | 2 | **4**† | 2 | | | | |
| 4 | 3 | **7**† | **7**† | 3 | | | |
| 5 | 4 | **10**† | **10** | **10**† | 4 | | |
| 6 | 5 | 12..13 | **15** | **15** | 12..13 | 5 | |
| 7 | 6 | | | 19..20 | | | 6 |

Bold = exact, proved here; † = the value was known before (last paragraph); a..b = proven lower
bound a, circuit with b gates. k = 1 and k = n are OR/AND chains (n - 1, LEMMAS.md L3). Values for
k and n-k+1 come from separate runs (both computed for n <= 5, and they agree).

| entry | lower bound record | circuit |
|---|---|---|
| s(2,3) = 4 | THR2_3.cert (also MAJ3_lb4.cert) | circuits/THR2_3.mm |
| s(2,4) = s(3,4) = 7 | THR2_4.cert, THR3_4.cert | circuits/THR2_4.mm, THR3_4.mm |
| s(2,5) = s(4,5) = 10 | THR2_5.cert, THR4_5.cert | circuits/THR2_5.mm, THR4_5.mm |
| s(3,5) = 10 (MAJ_5) | THR3_5.cert (also MAJ5_lb10.cert) | circuits/THR3_5.mm, kernels/median5_exact.mm |
| s(2,6) >= 12 | THR2_6.cert (h <= 11 refuted) | circuits/THR2_6_ub13.mm (13) |
| s(3,6) = s(4,6) = 15 | THR3_6.cert (h <= 12 monolithic; h = 13 THR3_6_g13_r1s_d3.cert, 185 cubes + cover; h = 14 THR3_6_g14_r1s_d3.cert, 1,563 cubes after re-splitting + covers) | circuits/THR3_6_ub15.mm (15, median7 with one input fixed) |
| s(4,7) >= 19 (MAJ_7) | THR4_7.cert (table7_s15.txt; h <= 17 monolithic, h = 18 THR4_7_g18_r2s_d3.cert, 2,657 cube and cover CNFs, DRAT or LRAT proof each); earlier MAJ7_lb18.cert, MAJ7_lb17.cert (table7_s14.txt) | kernels/median7.mm (20) |

The n = 6 and n = 7 records use restriction counting (LEMMAS.md L5) with the tables
`table6.txt` (the n <= 5 values above), `table7_s14.txt` and `table7_s15.txt` (n <= 6, with
s(2,6) >= 12 and s(3,6) >= 14 or = 15). Each table entry is a proven lower bound from a record
in this directory.

Independent cross-check: `naive_cnf.py` (no symmetry breaking, full truth table, shares no code
with `maj_cnf.py`) also refutes s(2,3) <= 3, s(2,4) <= 6 and s(3,4) <= 6 (kissat, < 1 s each).

Literature (searched December 2026): asymptotics are known (Sergeev, *On the complexity of monotone
circuits for threshold symmetric Boolean functions*, Diskretnaya Matematika 32(1), 2020: threshold-2
2n + Theta(sqrt n), threshold-3 3n + O(log n)). The values marked † follow from Knuth, *The Art of
Computer Programming* 4A (2011), 7.1.2, Figs. 9 and 10 (least number of two-input gates of any kind:
7 for THR_2^4 and THR_3^4, 10 for THR_4^5 and its dual), or are in B. Seidler's catalogs of AND/OR
programs (2022; dissertation, Rutgers 2023, Table 2.5): 4 for THR_2^3, 7 for THR_2^4 and THR_3^4.
Those catalogs have 11 for THR_2^5 and THR_4^5 and 13 for MAJ_5, found by search; the records here
correct all three to 10. s(3,6) = s(4,6) = 15 was not found elsewhere.
