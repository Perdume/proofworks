# sortnet 실행 로그 표

`results/runs.jsonl`(원본 로그)에서 `table.py`로 만든 표다. 각 행의 접두부 파일은 `prefixes/`에 있고, 다음 명령으로 다시 돌릴 수 있다.

```sh
python3 research/sortnet/solve.py research/sortnet/results/prefixes/<prefix file> <suffix depth> [--enc-flags=" <suffix encoding>"]
```

- total depth = 접두부 깊이 + SAT로 찾는 층 수 (6+7 또는 5+8). 8층 행은 5층 접두부 뒤 6층부터 SAT가 정한다.
- suffix encoding: `symmetric (reflection)`은 반사 `c -> n-1-c`에 대칭인 완성, `--tau hyperK`는 초입방체 대합 K를 거울로 쓰는 대칭 완성, `--asym`은 대칭 제약 없음.
- UNSAT은 "이 접두부와 이 인코딩(끝 두 층 제약 포함) 아래 해당 깊이의 완성이 없다"는 조건부 결과다. TIMEOUT은 아무것도 말하지 않는다.
- `--merge-last`: 접두부 마지막 층이 부분 층이고 첫 SAT 층이 그 층을 채운다. total depth는 이미 1을 뺀 값이다(5층 + 부분 6층 + SAT 8층 = 13).
- `--sym-layers K`: 앞 K개 SAT 층만 반사 대칭, 나머지는 자유.
- 2차(2026-12-09) 행: 탐욕 경계 보정(n=26·28), 부분 6층, 5층 + SAT 8층. RESULTS.md 8절.
- 4 vCPU Xeon 2.3GHz, CaDiCaL 1.9.5 (pysat), 여러 실행이 동시에 돌았으므로 시간은 대략값이다.

