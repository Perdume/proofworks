# Track A: 초최적화 연산 코어, 후보 3개 발굴 보고서 (Phase 0)

- 작성: 2026-12-08, 스레드 "초최적화 커널 후보 발굴"
- 환경: 4 vCPU Intel Xeon 2.1 GHz (AVX2, AVX-512 F/BW/VL/VBMI, GFNI, BMI2), g++ 13.3, Python 3.13, pysat 1.9 (CaDiCaL 1.5.3), z3 5.5
- 프로브 재현: `make -C research/track-a all` (약 3분), `make -C research/track-a exact` (정확 합성, 최대 약 1시간). 모든 로그는 각 `probe_*/*.log`에 원문 그대로 저장

## 요약

| 순위 | 후보 | 난제 타깃 (명성 축) | 도구 (실용 축) | 핵심 실측 | 레드팀 판정 |
|---|---|---|---|---|---|
| 1 | **A2 `medianet`** | 중앙값의 min/max 최소 연산 수 = MAJ_n의 단조 회로 복잡도 정확값 (n=7, 9), 그리고 5x5 중앙값 커널의 실제 연산 수(live min/max 146) 경신 | 무의존성 Rust SIMD 메디안 필터 (3x3, 5x5, 7x7, u8/u16/f32) | 25입력 전수 검증 14 ms, MAJ_5 정확값 10을 SAT로 증명 (UNSAT 22.7초), 5x5 네트워크 필터 396 Mpix/s = 히스토그램 방식의 9.0배 | **통과** (4기준 중 3 O, 1 △) |
| 2 | **A1 `sortnet`** | 정렬 네트워크 깊이 상한: n=29~32에서 14 → 13, n=18에서 11 → 10 | 무의존성 Rust SIMD 소형 정렬 커널 (8~32 키), 퀵소트 베이스 케이스와 top-k | n=32 전 2^32 입력 0.63초 검증, n=16 깊이 9 SAT 1.4초와 깊이 8 UNSAT 0.9초, n=32 상태 7581 → 2552 축소, 배치 네트워크가 std::sort의 7.3배 | **조건부 통과** (명성 O, 탐색 가능성 △, 도구 직결성 △) |
| 3 | A3 `xorslp` | GF(2) 선형 사상 최소 XOR 수(SLP), RS(10,4) 비트행렬 | 무의존성 XOR 기반 소거 코드 | Paar 휴리스틱 1234 → 509 XOR (41.2%), XOR 스케줄 7.5 GB/s 대 GFNI 48.2 GB/s | **탈락 권고** (기존 Rust 구현이 이미 같은 일을 하고, GFNI가 6.4배 빠름) |

추천: A2를 Track A 대표로 올리고, A1은 예비 후보로 둔다. A2는 난제 결과가 OpenCV가 이미 쓰는 바로 그 커널의 연산 수로 직결되는 유일한 후보다.

---

## A2. `medianet`: min/max 최소 연산 중앙값 커널 (1순위)

### 1. 한 줄 정의와 난제-도구 결합 구조
중앙값을 계산하는 min/max 직선 프로그램의 최소 연산 수를 SAT로 정확히 구하고(작은 n), 큰 n(25, 49)은 검증 가능한 탐색으로 실제 SIMD 연산 수를 줄여, 그 결과를 그대로 SIMD 메디안 필터 커널로 내보낸다.

