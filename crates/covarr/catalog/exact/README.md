# Exact sizes

Covering arrays whose size is proved optimal in Lean 4: each file here is the
upper-bound half of a `CANumberIs t k v N` theorem in
[`lean/Covarr/Lower/Results.lean`](../../../../lean/Covarr/Lower/Results.lean),
and the lower-bound half is a SAT refutation of "a CA(N-1; t, k, v) exists",
checked by Lean's verified LRAT checker ([`lean/Covarr/README.md`](../../../../lean/Covarr/README.md)).
All were produced by `covarr ca` or `covarr construct` and are re-checked by both
covarr verifiers in `make verify` and by the Lean kernel in `make lean`.

| CAN(t, k, v) = N | for k | certificate (largest k) | refuted in Lean |
|---|---|---|---|
| CAN(2, k, 2) = 4 | 2-3 | `CA_4_2_3_2.ca` | CA(3; 2, 2, 2) |
| CAN(2, 4, 2) = 5 | 4 | `CA_5_2_4_2.ca` | CA(4; 2, 4, 2) |
| CAN(2, k, 2) = 6 | 5-10 | `CA_6_2_10_2.ca` | CA(5; 2, 5, 2) |
| CAN(2, k, 2) = 7 | 11-15 | `CA_7_2_15_2.ca` | CA(6; 2, 11, 2) |
| CAN(3, k, 2) = 8 | 3-4 | `CA_8_3_4_2.ca` | CA(7; 3, 3, 2) |
| CAN(3, 5, 2) = 10 | 5 | `CA_10_3_5_2.ca` | CA(9; 3, 5, 2) |
| CAN(3, k, 2) = 12 | 6-11 | `CA_12_3_11_2.ca` | CA(11; 3, 6, 2) |
| CAN(4, k, 2) = 16 | 4-5 | `CA_16_4_5_2.ca` | CA(15; 4, 4, 2) |
| CAN(4, 6, 2) = 21 | 6 | `CA_21_4_6_2.ca` | CA(20; 4, 6, 2) |
| CAN(4, k, 2) = 24 | 7-12 | `CA_24_4_12_2.ca` | CA(23; 4, 7, 2) |
| CAN(2, k, 3) = 9 | 2-4 | `CA_9_2_4_3.ca` | CA(8; 2, 2, 3) |
| CAN(2, 5, 3) = 11 | 5 | `CA_11_2_5_3.ca` | CA(10; 2, 5, 3) |
| CAN(2, k, 3) = 12 | 6-7 | `CA_12_2_7_3.ca` | CA(11; 2, 6, 3) |
| CAN(3, k, 3) = 27 | 3-4 | `CA_27_3_4_3.ca` | CA(26; 3, 3, 3) |
| CAN(2, k, 4) = 16 | 2-5 | `CA_16_2_5_4.ca` | CA(15; 2, 2, 4) |
| CAN(2, k, 5) = 25 | 2-6 | `CA_25_2_6_5.ca` | CA(24; 2, 2, 5) |

These are known values (they agree with the published tables); what is new is
that each is a Lean theorem. Fewer columns keep a covering array and more
columns keep a non-existence result, so one certificate and one refutation
cover the whole range of k.