| n | total depth | result | prefix outputs | vectors encoded | clauses | suffix encoding | solve s | prefix file | note |
|---|---|---|---|---|---|---|---|---|---|
| 26 | 13 | SAT | 710 | 344 | 185,754 | symmetric (reflection) | 8.39 | `9307418de3_p00_o710.txt` | verified 2^26: depth 13, size 154 |
| 26 | 13 | SAT | 750 | 363 | 207,971 | symmetric (reflection) | 12.33 | `87d28bd21e_p00_o750.txt` | verified 2^26: depth 13, size 151 |
| 26 | 13 | SAT | 790 | 385 | 203,374 | symmetric (reflection) | 2.76 | `3ea115aa4e_p00_o790.txt` | verified 2^26: depth 13, size 150 |
| 26 | 13 | SAT | 834 | 407 | 211,589 | symmetric (reflection) | 6.76 | `381734fc81_p00_o834.txt` | verified 2^26: depth 13, size 152 |
| 26 | 13 | SAT | 930 | 457 | 242,752 | symmetric (reflection) | 6.73 | `c8fed26307_p60_o930.txt` | verified 2^26: depth 13, size 154 |
| 26 | 13 | SAT | 1000 | 490 | 284,545 | symmetric (reflection) | 20.19 | `6bee9723a3_w02_o1000.txt` | verified 2^26: depth 13, size 152 |
| 26 | 13 | UNSAT | 1120 | 550 | 348,062 | symmetric (reflection) | 380.88 | `1687c79f1b_w03_o1120.txt` | weakened n=26 prefix (mirror pairs removed from layer 6) |
| 26 | 13 | SAT | 1826 | 902 | 680,806 | cegar(init=64,add=32,seed=1) | 271.77 | `c97802b1ac_n26_nest5.txt` | verified 2^26: depth 13, size 155 |
| 26 | 13 | SAT | 1826 | 902 | 680,806 | cegar(init=300,add=64,seed=2) | 232.09 | `c97802b1ac_n26_nest5.txt` | verified 2^26: depth 13, size 155 |
| 26 | 13 | SAT | 1826 | 902 | 680,806 | symmetric (reflection) | 85.59 | `c97802b1ac_n26_nest5.txt` | verified 2^26: depth 13, size 156 |
| 26 | 13 | SAT | 1826 | 902 | 680,806 | symmetric (reflection) [elimreleff=10,stabilizeonly=1,subsumereleff=60] | 12.46 | `c97802b1ac_n26_nest5.txt` | verified 2^26: depth 13, size 158 |
| 26 | 13 | SAT | 1826 | 902 | 680,806 | symmetric (reflection) [phase=0] | 31.03 | `c97802b1ac_n26_nest5.txt` | verified 2^26: depth 13, size 153 |
| 26 | 13 | SAT | 1826 | 902 | 680,806 | symmetric (reflection) [elimreleff=10,stabilizeonly=1,subsumereleff=60,phase=0] | 34.77 | `c97802b1ac_n26_nest5.txt` | verified 2^26: depth 13, size 151 |
| 26 | 13 | SAT | 1826 | 902 | 680,806 | symmetric (reflection) [seed=2] | 101.06 | `c97802b1ac_n26_nest5.txt` | verified 2^26: depth 13, size 156 |
| 26 | 13 | SAT | 1826 | 902 | 680,806 | symmetric (reflection) [seed=3] | 24.5 | `c97802b1ac_n26_nest5.txt` | verified 2^26: depth 13, size 154 |
| 26 | 13 | SAT | 1826 | 902 | 680,806 | symmetric (reflection) [elimreleff=10,stabilizeonly=1,subsumereleff=60,seed=2] | 106.78 | `c97802b1ac_n26_nest5.txt` | verified 2^26: depth 13, size 156 |
| 26 | 13 | SAT | 1826 | 902 | 680,806 | symmetric (reflection) [elimreleff=10,stabilizeonly=1,subsumereleff=60,seed=3] | 6.75 | `c97802b1ac_n26_nest5.txt` | verified 2^26: depth 13, size 158 |
| 28 | 13 | SAT | 928 | 453 | 273,283 | symmetric (reflection) | 43.94 | `e0ab03615c_wang28_p6.txt` | verified 2^28: depth 13, size 167 |
| 28 | 13 | SAT | 928 | 453 | 273,283 | symmetric (reflection) | 62.39 | `85085e7331_p00_o928.txt` | verified 2^28: depth 13, size 167 |
| 28 | 13 | TIMEOUT | 928 | 901 | 530,721 | --asym | 1800.02 | `85085e7331_p00_o928.txt` | calibration: the symmetric run on this prefix is SAT in 62 s |
| 28 | 13 | SAT | 972 | 475 | 287,966 | symmetric (reflection) | 52.64 | `0b5b673379_p00_o972.txt` | verified 2^28: depth 13, size 165 |
| 28 | 13 | SAT | 998 | 487 | 292,710 | symmetric (reflection) | 156.67 | `d2a5b551b6_p00_o998.txt` | verified 2^28: depth 13, size 165 |
| 28 | 13 | UNSAT | 1043 | 511 | 310,309 | symmetric (reflection) | 191.17 | `d3149a2166_p00_o1043.txt` |  |
| 28 | 13 | UNSAT | 1023 | 501 | 299,113 | symmetric (reflection) | 427.29 | `a09d2d852d_p00_o1023.txt` |  |
| 28 | 13 | SAT | 990 | 483 | 358,649 | --merge-last | 12.98 | `a99934a3dd_n28_k4.txt` | verified 2^28: depth 13, size 169 |
| 28 | 13 | UNSAT | 1068 | 525 | 316,280 | symmetric (reflection) | 321.81 | `d507d360c2_p00_o1068.txt` |  |
| 28 | 13 | SAT | 1575 | 777 | 574,209 | --merge-last | 91.98 | `073e0e7b67_n28_p2.txt` | verified 2^28: depth 13, size 166 |
| 28 | 13 | UNSAT | 1023 | 994 | 580,907 | --sym-layers 4 | 999.32 | `a09d2d852d_p00_o1023.txt` | first 4 suffix layers mirror-tied, last 3 free |
| 28 | 13 | SAT | 2905 | 1442 | 1,191,181 | symmetric (reflection) | 773.83 | `5b09a83692_n28_nest5_o2905.txt` | verified 2^28: depth 13, size 171 |
| 28 | 13 | TIMEOUT | 2905 | 1442 | 1,190,508 | --merge-last --idle 0 | 900.01 | `3b99cd8eaf_n28_empty6.txt` |  |
| 28 | 13 | SAT | 2897 | 1438 | 1,170,857 | --merge-last | 877.66 | `bcfcba7b9f_n28_empty6_c0_0-18.txt` | verified 2^28: depth 13, size 174 |
| 28 | 13 | TIMEOUT | 2905 | 1442 | 2,915,921 | --both | 1500.03 | `5b09a83692_n28_nest5_o2905.txt` |  |
| 28 | 13 | SAT | 2905 | 1442 | 1,191,181 | symmetric (reflection) [elimreleff=10,stabilizeonly=1,subsumereleff=60] | 325.39 | `5b09a83692_n28_nest5_o2905.txt` | verified 2^28: depth 13, size 168 |
| 28 | 13 | SAT | 2310 | 1143 | 886,477 | --merge-last --first-nowithin 0-7,20-27;8-19 [elimreleff=10,stabilizeonly=1,subsumereleff=60] | 271.8 | `29855811c6_n28_pair.txt` | verified 2^28: depth 13, size 166 |
| 28 | 13 | SAT | 2310 | 1143 | 894,210 | --merge-last --first-nowithin 8-19 [elimreleff=10,stabilizeonly=1,subsumereleff=60] | 283.73 | `29855811c6_n28_pair.txt` | verified 2^28: depth 13, size 170 |
| 28 | 13 | UNSAT | 1619 | 798 | 379,971 | symmetric (reflection) [elimreleff=10,stabilizeonly=1,subsumereleff=60] | 142.94 | `4a4d41ffa5_p00_o1619.txt` |  |
| 28 | 13 | UNSAT | 1627 | 804 | 383,755 | symmetric (reflection) [elimreleff=10,stabilizeonly=1,subsumereleff=60] | 178.29 | `72b6995816_p01_o1627.txt` |  |
| 30 | 13 | UNSAT | 1853 | 917 | 634,897 | symmetric (reflection) | 152.49 | `93895428b1_p00_o1853.txt` |  |
| 30 | 13 | UNSAT | 1693 | 837 | 596,247 | symmetric (reflection) | 129.58 | `d4936ac46a_p00_o1693.txt` |  |
| 30 | 13 | UNSAT | 1693 | 837 | 592,835 | symmetric (reflection) | 121.29 | `83e2fd5de8_p01_o1693.txt` |  |
| 30 | 13 | UNSAT | 1779 | 880 | 625,787 | symmetric (reflection) | 122.96 | `31144df223_p00_o1779.txt` |  |
| 30 | 13 | UNSAT | 1779 | 880 | 622,249 | symmetric (reflection) | 128.15 | `19ac97f8e7_p01_o1779.txt` |  |
| 30 | 13 | UNSAT | 1853 | 917 | 634,897 | symmetric (reflection) | 114.5 | `abb08e9d76_p00_o1853.txt` |  |
| 30 | 13 | UNSAT | 1853 | 917 | 636,787 | symmetric (reflection) | 104.73 | `05620d5f61_p01_o1853.txt` |  |
| 30 | 13 | UNSAT | 1870 | 922 | 663,363 | symmetric (reflection) | 125.09 | `e3e83a2579_p00_o1870.txt` |  |
| 30 | 13 | UNSAT | 1870 | 922 | 659,585 | symmetric (reflection) | 116.46 | `1f418f45b3_p01_o1870.txt` |  |
| 30 | 13 | UNSAT | 1888 | 931 | 670,936 | symmetric (reflection) | 156.07 | `32126b5491_p00_o1888.txt` |  |
| 30 | 13 | UNSAT | 1888 | 931 | 673,585 | symmetric (reflection) | 189.92 | `90e2431d19_p01_o1888.txt` |  |
| 30 | 13 | UNSAT | 1915 | 946 | 675,968 | symmetric (reflection) | 163.7 | `e92467ca27_p00_o1915.txt` |  |
| 30 | 13 | UNSAT | 1915 | 946 | 661,729 | symmetric (reflection) | 165.01 | `638a3d539f_p01_o1915.txt` |  |
| 30 | 13 | TIMEOUT | 1853 | 1822 | 1,251,035 | --asym | 4000 | `93895428b1_p00_o1853.txt` | killed after >66 min (pysat timer interrupt did not fire) |
| 30 | 13 | UNSAT | 1825 | 901 | 646,059 | symmetric (reflection) | 178.18 | `6897da8436_p20_o1825.txt` |  |
| 30 | 13 | UNSAT | 1729 | 853 | 601,197 | symmetric (reflection) | 318.34 | `eb476b8aba_p06_o1729.txt` |  |
| 30 | 13 | UNSAT | 1907 | 942 | 678,323 | symmetric (reflection) | 174.64 | `f6f3d14439_p41_o1907.txt` |  |
| 30 | 13 | TIMEOUT | 5810 | 2895 | 3,072,290 | symmetric (reflection) | 3600 | `91af4f642d_n30_d5_r00_o5810.txt` | killed at the 1 h budget (no answer) |
| 30 | 13 | UNSAT | 1699 | 840 | 683,678 | --merge-last | 140.29 | `e21d09954a_n30_o70_k4.txt` |  |
| 30 | 13 | UNSAT | 1935 | 956 | 821,139 | --merge-last | 467.81 | `459534dc51_n30_o70_p3.txt` |  |
| 30 | 13 | UNSAT | 2115 | 1046 | 883,411 | --merge-last | 288.37 | `4ffb1e6510_n30_o66_p3.txt` |  |
| 30 | 13 | TIMEOUT | 2970 | 1475 | 1,353,218 | --merge-last | 4252.55 | `db73b39494_n30_o66_p2.txt` | stopped after 71 min to free the core for 5+8 runs; says nothing |
| 30 | 13 | UNSAT | 3150 | 1565 | 1,413,931 | --merge-last | 6851.46 | `55f6ed1897_n30_o70_p2.txt` |  |
| 30 | 13 | TIMEOUT | 4356 | 2166 | 2,158,753 | --merge-last [elimreleff=10,stabilizeonly=1,subsumereleff=60] | 6318.25 | `50b1c56265_n30_o66_pair.txt` | SAT preset, no answer after 1h45m; stopped when the thread wrapped up |
| 30 | 13 | TIMEOUT | 5478 | 2729 | 2,874,151 | symmetric (reflection) [elimreleff=10,stabilizeonly=1,subsumereleff=60] | 6318.21 | `381706d539_n30_nest5_n14_d5_k1_r00_o66.txt` | SAT preset, no answer after 1h45m; stopped when the thread wrapped up |
| 30 | 13 | TIMEOUT | 5478 | 2729 | 2,874,151 | symmetric (reflection) | 15477 | `381706d539_n30_nest5_n14_d5_k1_r00_o66.txt` | default config, no answer after 4h18m CPU; stopped when the thread wrapped up |
| 30 | 13 | TIMEOUT | 5810 | 2895 | 3,072,290 | symmetric (reflection) | 6298 | `68e0504c42_n30_nest5_n14_d5_k1_r04_o70.txt` | default config, no answer after 1h45m CPU; stopped to restart with the SAT preset (heavy-tailed runtimes, RESULTS 8.9) |
| 30 | 13 | TIMEOUT | 5478 | 2729 | 2,874,151 | symmetric (reflection) | 13007 | `92f57416d1_n30_nest5_k8_k5_o66.txt` | default config, no answer after 3h37m CPU; stopped to give the core to n=32 |
| 30 | 13 | TIMEOUT | 4356 | 2166 | 2,158,753 | --merge-last | 5009 | `50b1c56265_n30_o66_pair.txt` | default config, no answer after 1h23m CPU; stopped to restart with the SAT preset |
| 32 | 13 | UNSAT | 2416 | 1211 | 628,879 | --tau hyper1 | 136.67 | `eef1dde373_p00_o2416.txt` |  |
| 32 | 13 | UNSAT | 2416 | 1209 | 626,374 | --tau hyper0 | 143.4 | `634912f751_p00_o2416.txt` |  |
| 32 | 13 | UNSAT | 2416 | 1209 | 626,374 | --tau hyper2 | 146.44 | `ecea18b9a5_p00_o2416.txt` |  |
| 32 | 13 | UNSAT | 1787 | 883 | 672,253 | symmetric (reflection) | 165.67 | `b2186e0d6e_p00_o1787.txt` |  |
| 32 | 13 | UNSAT | 1789 | 884 | 679,092 | symmetric (reflection) | 166.09 | `06ac47b41d_p02_o1789.txt` |  |
| 32 | 13 | TIMEOUT | 1787 | 1754 | 1,322,652 | --asym | 4000 | `b2186e0d6e_p00_o1787.txt` | killed after >66 min (pysat timer interrupt did not fire) |
| 32 | 13 | UNSAT | 2075 | 1025 | 797,544 | symmetric (reflection) | 197.86 | `9c35bbf765_p35_o2075.txt` |  |
| 32 | 13 | UNSAT | 1823 | 899 | 678,805 | symmetric (reflection) | 531.97 | `b8e5b0b61a_p03_o1823.txt` |  |
| 32 | 13 | UNSAT | 1913 | 944 | 715,393 | symmetric (reflection) | 370.66 | `ffa1f56544_p09_o1913.txt` |  |
| 32 | 13 | TIMEOUT | 7581 | 3811 | 4,095,731 | --tau hyper1 | 7200 | `3e4f62695f_green5.txt` | killed at the 2 h budget (no answer) |
| 32 | 13 | UNSAT | 2025 | 1000 | 908,368 | --merge-last | 396.25 | `433eb78ae2_n32_k4.txt` |  |
| 32 | 13 | TIMEOUT | 3735 | 1855 | 1,849,468 | --merge-last | 3354.04 | `514f6f2b36_n32_p2.txt` | stopped after 56 min to free the core for 5+8 runs; says nothing |
| 32 | 13 | TIMEOUT | 5478 | 2725 | 2,919,563 | --merge-last [elimreleff=10,stabilizeonly=1,subsumereleff=60] | 2311.31 | `54bb718a4e_n32_pair.txt` | SAT preset, no answer after 0h38m; stopped when the thread wrapped up |
| 32 | 14 | SAT | 2416 | 1211 | 753,698 | --tau hyper1 | 2.36 | `eef1dde373_p00_o2416.txt` | verified 2^32: depth 14, size 197 |
