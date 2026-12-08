# sortnet 실행 로그 표

`results/runs.jsonl`(원본 로그)에서 `table.py`로 만든 표다. 각 행의 접두부 파일은 `prefixes/`에 있고, 다음 명령으로 다시 돌릴 수 있다.

```sh
python3 research/sortnet/solve.py research/sortnet/results/prefixes/<prefix file> <suffix depth> [--enc-flags=" <suffix encoding>"]
```

- total depth = 접두부 깊이 + SAT로 찾는 층 수 (6+7 또는 5+8). 8층 행은 5층 접두부 뒤 6층부터 SAT가 정한다.
- suffix encoding: `symmetric (reflection)`은 반사 `c -> n-1-c`에 대칭인 완성, `--tau hyperK`는 초입방체 대합 K를 거울로 쓰는 대칭 완성, `--asym`은 대칭 제약 없음.
- UNSAT은 "이 접두부와 이 인코딩(끝 두 층 제약 포함) 아래 해당 깊이의 완성이 없다"는 조건부 결과다. TIMEOUT은 아무것도 말하지 않는다.
- 4 vCPU Xeon 2.3GHz, CaDiCaL 1.9.5 (pysat), 여러 실행이 동시에 돌았으므로 시간은 대략값이다.

| n | total depth | result | prefix outputs | vectors encoded | clauses | suffix encoding | solve s | prefix file | note |
|---|---|---|---|---|---|---|---|---|---|
| 28 | 13 | SAT | 928 | 453 | 273,283 | symmetric (reflection) | 43.94 | `e0ab03615c_wang28_p6.txt` | verified 2^28: depth 13, size 167 |
| 28 | 13 | SAT | 928 | 453 | 273,283 | symmetric (reflection) | 62.39 | `85085e7331_p00_o928.txt` | verified 2^28: depth 13, size 167 |
| 28 | 13 | TIMEOUT | 928 | 901 | 530,721 | --asym | 1800.02 | `85085e7331_p00_o928.txt` | calibration: the symmetric run on this prefix is SAT in 62 s |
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
| 32 | 14 | SAT | 2416 | 1211 | 753,698 | --tau hyper1 | 2.36 | `eef1dde373_p00_o2416.txt` | verified 2^32: depth 14, size 197 |