결합의 핵심 사실 두 가지 (프로브에서 사용하고 검증함):
- **0-1 원리의 회로판**: min/max 회로는 단조 사상과 교환하므로, 모든 실수 입력에서 중앙값을 내는 것과 같은 회로의 AND/OR판이 0-1 입력에서 다수결 함수 MAJ_n을 계산하는 것이 동치다. 따라서 "중앙값의 최소 min/max 연산 수" = "MAJ_n의 단조 회로 크기(팬인 2, 팬아웃 자유)"라는 고전 회로 복잡도 질문이 된다.
- **가중치 슬라이스 원리**: 단조 회로이므로 무게 ⌊n/2⌋와 ⌈n/2⌉인 0-1 입력만 검사하면 충분하다. n=25에서 2^25 = 33.5M개가 C(25,12)+C(25,13) = 10.4M개로, n=9 SAT 행이 512개에서 252개로 줄어든다.
- 비교기 네트워크(CE) 수 대신 **실제 SIMD 비용 = 죽은 절반을 지운 뒤 남는 min/max 수**를 최적화 목표로 삼는다. OpenCV 4.x 소스 주석이 이 지표를 그대로 쓴다 ("85 compare-exchanges, 146 min/max once unused halves are dropped").

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- CE 개수 기록은 붐빈다. [Dobbelaere 중앙값 네트워크 표](https://bertdobbelaere.github.io/median_networks.html)는 n=3~64를 SorterHunter, mizopl(CUDA parallel tempering), sortforge 등이 2026년 11월까지 갱신 중이다. 이 판에서 CE 하나 줄이기 경쟁은 하지 않는다.
- 빈틈 1, **지표가 다르다**: 표는 CE 수와 깊이만 최적화한다. 같은 CE 수라도 죽은 절반 수가 다르고, CE 쌍 구조를 버린 일반 min/max 프로그램(팬아웃 자유)은 더 작을 수 있다. 이 지표로 정리된 공개 표는 찾지 못했다 (검색 범위: Dobbelaere 표, arXiv 2502.18174 근사 메디안, arXiv 2507.19926 GPU 메디안, SEA 2025 선택 하한).
- 빈틈 2, **최적성 증명 부재**: 표에서 최적이 표시된 중앙값 네트워크는 자명한 n=3 외에 n=9(Smith 1996, CE 기준)뿐이다. min/max 연산 기준 정확값은 공개 결과를 찾지 못했다 (MAJ 관련 최신 결과 arXiv 2601.04072는 깊이 3 회로만 다룸). n=3, 5는 이번 프로브에서 직접 증명했다.
- 빈틈 3, **도구**: Rust 생태계의 메디안 필터는 [imageproc](https://github.com/image-rs/imageproc/blob/master/src/filter/median.rs)이 히스토그램 방식(픽셀당 O(r))이고, crates.io에 SIMD 네트워크 기반 메디안 크레이트는 사실상 없다 (`median-filter` 다운로드 3회).

| 기준 | 판정 | 근거 |
|---|---|---|
| (1) 유명 OSS·논문이 한계까지 풀었나 | O (지표 전환 시) | CE 기록은 포화 상태지만 live min/max 지표와 min/max 정확값은 공개 표가 없다 |
| (2) 6일 루프로 결실 가능한가 | △ | MAJ_5 정확값은 23초에 증명됐다. MAJ_7은 단순 인코딩으로 15분 안에 20게이트 해조차 못 찾았다(아래 실측). 인코딩 개선 없이는 n=7이 벽이다. 반면 n=9/25 live 연산 감소는 0-1 검증이 14 ms라 국소 탐색으로 매 시간 수십만 후보를 볼 수 있다 |
| (3) 난제 결과가 도구 경쟁력으로 직결되나 | O | 픽셀별 SIMD 필터의 비용이 정확히 live min/max 수다. 146에서 1을 줄이면 5x5 필터가 0.7% 빨라지고, OpenCV가 같은 네트워크를 이미 쓰고 있어 채택 경로도 있다 |
| (4) AI 없이 5년 이상 쓰일 수요층 | O | 영상 잡음 제거, 의료·위성 영상, 센서 이상치 제거, 강건 통계. Rust 쪽 SIMD 구현 공백 |

### 3. Micro-PoC 실측 (`probe_2_medianet/`)
`verify_median.cpp` (42줄, 비트슬라이스 0-1 검증기와 live 연산 계산기):
```
median9 (Paeth/Devillard, 19 CE): CE=19 minmax_naive=38 minmax_live=30 | 2^9 inputs in 0.0000s -> CORRECT | single-CE deletions caught: 19/19
median25 (OpenCV 4.x / Dobbelaere, 85 CE): CE=85 minmax_naive=170 minmax_live=146 | 2^25 inputs in 0.0144s -> CORRECT | single-CE deletions caught: 85/85
```
`exact_minmax.py` (51줄, MAJ_n 정확 합성 SAT. 첫 게이트 고정과 인접 게이트 정렬로 대칭 깨기, 인스턴스당 900초 상한):
```
MAJ_3: best CE network verified, live min/max ops = 4
  gates= 4 vars=     92 clauses=     908 -> SAT in 0.02s
  gates= 3 vars=     56 clauses=     454 -> UNSAT in 0.00s
MAJ_5: best CE network verified, live min/max ops = 10
  gates=10 vars=   1090 clauses=   47527 -> SAT in 63.82s
  gates= 9 vars=    888 clauses=   35853 -> UNSAT in 22.70s
MAJ_7: best CE network verified, live min/max ops = 20
  gates=20 vars=   7180 clauses= 1173323 -> TIMEOUT in 900.10s
MAJ_9: best CE network verified=True, live min/max ops = 30
```
`bench_median5.cpp` (34줄, 4096x4096 u8 5x5 메디안, 1코어, 결과 교차검증):
```
5x5 median u8 4096x4096: network(146 live min/max, 64 lanes) 42.3 ms = 396 Mpix/s | Huang histogram 381.1 ms = 44 Mpix/s | speedup 9.0x | mismatches=0
```
해석과 병목:
- 검증은 병목이 아니다. 25입력 전수 검증 14 ms, 슬라이스 원리를 쓰면 약 3배 더 빠르다. 49입력(7x7)은 2^49라 전수가 불가능하므로, 열 정렬 후 상태(열당 8가지, 8^7 = 2.1M)만 검사하는 구조적 검증기가 필요하다.
- MAJ_5에서 SAT 정확값 10은 최선 CE 네트워크의 live 연산 수 10과 같다. 즉 n=5까지는 CE 네트워크가 이미 최적이다. 경신 가능성이 있는 곳은 n=7 이상이다.
- 병목은 정확 합성의 확장성이다. 게이트 10개에서 SAT 64초였고, MAJ_7은 이미 알려진 크기(20게이트)의 해조차 900초 안에 찾지 못했다 (변수 7,180, 절 117만). 위상(topology) 고정 인코딩, 큐브 앤 컨커 병렬화, 알려진 회로에서 출발하는 창(window) 재합성이 6일 루프의 주 작업이다.
- 필터 처리량은 연산 수에 선형이다 (u8 64레인, 픽셀당 146 연산 / 64 = 2.3 연산).

### 4. 6일 자율 루프 판정 게이트 (`make verify`)
1. `crates/medianet/kernels/*.mm`(min/max 프로그램 텍스트)의 모든 커널이 슬라이스 0-1 검증을 통과 (n ≤ 25 전수, n=49는 열 정렬 상태 검증). 실패 시 반례 입력을 출력하고 종료 코드 1.
2. 검증기가 다시 센 live 연산 수가 파일 헤더 값과 같아야 하고, 기준선(n=9: 30, n=25: 146)보다 작을 때만 "기록" 태그를 붙인다.
3. 최적성 주장은 `gates = g`에서 SAT 해(검증기 통과)와 `g-1`에서 UNSAT의 DRAT/LRAT 인증서가 함께 있어야 하며, `drat-trim`(소스 빌드)이 VERIFIED를 내야 통과.
4. 필터 차분 테스트: 무작위 영상과 경계 포함 1,000장에서 정렬 기반 레퍼런스와 바이트 단위 일치.
5. 성능 회귀 게이트: 5x5 u8 처리량이 이 머신 기준 396 Mpix/s 이상, 그리고 live 연산 감소분에 비례한 향상 확인.

### 5. 토큰 집중 반복 루프
- 루프 A (정확값 전선): MAJ_7 → MAJ_9. 인코딩 변형(위상 패밀리 고정, 슬라이스 행, 대칭 깨기 강화, 큐브 앤 컨커 4코어)을 바꿔 가며 SAT/UNSAT 시간을 기록하고, 매 반복의 결과를 표로 누적한다.
- 루프 B (실전 커널 연산 수): n=9, 25, 49의 최선 네트워크에서 출발해 8~12연산짜리 부분 DAG 창을 잘라 그 창의 care set 아래 최소 동치 회로를 SAT로 재합성하고, 바꿔 넣은 뒤 0-1 검증(ms 단위)으로 확인한다. 감소가 나면 커널 파일을 갱신하고 커밋한다.
- 루프 C (필터 수준 공유): 열 단위 정렬을 이웃 픽셀과 공유하는 방식(OpenCV 행 처리, [Sugy 2025](https://arxiv.org/abs/2507.19926)의 forgetful selection)에서 "정렬된 5개 열(0-1 상태 6^5 = 7,776개)에서 중앙값 선택"의 최소 연산을 루프 A·B 기법으로 줄인다. 픽셀당 연산 수가 지표다.

---

## A1. `sortnet`: 정렬 네트워크 깊이 기록과 SIMD 소형 정렬 (2순위)

### 1. 한 줄 정의와 난제-도구 결합 구조
반사 대칭 접두부 + 탐욕 6번째 층 + SAT로 n=29~32 채널의 깊이 13 정렬 네트워크(현재 상한 14) 또는 n=18 깊이 10(현재 상한 11, 하한 10)을 찾고, 같은 생성·검증 파이프라인으로 SIMD 레지스터 내 정렬 커널(8~32 키)을 만들어 Rust 크레이트로 낸다.

### 2. 레드팀 통과 근거
- [Dobbelaere 표](https://bertdobbelaere.github.io/sorting_networks.html) (2026-12-08 확인): 깊이 상한 n=18~20은 11, n=21~24는 12, n=25~28은 13, **n=29~32는 14**, 하한은 n ≥ 17에서 모두 10.
- [Wang 2025 (arXiv 2511.04107)](https://arxiv.org/abs/2511.04107)가 반사 대칭 16+12 접두부와 MiniSat으로 n=28을 14에서 13으로 줄였다. Mac mini M2에서 20분 미만이었다. 논문은 n=29~32를 다루지 않았고, n=18은 시도했으나 실패했다고 적었다. 같은 기법의 확장 여지가 공개적으로 남아 있다.
- 크기(CE 수) 기록은 SorterHunter가 계속 갱신 중이라 피한다. 크기 하한은 2026-11-20에 Van Voorhis(1972) 증명 오류로 n ≥ 13의 강화 하한이 철회되는 등 불안정하지만, 하한 증명은 6일 규모가 아니다.
- 도구 쪽: Rust에는 C++ vqsort 바인딩(`vqsort-rs`)과 소규모 크레이트(`tpt-simd-sort`, `turbosort`, 다운로드 수백 회)만 있다.

| 기준 | 판정 | 근거 |
|---|---|---|
| (1) 이미 한계까지 풀렸나 | O | n=29~32 깊이는 병합 구성의 14에서 멈춰 있고 최신 기법이 적용되지 않았다 |
| (2) 6일 루프로 결실 가능한가 | △ | 실측상 n=32 SAT 인스턴스는 대칭 없이 약 5,400만 절이다. C++ 인코더, 반사 대칭, 외부 kissat/cadical 빌드가 필요하다. 해가 존재한다는 보장이 없다 (n=18은 Wang도 실패) |
| (3) 결과가 도구 경쟁력으로 직결되나 | △ | 층 하나(14 → 13, 약 7%)가 SIMD 층 수를 줄이지만, 기록 네트워크는 불규칙해 셔플 비용이 늘 수 있다. 도구는 기록 없이도 만들 수 있다 |
| (4) 5년 이상 수요 | O | 퀵소트 베이스 케이스, top-k, DB 커널, 중앙값/백분위 |

### 3. Micro-PoC 실측 (`probe_1_sortnet/`)
`verify32.cpp` (43줄, AVX-512 비트슬라이스, 4스레드, 2^32 입력 전수):
```
comparators=191
inputs=2^32 time=0.632s rate=6.80e+09 inputs/s  failing_blocks=0 first_block=-1 -> SORTS ALL INPUTS
comparators=190
inputs=2^32 time=0.669s rate=6.42e+09 inputs/s  failing_blocks=262144 first_block=557184 -> NOT SORTING
```
`sat_depth.py` (57줄, Green 접두부 뒤 남은 층 SAT 탐색, 해는 디코딩해 재검증):
```
n=8 prefix=Green3 unsorted_after_prefix=11 total_depth=6 vars=580 clauses=6656 -> SAT in 0.00s
n=8 prefix=Green3 unsorted_after_prefix=11 total_depth=5 vars=416 clauses=4496 -> UNSAT in 0.00s
n=16 prefix=Green4 unsorted_after_prefix=151 total_depth=9 vars=16216 clauses=575872 -> SAT in 1.48s
n=16 prefix=Green4 unsorted_after_prefix=151 total_depth=8 vars=13456 clauses=461664 -> UNSAT in 0.92s
n=32 Green5 estimate: vectors=7548 layers=8 vars~1,936,256 clauses~183,567,360
```
`prefix_greedy.py` (28줄, n=32 상태 공간 축소):
```
Green5 prefix: 7581 distinct outputs (7548 unsorted), built in 0.01s
greedy layer 6: 14 comparators [(3, 5), (11, 13), (10, 12), (19, 21), (18, 20), (26, 28), (7, 14), (9, 17), (6, 24), (22, 25), (2, 4), (27, 29), (8, 16), (23, 30)]
after layer 6: 2552 distinct outputs (2519 unsorted) in 1.8s
SAT instance for layers 7..13 (7 layers): vars~567,728 clauses~53,604,320
```
`bench_sort32.cpp` (31줄, 32키 배치 정렬 기준선):
```
2^20 arrays x 32 u32: Batcher network (191 CE, depth 15) 83.6 ms = 79.8 ns/array | std::sort 613.1 ms = 584.7 ns/array | 7.3x | mismatches=0
```
해석과 병목:
- 검증은 수 초 조건을 넉넉히 만족한다 (n=32 전수 0.63초, 비교기 하나 삭제 시 즉시 반례).
- n=16에서 Green 접두부 + SAT로 깊이 9 해를 1.5초에 찾고 깊이 8 불가능(이 접두부 조건부)을 0.9초에 증명해 파이프라인이 작동함을 확인했다.
- 병목은 n=32 인스턴스 크기다. Green5 + 탐욕 층으로 7,548 → 2,519 벡터까지 줄었지만 여전히 5,400만 절이다. 반사 대칭(변수와 벡터 약 절반), 더 나은 6층 목적함수, 벡터 수 수백 개 수준까지의 축소가 6일 루프의 주 작업이다.

### 4. 6일 자율 루프 판정 게이트 (`make verify`)
1. `crates/sortnet/networks/n<N>_d<D>.txt`의 모든 네트워크가 Rust 이식 비트슬라이스 검증기로 2^N 전수 통과 (N ≤ 32에서 각 1초 이내).
2. "기록" 태그는 D가 스냅샷 상한보다 작을 때만: n=18~20은 11, n=21~24는 12, n=25~28은 13, n=29~32는 14.
3. 커널 차분 테스트: 모든 0-1 패턴(n ≤ 16)과 무작위 10^7 배열에서 `slice::sort_unstable`과 일치, `u32/i32/f32(전순서)/u64`.
4. 성능 게이트: 32키 정렬이 이 머신에서 `sort_unstable` 대비 기준선 이상 (배치 네트워크 7.3배를 상한 참고치로 기록).

### 5. 토큰 집중 반복 루프
접두부 가설 생성(반사 대칭 16+16, Green5, Van Voorhis 계열) → 6층 목적함수 변형(출력 집합 크기, 정렬 쌍 수, 빔 탐색) → C++ DIMACS 인코더 → kissat/cadical 4코어 병렬 → 해 디코딩과 전수 검증 → 결과(SAT/UNSAT/시간초과)와 벡터 수를 로그 표에 누적. 매 반복은 "어떤 접두부가 벡터 수를 얼마나 줄였는가"라는 측정 가능한 신호를 남긴다.

---

## A3. `xorslp`: XOR 최소화 소거 코드 (탈락 권고)

### 1. 한 줄 정의
RS(10,4) Cauchy 비트행렬(32x80, GF(2^8), 다항식 0x11d)의 XOR 직선 프로그램을 최소화해 XOR만 쓰는 이식형 소거 코드 라이브러리를 만든다.

### 2. 레드팀 결과
- [Uezato, SC'21 (arXiv 2108.02692)](https://arxiv.org/abs/2108.02692)가 이미 Rust(`xorslp_ec`)로 RePair/XorRePair XOR 축소, XOR 융합, 캐시 스케줄링을 구현했다. RS(10,4)에서 XOR 755 → 385, ISA-L 2.30 대비 8.92 대 6.79 GB/s. 그 전에 [Zhou & Tian, FAST'19](https://www.usenix.org/conference/fast19/presentation/zhou)도 같은 방향이다.
- 휴리스틱이 이미 포화다. 우리 Paar 구현도 41.2%로 그들의 40.8%에 근접했다.
- 결정적으로 AVX-512 GFNI가 있는 CPU에서는 상수 곱이 명령 하나라 XOR 수 감소가 의미를 잃는다.

| 기준 | 판정 | 근거 |
|---|---|---|
| (1) 이미 풀렸나 | X | 같은 아이디어의 Rust 구현과 논문이 있다 |
| (2) 6일 결실 | X | 32x80 행렬의 정확 SLP는 불가능하고, 휴리스틱 여지가 1~2%p 수준이다 |
| (3) 도구 직결성 | X | 실측 GFNI 48.2 GB/s 대 XOR 스케줄 7.5 GB/s (6.4배) |
| (4) 수요 | △ | 스토리지 수요는 크지만 ISA-L, `reed-solomon-simd`가 이미 담당 |

### 3. Micro-PoC 실측 (`probe_3_xorslp/`)
`paar.py` (48줄):
```
RS(10,4) Cauchy bitmatrix 32x80: ones=1266 naive_xors=1234 paar_xors=524 (42.5% of naive) in 0.22s
randomized Paar: 245 restarts in 60s (4.1/s) -> best 509 xors (41.2% of naive)
schedule check passed
```
`bench.cpp` (39줄, 1코어, 80 KiB 스트라이프, GFNI 결과는 스칼라 GF 곱과 대조):
```
RS(10,4) stripe=80 KiB x 20000 reps | XOR schedule (509 xors): 7.53 GB/s | GFNI affine (40 mul): 48.23 GB/s | gfni_check=OK
```
주의: XOR 경로는 융합과 스케줄링이 없는 단순 구현이라 Uezato의 최적화판보다 느리다. 그래도 GFNI와의 격차(6.4배)는 최적화로 메울 수 있는 범위를 넘는다. GFNI가 없는 ARM/WASM에서는 XOR 방식이 의미가 있지만 그 시장은 NEON 테이블 조회 구현이 이미 차지하고 있다.

### 4~5. 게이트와 루프
탈락 권고이므로 생략한다. 만약 부활시킨다면 게이트는 "스케줄을 전개한 GF(2) 행렬이 원 행렬과 같은지"의 즉시 검사다.

---

## 부록: 파일 목록
- `probe_1_sortnet/`: `verify32.cpp`, `sat_depth.py`, `prefix_greedy.py`, `bench_sort32.cpp`와 각 `.log`
- `probe_2_medianet/`: `verify_median.cpp`, `exact_minmax.py`, `bench_median5.cpp`와 각 `.log`
- `probe_3_xorslp/`: `paar.py`, `bench.cpp`, `schedule.txt`와 각 `.log`
- `Makefile`: `make all`은 빠른 프로브 전부(약 3분), `make exact`는 MAJ_n 정확 합성(최대 약 1시간)
