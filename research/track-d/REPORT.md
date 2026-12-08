# Track D 보고서: 유한 조합론·알고리즘 난제 + 생성기/검증기

작성 2026-12-08, Phase 0 Track D 발굴 스레드. 모든 수치는 이 저장소의 프로브를 이 컨테이너(4 vCPU Intel Xeon 2.1 GHz, 15 GB)에서 직접 실행한 결과다. 재현: `research/track-d/run_probes.sh` (g++, python3, `pip install allpairspy` 필요, 약 6분).

## 결론 먼저

| 순위 | 후보 | 명성 축 | 실용 축 | 레드팀 (1)(2)(3)(4) | 판정 |
| --- | --- | --- | --- | --- | --- |
| D1 | 커버링 어레이 CAN(t,k,v) 상한 탐색 + 무의존성 t-wise 테스트 생성기 | 커버링 어레이 수 상한·정확값, 검증기 수 초 | PICT/ACTS 대체 Rust/WASM 생성기 | △ ○ ○ ○ | **통과, Track D 대표로 추천** |
| D3 | 암호 지수(필드·스칼라 역원, 제곱근) 최단 덧셈 사슬 + 코드 생성기 | 공개 최단 사슬 갱신 | Rust ff 계열 역원·sqrt 코드 생성 | ✕ △ ✕ △ | 탈락 (예비) |
| D2 | 행렬곱 텐서 랭크 상한 (flip graph) + 검증된 쌍선형 알고리즘 카탈로그 | 매우 높음 (AlphaTensor 계열) | 약함 | ✕ ✕ △ △ | 탈락 |

기호: ○ 통과, △ 조건부, ✕ 실패. 기준 (1) 유명 OSS·논문이 이미 한계까지 해결했나 (2) 6일 자율 루프로 결실 가능한가 (3) 난제 결과가 도구 경쟁력으로 직결되나 (4) AI 없이 5년 이상 쓰일 수요층이 있나.

핵심 근거 한 줄씩:
- D1: 36줄 SA 프로브가 60초 안에 NIST IPOG-F, AETG 그리디, allpairspy보다 **9~27% 작은** 배열을 만들었고 CA(15;2,13,3)는 알려진 최적값 15에 3.9초 만에 도달했다. Rust 생태계의 t-wise 생성기는 최대 다운로드 211회로 사실상 공백이고, 기준 리더보드였던 Colbourn 표는 2025년부터 비공개 상태다.
- D2: 3x3은 0.03초 만에 랭크 23에 도달하지만 4x4는 53에서 멈추고(F2 기록 47), 5x5는 표준 알고리즘 출발로 60초 동안 한 번도 줄지 않았다. 2026년에만 16x16x16 이하 207개 형식이 대규모 계산으로 갱신되어 4코어 6일로는 경쟁 불가.
- D3: Go `addchain`이 수작업 최적과 0~3 차이이고 Rust `addchain` 크레이트는 이미 다운로드 960만 회다. 갱신해도 역원 1회당 0.3% 수준이고, 주요 라이브러리는 역원을 safegcd로 옮겼다.

---

## D1. 커버링 어레이 상한 탐색 + 무의존성 t-wise 테스트 생성기 (추천)

### 1. 한 줄 정의와 결합 구조
CA(N; t, k, v)는 N×k 배열로 임의의 t개 열에서 v^t개 값 조합이 모두 나타난다. 최소 N = CAN(t,k,v)을 줄이는 것이 조합론 문제이고, **배열이 작을수록 곧 테스트 케이스 수가 적다**. 따라서 상한 개선 엔진(SA, 대수적 시드, 열 확장)이 그대로 pairwise/t-wise 테스트 생성기의 경쟁력이 된다. 결과물은 증명서(배열 파일)와 검증기로 제3자가 수 초 안에 진위를 판별한다.

