# Phase 0 레드팀 독립 감사 로그 (취합 스레드)

- 일시: 2026-12-08 15:25~15:50 UTC
- 환경: 4 vCPU Intel Xeon 2.30GHz (AVX2, AVX-512, BMI2), g++ 13.3, go (`/usr/local/go`), rustc 1.97, node 22.23.5, GNU tar (`/usr/local/bin/tar`)
- 목적: 트랙 A~D 보고서(PR #1~#4)의 핵심 주장을 트랙 스레드와 독립적으로 다시 확인하고, 보고서가 놓친 경쟁 구현을 찾는다.
- 방법: 각 트랙 브랜치를 `/tmp/rt/wt-<x>` 워크트리로 받아 프로브를 직접 다시 빌드·실행했다. 트랙 로그 파일은 덮어쓰지 않았다. 아래 출력은 원문 그대로다.

## 1. 재현 실행

### 1.1 Track A: 정렬 네트워크 검증기와 배치 정렬 (A1 sortnet)
```
$ g++ -O3 -march=native -w -fopenmp probe_1_sortnet/verify32.cpp && ./verify32 && ./verify32 100
comparators=191
inputs=2^32 time=0.705s rate=6.10e+09 inputs/s  failing_blocks=0 first_block=-1 -> SORTS ALL INPUTS
comparators=190
inputs=2^32 time=0.665s rate=6.46e+09 inputs/s  failing_blocks=262144 first_block=557184 -> NOT SORTING
$ ./bench_sort32
2^20 arrays x 32 u32: Batcher network (191 CE, depth 15) 88.6 ms = 84.5 ns/array | std::sort 560.8 ms = 534.8 ns/array | 6.3x | mismatches=0
```
판정: 재현됨. 배치 정렬 배율은 트랙 보고 7.3배, 재실행 6.3배 (실행 간 변동).

### 1.2 Track A: 메디안 네트워크 검증기와 5x5 필터 (A2 medianet)
```
$ ./verify_median
median9 (Paeth/Devillard, 19 CE): CE=19 minmax_naive=38 minmax_live=30 | 2^9 inputs in 0.0000s -> CORRECT | single-CE deletions caught: 19/19
median25 (OpenCV 4.x / Dobbelaere, 85 CE): CE=85 minmax_naive=170 minmax_live=146 | 2^25 inputs in 0.0114s -> CORRECT | single-CE deletions caught: 85/85
$ ./bench_median5
5x5 median u8 4096x4096: network(146 live min/max, 64 lanes) 38.5 ms = 435 Mpix/s | Huang histogram 463.4 ms = 36 Mpix/s | speedup 12.0x | mismatches=0
```
OpenCV 소스 주석 확인 (`modules/imgproc/src/median_blur.simd.hpp`, 4.x 브랜치):
```
715:            // median of 25: 85 compare-exchanges, 146 min/max once unused halves are dropped (B. Dobbelaere's
```
판정: 재현됨. 트랙 보고 9.0배, 재실행 12.0배.

### 1.3 Track B: tar 5-오라클 차분 퍼저 (B1 tarsync)
오라클을 새로 빌드했다: Go `archive/tar` (go build), tar-rs 0.4.46 (cargo build), node-tar 8.1.5 (npm), CPython 3.13.18 tarfile, GNU tar.
```
$ NODE_PATH=/tmp/rt/nodetar/node_modules python3 probe_tar.py 600
throughput archives/s: {'python': 15179, 'gnu': 370, 'go': 47171, 'rust': 104796, 'node': 7469}
archives=600 desync=211 (35.2%) distinct (shape, split) classes=24
   32  csum signed=True             node | python+gnu+go
   24  pax-then-gnuL                gnu+go+rust | python
   16  pax-size ps=False hs=False   node | python
   12  pax-size ps=False hs=True    node | python
   10  type1-nonzero-size           python | rust
   10  type3-nonzero-size           python | rust
   10  type6-nonzero-size           python | rust
    9  pax-then-gnuL                gnu+rust | python
    9  type2-nonzero-size           python+gnu+go | rust
    9  type5-nonzero-size           python+gnu+go+node | rust
    ...
```
판정: 재현됨 (트랙 3000개 33.3%, 재실행 600개 35.2%, 클래스 수 24로 같음).
관찰: `pax-then-gnuL` 클래스에서 따로 노는 쪽은 CPython tarfile이다 (GNU, Go, tar-rs가 한편). CVE-2026-53655(node-tar)와 같은 모양의 분기가 CPython에서 보이는지는 구현 단계에서 최소화 후 확인해야 하며, 지금은 "발견"으로 주장하지 않는다.

### 1.4 Track D: 커버링 어레이 SA (D1 covarr)
```
$ T0=1.5 COOL=0.9995 ./ca_sa 15 2 13 3 30 5
CA(N=15;t=2,k=13,v=3) FOUND moves=8367716 time=2.92s rate=2863085 moves/s verify_missing=0
  completed_size=15 (SA rows 15 + patch rows 0)
$ T0=1.5 COOL=0.9995 ./ca_sa 16 2 20 3 30 5
CA(N=16;t=2,k=20,v=3) FOUND moves=12161983 time=8.88s rate=1370134 moves/s verify_missing=0
  completed_size=16 (SA rows 16 + patch rows 0)
```
판정: 재현됨 (트랙 보고 CA(15;2,13,3) 3.9초, 재실행 2.92초).

## 2. 출처 교차 확인

| 주장 | 확인 결과 |
|---|---|
| CVE-2026-53655 (node-tar, PAX override가 중간 GNU long-name 헤더에 적용) | osv.dev 실재: "node-tar applies PAX size override to intermediary GNU long-name/long-link headers, causing tar parser interpretation differential (file smuggling)" |
| CVE-2025-62518 (astral-tokio-tar) | osv.dev 실재: "astral-tokio-tar Vulnerable to PAX Header Desynchronization" |
| (보고서에 없던 추가 근거) | CVE-2026-32766 (2026-03-20, astral-tokio-tar "insufficiently validates PAX extensions"), CVE-2026-33055 (2026-03-20, tar-rs "incorrectly ignores PAX size headers if header size is nonzero"). 2026년에만 tar 해석 차이 CVE가 3건 이상 |
| arXiv 2511.04107 | 실재: Chengu Wang, "Depth-13 Sorting Networks for 28 Channels" (2025-11-06) |
| Dobbelaere 정렬 네트워크 표 깊이 상한 | 페이지 갱신 2026-11-20. n=29 (166 CE, 깊이 14), n=30 깊이 14 (Batcher odd-even merge), 하한 10…14. n=27, 28은 Wang25로 13 |
| arXiv 2510.17596 | 실재: "Determining Covering Array Numbers via Balanced Covering Arrays" |
| Colbourn 커버링 어레이 표 비공개 | 확인: `302 → asu.cloudflareaccess.com/cdn-cgi/access/login/...` |
| MAJ_n 정확값 선행 연구 | Testa et al., IEEE TC 2018 "Mapping Monotone Boolean Functions into Majority": MAJ-3 게이트 기준 M(5), M(7)=7은 알려져 있고 M(9)는 미해결. 이것은 MAJ-3 기저이고, medianet이 다루는 AND/OR(min/max) 기저의 정확값은 찾지 못함. MAJ-3 하나는 min/max 4개라 7×4=28 > CE 네트워크 live 20이므로 직접 결과가 되지 않음 |

## 3. 보고서가 놓친 경쟁 구현 (crates.io API, 2026-12-08)

### 3.1 dec754(Track C 1순위)를 탈락시키는 근거: `ferrodec`
```
ferrodec 1.15.0 (created 2026-05-05, 26 versions, repo github.com/ixmatus/ferrodec)
 desc: no_std IEEE 754-2019 Decimal128 for embedded use, with Kani-verified properties
 normal deps: ferrodec-ieee (+ optional num-traits, serde)
KNOWN_ISSUES.md (1.10.1 기준): decTest dq* 8,721건 중 pass 8,622 / fail 0 / skip 99
 (skip 99건은 전부 IEEE가 아닌 GDA 반올림 모드 half_down, 05up)
README: "50 Kani harnesses + ≈ 8 700 conformance vectors", BID128, DPD 변환, 5개 IEEE 반올림 모드
ferrodec-decimal64 1.3.0 (created 2026-05-10): "712 of 14,428 IBM decTest cases pass" (v1.0 기준),
 KNOWN_ISSUES에 ddAdd/ddMultiply 실패, ddFMA 패닉 기재 → decimal64는 미완이지만 같은 저자가 진행 중
```
결론: dec754가 내세운 "순수 Rust, no_std, dectest 통과, 형식 검증" 조합은 decimal128에서 이미 ferrodec가 차지했다. 남는 빈틈은 decimal64 하나이고, 그것도 같은 저자가 메우는 중이다. 기준 (1)에서 탈락. decmathlib-rs FMA 패닉(461/1,371건) 발견 자체는 유효하지만, 최근 90일 다운로드 16회인 크레이트라 명성 축이 약하다.

### 3.2 나머지 후보의 경쟁 구현 확인
| 후보 | 검색어 | 찾은 것 | 판정 |
|---|---|---|---|
| tarsync | "tar validate", "tar parser strict", "tar desync" | `stardex` 0.1.3 (tar crate 위의 해시 도구), `exarch-core` 0.13.0 (경로 탈출·압축 폭탄 검사, tar·zip crate 의존, 의존성 25개 이상) | 해석 차이 거부형 검증기는 없음. 빈틈 유지 |
| medianet | "median filter", "median simd" | `rankwise` 0.0.1 (2026-11-23, ndarray+rayon 의존, 18회), `median-filter` (3회), `median` (O(n) 이동 메디안) | 네트워크 기반 무의존 SIMD 2D 메디안 필터는 없음. 빈틈 유지 |
| covarr | "pairwise testing", "covering array", "combinatorial testing" | `lattice-engine` (211회), `pict-engine` (34회) | 트랙 D 보고와 같음. 빈틈 유지 |
| sortnet | (트랙 A 조사 인용) | `vqsort-rs` (C++ 바인딩), 소규모 크레이트 | 빈틈 유지, 단 도구 직결성은 약함 |