구체 타깃:
- 정확값 앵커: CAN(2,13,3)=15, CAN(3,k,2)=18 (k=17..20), CAN(4,13,2)=32, CAN(4,18,2)=36 ([arXiv 2510.17596](https://arxiv.org/abs/2510.17596)).
- 상한 갱신 후보 영역: t=2..4, v=2..6, k≤100 의 균일·혼합 수준 배열. 우선 t=3, v=3 (예: CA(3,12,3), IPOG-F 71)과 t=4, v=2 구간.
- 도구 산출물: `crates/covarr` (가칭), 외부 의존성 0, `no_std`+alloc 가능 코어, CLI 단일 바이너리, WASM 빌드, PICT 호환 모델 파일과 제약식.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- (1) △ 레코드 측: Colbourn의 Covering Array Tables가 수십 년간 표준 리더보드였으나 **현재 Cloudflare Access 로그인 뒤로 막혀 있음**(2026-12-08 직접 확인, 302 → 로그인 페이지). 2510.17596 논문도 "currently unavailable"로 표기. 소형 t=2 레코드는 많이 다듬어져 개선이 어렵지만, 공개·기계검증 카탈로그 자체가 빈자리다. 도구 측: PICT(Microsoft)와 NIST ACTS(IPOG 계열)는 그리디 기반이라 아래 실측처럼 9~27% 여유가 있다. 최신 경쟁작 [coverwise](https://pypi.org/project/coverwise/)(2026-10, C++ CLI + Python)는 크기 벤치마크를 공개하지 않는다. crates.io의 t-wise 생성기는 `lattice-engine`(2026-11, 다운로드 211), `pict-engine`(34), `taguchi`(55)가 전부.
- (2) ○ 6일 결실: 36줄 프로브가 60초 만에 그리디 대비 우위를 보였다. 레코드 갱신은 불확실하지만 도구 우위는 확실히 확보 가능.
- (3) ○ 결합: 배열 행 수 = 실행할 테스트 수. 상한 개선이 곧 제품 지표.
- (4) ○ 수요: 조합 테스트는 PICT(2006~), NIST ACTS, CI 매트릭스 축소, 설정 공간 테스트, 하드웨어 검증에서 AI와 무관하게 쓰인다. WASM이면 웹 도구·CI 플러그인으로도 배포 가능.

### 3. Micro-PoC 실측 (원문 로그: `covering-arrays/probe_ca.log`, `probe_baseline_greedy.log`)
프로브: `covering-arrays/probe_ca_sa.cpp`(36줄, 단일 셀 SA + 잔여 튜플 패치 행), `probe_ca_tabu.cpp`(37줄, Nurmela식 타부, 비교용), `probe_baseline_greedy.py`(33줄, allpairspy + AETG 그리디 + 독립 검증기). 모든 결과는 독립 재계수 검증기로 미피복 0 확인.

| 인스턴스 | 알려진 값 | NIST IPOG-F | AETG 그리디 | allpairspy | SA 60초 (본 프로브) | 그리디 최소 대비 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| CA(2,13,3) | 15 (정확값) | 20 | 20 | 17 | **15** (3.9초, 최적) | -12% |
| CA(2,20,3) | ? | 21 | 21 | 21 | **16** (10.5초) | -24% |
| CA(2,50,3) | ? | 26 | 27 | 27 | **22** (20+패치 2) | -15% |
| CA(3,12,3) | ? | 71 | 67 | 해당 없음 | **61** (60+패치 1) | -9% |
| CA(3,16,2) | ≤17 | 22 | 23 | 해당 없음 | **19** (17+패치 2) | -14% |
| CA(3,20,2) | 18 (정확값) | 25 | 26 | 해당 없음 | **21** (20+패치 1) | -16% |
| CA(4,13,2) | 32 (정확값) | 49 | 48 | 해당 없음 | **35** (32+패치 3) | -27% |

IPOG-F 값은 [NIST IPOG-F 표](https://math.nist.gov/coveringarrays/ipof/ipof-results.html)(ACTS 계열 그리디). 처리량: SA 0.09M~2.2M moves/s(단일 코어), 타부는 7.8K~125K moves/s로 같은 인스턴스에서 14~30배 느리고 결과도 나쁨(CA(16;2,20,3) 실패, SA는 10.5초 성공). 검증기: CA(200;5,40,2) 전체 재계수 2.9초, CA(60;4,50,2) 0.19초.

병목 분석:
- 이진 t=3 최적(CA(18;3,20,2))은 대수적 구성(Sloane, Chateauneuf–Kreher)이라 순수 국소탐색은 미피복 32개에서 정체. 6일 루프에서는 대수 시드(유한체 OA, Roux 배가, 순환·CPHF 구성) + SA 후처리 조합이 필수.
- 미피복 튜플을 거부 샘플링으로 뽑아 잔여가 적을 때 처리량이 2.1M → 0.15M moves/s로 떨어짐. 미피복 목록을 O(1) 샘플링 구조로 바꾸면 해결.
- 온도 스케줄 고정(T0=1.5, 4096 이동마다 0.9995배). 인스턴스별 자동 조정 필요.
- 레코드 비교 기준표가 비공개라 "신기록" 주장 전에 문헌(Torres-Jimenez 등) 대조가 필요. 1차 게이트는 그리디 대비 우위와 정확값 앵커로 둔다.

### 4. 6일 루프 자동 판정 게이트 (`make verify` 초안)
1. 무의존성: `cargo tree -e normal`에 자기 크레이트만, `cargo build --target wasm32-unknown-unknown` 통과.
2. 증명서: `catalog/*.ca` 전부를 Rust 검증기와 독립 Python 검증기 두 개가 미피복 0으로 통과, 전체 60초 이내.
3. 벤치 게이트: 30개 이상 인스턴스(t=2..4, 균일·혼합 수준)에서 인스턴스당 60초 생성 결과가 min(IPOG-F, AETG, allpairspy) 이하, 기하평균 10% 이상 작음.
4. 앵커 게이트: CA(15;2,13,3), CA(18;3,20,2), CA(32;4,13,2) 재현.
5. 결정론: 같은 시드·입력이면 바이트 동일 출력(sha256 비교).
6. 제약 정확성: 무작위 제약 모델에서 위반 행 0, 유효 t-튜플 전부 피복(소형 공간 전수 대조).
7. 기록 주장: `records.toml`의 각 항목은 인용한 기존 상한보다 작고 검증기를 통과해야 함.

### 5. 토큰 집중 반복 루프
`목표 (t,k,v) 선택 → 시드 생성(대수 구성 + 기존 최선) → SA/타부(O(1) 미피복 샘플링, 행 삭제 N-1 시도) → 두 검증기 → 카탈로그 커밋 → 정체 시 이웃 구조·온도·시드 수정`. 토큰은 (a) 파라미터 계열별 대수 시드 설계, (b) 이웃 연산 개선, (c) 제약(금지 조합) 처리와 혼합 수준 지원에 집중.

---

## D2. 행렬곱 텐서 랭크 상한 (flip graph) + 검증된 쌍선형 알고리즘 카탈로그 (탈락)

### 1. 한 줄 정의
n×m×p 행렬곱 텐서의 랭크 상한(곱셈 횟수)을 Kauers–Moosbauer flip graph 무작위 보행으로 줄이고, 검증된 스킴을 코드로 생성하는 크레이트. 검증은 Brent 방정식 대입으로 1초 이내.

### 2. 레드팀
- (1) ✕ 최근 경쟁이 매우 치열: [arXiv 2606.02480](https://arxiv.org/html/2606.02480)(2026-06)은 16x16x16 이하 680개 형식 중 207개를 갱신, [2511.20317](https://arxiv.org/html/2511.20317v2)(ternary meta flip graph), [2603.02398](https://arxiv.org/html/2603.02398v1), [2505.05896](https://arxiv.org/pdf/2505.05896), AlphaEvolve 등. 기준 카탈로그는 [fmm.univ-lille.fr](https://fmm.univ-lille.fr/).
- (2) ✕ 4코어 6일로 클러스터 규모 탐색을 이기기 어렵다(아래 실측).
- (3) △ 작은 형식 쌍선형 알고리즘은 BLAS 대비 실용 이득이 거의 없고, 비싼 링(다항식, 큰 정수)에서만 의미.
- (4) △ 수요층은 컴퓨터 대수 연구자 위주.

### 3. Micro-PoC (`flipgraph-matmul/probe_flip.cpp` 24줄, 로그 `probe_flip.log`)
F2 위 무작위 flip + 자동 축약 + 정체 시 plus 전이, 표준 n³ 스킴에서 출발.
- 2x2: 랭크 7(Strassen) 즉시.
- 3x3: 랭크 27 → **23** (0.03초, 15만 flip), 2.75M flips/s. 알려진 기록 23과 동일.
- 4x4: 60초 두 시드 모두 **53, 54**에서 정체(F2 기록 47). 2.1M flips/s.
- 5x5: 60초 동안 125에서 한 번도 줄지 않음. 1.2억 flip.
- 병목: 큰 형식은 좋은 시작 스킴(Strassen 조합 등), 재시작, Hensel 리프팅, 대규모 병렬이 필요. 모든 스킴은 검증 OK.

### 4~5. 게이트·루프 (참고용)
게이트: Brent 방정식 전수 검증(Z와 F2), fmm 카탈로그 랭크보다 작은 형식 1개 이상. 루프: flip 보행 → 축약 → 정체 탈출 → F2→Z 리프팅 → 검증. 위 이유로 채택하지 않는다.

---

## D3. 암호 지수 최단 덧셈 사슬 + 코드 생성기 (탈락, 예비)

### 1. 한 줄 정의
필드·스칼라 역원(p-2), 제곱근 지수 등 고정 지수의 최단 덧셈 사슬을 탐색하고, Rust 코드(제곱·곱 시퀀스)를 생성. 사슬 검증은 원소마다 앞선 두 원소의 합인지 확인하는 밀리초 단위 작업.

### 2. 레드팀
- (1) ✕ [mmcloughlin/addchain](https://github.com/mmcloughlin/addchain)(Go) 결과가 [수작업 최적 사슬](https://briansmith.org/ecc-inversion-addition-chains-01)과 0~3 차이. Rust [`addchain`](https://crates.io/crates/addchain) 크레이트는 다운로드 964만 회(최근 246만 회, ff_derive 경유)로 이미 자리 잡음.
- (2) △ 1~3 연산 단축은 가능성이 있으나 보장 없음.
- (3) ✕ 256비트 역원 약 290 연산 중 1 연산 = 0.3% 개선.
- (4) △ libsecp256k1 등은 역원을 safegcd(Bernstein–Yang)로 전환([safegcd_implementation.md](https://sources.debian.org/src/libsecp256k1/0.7.0-1/doc/safegcd_implementation.md)). 제곱근과 ZK 필드 수요는 남아 있음.

### 3. Micro-PoC (`addchain/probe_addchain.py` 45줄, 로그 `probe_addchain.log`)
무작위 슬라이딩 윈도우 + 탐욕 사전 사슬, 지수당 10초, 사슬 유효성 검증 포함.

| 지수 | 프로브 | addchain | 최선 공개 | Schönhage 하한 |
| --- | ---: | ---: | ---: | ---: |
| Curve25519 p-2 | 300 | 266 | 265 | 261 |
| P-256 p-2 | 281 | 266 | 266 | 261 |
| P-384 p-2 | 440 | 397 | 396 | 391 |
| secp256k1 p-2 | 301 | 269 | 269 | 262 |
| Curve25519 l-2 | 286 | 283 | 284 | 257 |
| P-256 n-2 | 303 | 294 | 292 | 262 |
| P-384 n-2 | 457 | 434 | 433 | 391 |
| secp256k1 n-2 | 307 | 293 | 290 | 262 |

처리량 7.9K~16K 사슬/초(Python). 병목: 밀집 지수(연속 1이 긴 p-2)는 run 기반 사전이 필요하고, 단순 윈도우로는 +15~+44 손해. 이론 하한과 최선 사이 간격(스칼라 역원 26~42)은 크지만 실제로 좁히려면 addchain 전 알고리즘 구현 후 추가 탐색이 필요해 6일 결실이 불확실.

---

## 재현 방법

```
pip install allpairspy
bash research/track-d/run_probes.sh   # 약 6분, 로그를 각 폴더에 덮어씀
```

## 출처
- Colbourn 표 비공개 확인과 정확값: [arXiv 2510.17596](https://arxiv.org/abs/2510.17596)
- NIST IPOG-F 표: https://math.nist.gov/coveringarrays/ipof/ipof-results.html
- coverwise: https://pypi.org/project/coverwise/
- crates.io API (2026-12-08 조회): `lattice-engine`, `pict-engine`, `taguchi`, `addchain`
- 행렬곱: [2606.02480](https://arxiv.org/html/2606.02480), [2511.20317](https://arxiv.org/html/2511.20317v2), [2603.02398](https://arxiv.org/html/2603.02398v1), [2505.05896](https://arxiv.org/pdf/2505.05896), https://fmm.univ-lille.fr/
- 덧셈 사슬: https://github.com/mmcloughlin/addchain, https://briansmith.org/ecc-inversion-addition-chains-01
- safegcd: https://sources.debian.org/src/libsecp256k1/0.7.0-1/doc/safegcd_implementation.md
