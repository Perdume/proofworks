# CANDIDATES.md: Phase 0 최종 후보 4선

- 작성: 2026-12-08, 취합 스레드 ("난제 결합 도구 후보 4선 확정")
- 입력: 트랙별 발굴 보고서 4개, 후보 12개
  - Track A 초최적화 연산 코어: [PR #3](https://github.com/Perdume/proofworks/pull/3), `research/track-a/REPORT.md`
  - Track B 형식 문법 파서 + 결함 헌팅: [PR #1](https://github.com/Perdume/proofworks/pull/1), `research/track-b/REPORT.md`
  - Track C 검증된 결정론적 코어: [PR #4](https://github.com/Perdume/proofworks/pull/4), `research/track-c/REPORT.md`
  - Track D 유한 조합론 + 생성기/검증기: [PR #2](https://github.com/Perdume/proofworks/pull/2), `research/track-d/REPORT.md`
- 독립 감사: 취합 스레드가 핵심 프로브를 다시 빌드·실행하고 출처와 경쟁 구현을 따로 확인했다. 원문 로그는 [`research/phase0-redteam/AUDIT.md`](../research/phase0-redteam/AUDIT.md).
- 환경: 4 vCPU Intel Xeon 2.3GHz (AVX2, AVX-512, BMI2), 15 GB, rustc 1.97, g++ 13.3, Python 3.13, z3 5.5와 python-sat(pip). Lean 4, Kani, CBMC는 없다. 형식 검증은 SAT/SMT(z3, CaDiCaL)와 전수·유계 전수 검사로 대신한다.

---

## 0. 결론: 4개 후보 핵심 비교표

| 순위 | 후보 (crate) | 명성 축: 검증 가능한 결과 | 실용 축: 무의존성 도구 | 재현된 핵심 실측 | 레드팀 (1)(2)(3)(4) | 6일 결실 전망 | 가장 큰 위험 |
|---|---|---|---|---|---|---|---|
| **1** | **`tarsync`** | ustar/pax/GNU 헤더 체인의 정규 해석 술어와, 그 술어를 통과한 입력에서 5개 주요 파서가 합의함을 유계 전수 + 차분 오라클로 기계 확인. 주요 파서의 실제 해석 차이를 최소 재현으로 규명 | `tarsync::verify()` 거부형 검증기 + 정규 해석 스트리밍 리더 + CLI (no_std+alloc, unsafe 금지) | 5-오라클 퍼저 600개 중 35.2% desync, 24클래스 (트랙 3000개 33.3%) | O O O O | 높음 | 정당한 아카이브를 거부하는 오탐. 실제 tarball 코퍼스 게이트로 막음 |
| **2** | **`covarr`** | 커버링 어레이 CAN(t,k,v) 상한 카탈로그 (인증서 = 배열 파일, 검증 수 초). 정확값 앵커 재현과 상한 개선 시도 | PICT/ACTS급 t-wise 테스트 생성기 (Rust 코어, CLI, WASM) | SA가 CA(15;2,13,3) 최적값에 2.9초, 그리디(IPOG-F, AETG, allpairspy)보다 9~27% 작음 | △ O O O | 도구 우위는 높음, 기록은 중간 | Colbourn 표 비공개라 "신기록" 주장에 문헌 대조가 필요 |
| **3** | **`medianet`** | 중앙값의 min/max 최소 연산 수 (= MAJ_n의 AND/OR 단조 회로 크기) 정확값, OpenCV 5x5 커널의 live min/max 146 경신 | 무의존 SIMD 메디안 필터 (3x3, 5x5, 7x7, u8/u16/f32) | 25입력 전수 검증 11 ms, MAJ_5 정확값 10 (SAT/UNSAT), 5x5 필터 435 Mpix/s = 히스토그램 방식의 12배 | O O* O O (*정확값 루프는 △) | 중간 | MAJ_7 정확 합성이 900초에 끝나지 않음. 인코딩 개선이 관건 |
| **4** | **`sortnet`** | 정렬 네트워크 깊이 상한 n=29~32에서 14 → 13 (Dobbelaere 표 기록, Wang 2025 n=28 후속) | 무의존 SIMD 소형 정렬 커널 (8~32 키, 배치 정렬, top-k) | n=32 전 2^32 입력 0.7초 검증, 비교기 하나 지운 변이 즉시 반례, 32키 배치 정렬이 std::sort의 6.3~7.3배 | O △ △ O | 기록은 낮음~중간, 도구는 높음 | 깊이 13 해가 존재한다는 보장이 없음. 3일차 중단 규칙 둠 |

순위 기준: 명성 축과 실용 축을 동시에 만족하는 정도, 그리고 6일 안에 게이트를 통과할 확률. tarsync는 두 축 모두에서 결과가 거의 확실하고, sortnet은 명성 상한이 가장 높지만 불확실성도 가장 크다.

---

## 1. 12개 후보와 레드팀 판정

레드팀 기준: (1) 유명 OSS·논문이 이미 한계까지 해결했나 (O = 빈틈 있음) (2) 6일 자율 루프로 결실 가능한 탐색 공간인가 (3) 난제 결과가 도구 경쟁력으로 직결되나 (4) AI 없이 5년 이상 쓰일 수요층이 있나.

| 트랙 | 후보 | (1) | (2) | (3) | (4) | 판정 | 결정적 이유 |
|---|---|---|---|---|---|---|---|
| A | A1 `sortnet` 깊이 기록 + SIMD 소형 정렬 | O | △ | △ | O | **선정 (4위)** | n=29~32 깊이 상한은 2026-11-20 표 기준 14로 남아 있고 최신 기법(Wang 2025)이 적용되지 않았다 |
| A | A2 `medianet` min/max 최소 메디안 커널 | O | △ | O | O | **선정 (3위)** | 결과 지표(live min/max)가 OpenCV 소스 주석에 그대로 쓰이는 커널 비용이다 |
| A | A3 `xorslp` RS(10,4) XOR-SLP 소거 코드 | X | X | X | △ | 탈락 | Uezato SC'21 Rust 구현이 이미 같은 일을 하고, GFNI 48.2 GB/s 대 XOR 7.5 GB/s |
| B | B1 `tarsync` tar 정규 해석 검증기 | O | O | O | O | **선정 (1위)** | 2025~2026년 tar 해석 차이 CVE 4건(아래) 모두 개별 패치로 끝났고 거부형 검증기는 없다 |
| B | B2 `zipcanon` ZIP 단일 해석 검증기 | △ | O | O | O | 탈락 (예비 1) | USENIX Sec'25 "My ZIP isn't your ZIP"가 taxonomy를 완성했고 PyPI가 거부 규칙을 이미 운영한다. 명성 축이 약하다 |
| B | B3 `dotenv-canon` .env 정규 문법 | O | O | O | O | 탈락 (예비 3) | 실용성은 최고지만 명성 축(수학적·형식적 난제)이 사실상 없다. 미션의 이중 조건 미달 |
| C | C1 `dec754` IEEE 754 decimal64/128 | **X** | O | O | O | 탈락 (예비 2) | 취합 감사에서 `ferrodec` 발견: 순수 Rust no_std Decimal128, decTest dq* fail 0, Kani 50개. 트랙 보고가 놓친 직접 경쟁자 |
| C | C2 `fixcr` 정확반올림 고정소수점 | X | △ | X | O | 탈락 | `g_math`가 무의존 CR을 이미 제공하고, 트랙 C 전수 실측에서도 불일치 0 |
| C | C3 `crdt-sec` 유계 수렴 검사 + CRDT | X | X | X | O | 탈락 | Yrs, Loro, Automerge와 Isabelle 증명(Gomes 2017)으로 포화 |
| D | D1 `covarr` 커버링 어레이 + t-wise 생성기 | △ | O | O | O | **선정 (2위)** | 배열 행 수가 곧 테스트 수라 상한 개선이 그대로 제품 지표다 |
| D | D2 행렬곱 flip graph | X | X | △ | △ | 탈락 | 2026년 arXiv 2606.02480이 207개 형식을 대규모 계산으로 갱신. 4x4가 53에서 정체(F2 기록 47) |
| D | D3 암호 지수 덧셈 사슬 | X | △ | X | △ | 탈락 | Go addchain이 최선 공개값과 0~3 차이, Rust `addchain` 964만 다운로드, 개선 폭 0.3% |

### 1.1 트랙 추천과 달라진 점
- **Track C 1순위 dec754를 탈락시켰다.** crates.io 검색에서 `ferrodec` 1.15.0 (2026-05-05 첫 배포, 26개 버전)을 찾았다. 순수 Rust, `no_std`, IEEE 754-2019 BID Decimal128, decTest dq* 8,721건 중 fail 0 (skip 99건은 IEEE가 아닌 GDA 반올림 모드), Kani 하니스 50개를 갖췄다. 자매 크레이트 `ferrodec-decimal64`는 아직 dd* 14,428건 중 712건만 통과하지만 같은 저자가 진행 중이다. dec754가 내세운 "의존성 0, dectest 100%, 64/128 동시 지원" 중 남는 차별점은 decimal64 하나이고 그것도 경쟁자가 메우는 중이라 기준 (1)을 넘지 못한다. decmathlib-rs FMA 패닉 발견(dq FMA 1,371건 중 461건)은 유효한 결함 규명이지만, 최근 90일 다운로드 16회인 크레이트라 명성 축으로 쓰기 어렵다.
- **Track C에서 선정 후보가 나오지 않았다.** 빈 자리는 명성 축이 가장 강한 예비 후보 A1 sortnet이 채웠다. B2 zipcanon과 B3 dotenv-canon은 실용 축이 더 강하지만 명성 축이 약해 미션의 이중 조건에서 밀렸다.
- **tarsync의 근거를 보강했다.** 트랙 B가 인용한 CVE 2건 외에 CVE-2026-32766 (astral-tokio-tar, PAX 확장 검증 부족)과 CVE-2026-33055 (tar-rs, 헤더 size가 0이 아니면 PAX size 무시)를 osv.dev에서 확인했다. 2026년 3월 이후에만 Rust와 Node의 tar 파서 3곳이 같은 계열의 해석 차이로 CVE를 받았다.
- **medianet의 "미해결" 주장 범위를 좁혔다.** MAJ-3 게이트 기준 최소 크기 M(7)=7은 Testa et al. (IEEE TC 2018)이 이미 정리했다. medianet의 대상은 AND/OR(min/max) 기저라 다른 문제다. MAJ-3 하나가 min/max 4개라 7×4=28로 CE 네트워크의 live 20보다 크다. 그래도 착수 전 문헌 게이트(Knuth TAOCP 7.1.2 단조 회로 표, EPFL 정확 합성 결과)를 통과해야 "정확값 최초" 주장을 한다.

---

## 2. 후보별 상세

공통 규약: 각 crate의 `make verify`는 4 vCPU에서 60초 안에 끝나는 빠른 게이트이고, 오래 걸리는 검사는 `make verify-full`로 분리한다. 모든 crate는 `cargo tree -e normal -p <crate>`가 자기 자신 한 줄이어야 하고(외부 의존성 0), `#![forbid(unsafe_code)]`가 기본이다. SIMD 커널처럼 `unsafe`가 꼭 필요한 곳은 `core::arch` 호출 모듈 하나로 격리하고 스칼라 레퍼런스와 차분 테스트를 붙인다.

### 2.1 [1위] `tarsync`: tar 헤더 체인 정규 해석 검증기

**1) 한 줄 정의와 난제-도구 결합 구조**
POSIX ustar, pax 확장 헤더(`x`/`g`), GNU 확장(`L`/`K` long name·link, base-256 숫자, sparse)이 얽힌 헤더 체인에 대해 "정규 해석" 술어 C를 정의하고, C를 만족하는 아카이브는 GNU tar, CPython tarfile, Go archive/tar, tar-rs, node-tar가 모두 같은 멤버 열(이름, 종류, 크기, 내용 해시)을 낸다는 것을 기계 확인한다. 술어 C가 곧 `tarsync::verify(&[u8]) -> Result<Canonical, Ambiguity>`의 구현이고, `Canonical`을 그대로 읽는 스트리밍 리더가 "스캐너가 본 것 = 추출기가 쓰는 것"을 보장한다. 쓰임새: 패키지 레지스트리(crates.io `.crate`, npm tgz, PyPI sdist), 컨테이너 레이어 검사, 백업 검증, AV 게이트웨이.

**2) 레드팀 통과 근거**
- 같은 계열 CVE가 반복된다. CVE-2025-62518 (astral-tokio-tar, PAX size desync), CVE-2026-32766 (astral-tokio-tar, PAX 확장 검증 부족), CVE-2026-33055 (tar-rs, PAX size 무시), CVE-2026-53655 (node-tar, PAX override가 중간 GNU long-name 헤더에 적용). 전부 개별 패치로 끝났다. GNU tar 자체도 list와 extract가 갈리는 보고가 있다(2026-03, bug-tar).
- ZIP은 USENIX Sec'25 논문이 모호성 taxonomy를 정리했지만 tar는 체계적 정리가 없다.
- crates.io에 거부형 검증기는 없다. `stardex`는 tar crate 위의 해시 도구, `exarch-core`는 경로 탈출과 압축 폭탄 검사(의존성 25개 이상)로, 해석 차이는 다루지 않는다.
- 형식 증명 강도에 대한 정직한 범위: Lean이 없으므로 "증명"은 유계 전수(헤더 체인 길이 ≤ L, 필드 값 동치류 유한)에서 술어 C → 5-오라클 합의를 전수 확인하는 것과, 거부 규칙 각각에 최소 반례를 붙이는 것이다. 이 범위를 넘는 주장은 하지 않는다.

**3) Micro-PoC 실측과 병목**
- 트랙 B: 3,000개 중 desync 1,000 (33.3%), (모양, 분기) 클래스 24. 오라클 처리량(개/초): tar-rs 89,371, Go 44,866, node 17,594, CPython 13,478, GNU 349.
- 취합 재현: 600개 중 desync 211 (35.2%), 클래스 24. 처리량: tar-rs 104,796, Go 47,171, CPython 15,179, node 7,469, GNU 370.
- 주요 클래스: 체크섬 부호 해석(node만 다름), `pax-then-gnuL`(CPython만 다름, GNU·Go·tar-rs 한편), PAX size 대 ustar size 우선순위(node 대 CPython), 특수 typeflag(1~6)의 0이 아닌 size를 본문으로 소비하는지(CPython 대 tar-rs).
- 병목: GNU tar가 아카이브마다 프로세스를 띄워 초당 370개. 루프에서는 빠른 4개 오라클로 먼저 거르고, 새 클래스 후보에만 GNU를 돌린다. 이렇게 하면 시간당 수백만 개를 볼 수 있다.

**4) 6일 루프 자동 판정 게이트 (`make verify`)**
1. 위생: 외부 의존성 0, `no_std` + `alloc`, `forbid(unsafe_code)`, `wasm32-unknown-unknown` 빌드 성공.
2. 모호성 코퍼스: `corpus/ambiguous/` (24개 이상 클래스, 최소화된 대표 입력)를 전부 올바른 `Ambiguity` 코드로 거부.
3. 오탐 게이트: `corpus/real/`의 실제 tarball (crates.io, npm, PyPI sdist, 리눅스 배포판 소스 각 수백 개, sha256 고정) 100% 수락.
4. 건전성 차분: 고정 시드 20,000개 생성 아카이브에서, `verify()`가 수락한 모든 입력에 대해 오류를 내지 않은 오라클 전부가 tarsync 리더와 같은 멤버 열을 낸다. 위반 0.
5. 견고성: 100만 개 변이 입력에서 패닉 0, 입력 길이에 선형인 처리 시간.
6. 결함 장부: `FINDINGS.md`의 각 항목은 고정 버전, 최소 재현 파일, 오라클 출력이 있고 `make verify-full`에서 다시 재현되어야 한다.

**5) 토큰 집중 반복 루프**
문법 인식 생성(typeflag × pax 키(size, path, linkpath, uid) × GNU L/K × 체크섬 변형 × base-256 숫자 × prefix 필드 × EOF 변형) → 5-오라클 차분 → 새 (모양, 분기) 클래스면 델타 최소화 → `verify()`가 수락했던 입력이면 건전성 버그이므로 거부 규칙 추가, 이미 거부했다면 코퍼스에 등록 → 오탐 게이트 재실행. 토큰은 "정당한 아카이브는 하나도 거부하지 않는 최소 거부 규칙 집합" 설계에 집중한다. 규칙 수와 오탐 0을 동시에 지키는 것이 이 후보의 핵심 난제다.

---

### 2.2 [2위] `covarr`: 커버링 어레이 상한 엔진 = t-wise 테스트 생성기

**1) 한 줄 정의와 난제-도구 결합 구조**
CA(N; t, k, v)는 N×k 배열로, 임의의 t개 열에서 v^t개 값 조합이 모두 나타난다. 최소 N = CAN(t,k,v)를 줄이는 것이 조합론 문제이고, N이 곧 실행할 테스트 케이스 수다. 대수적 시드(유한체 직교 배열, Roux 배가, 순환·CPHF 구성)와 SA 후처리, 행 삭제로 상한을 줄이는 엔진이 그대로 pairwise/t-wise 테스트 생성기가 된다. 결과 배열은 그 자체로 인증서이고, 검증은 수 초다.

**2) 레드팀 통과 근거**
- 기록 리더보드였던 Colbourn 표가 Cloudflare Access 로그인 뒤로 막혔다(취합 감사에서 302 확인). 공개·기계검증 카탈로그 자체가 빈자리다.
- 도구: PICT(Microsoft), NIST ACTS(IPOG 계열)는 그리디라 아래 실측처럼 9~27% 여유가 있다. crates.io t-wise 생성기는 `lattice-engine`(211회), `pict-engine`(34회)뿐이다.
- 기준 (1)이 △인 이유: 소형 t=2 기록은 잘 다듬어져 있고, 표가 비공개라 기록 주장 전에 문헌(Torres-Jimenez 계열 등) 대조가 필요하다. 그래서 1차 게이트는 그리디 대비 우위와 정확값 앵커로 잡는다.

**3) Micro-PoC 실측과 병목**
| 인스턴스 | 알려진 값 | IPOG-F | AETG | allpairspy | SA 60초 |
|---|---|---:|---:|---:|---:|
| CA(2,13,3) | 15 (정확값) | 20 | 20 | 17 | **15** (3.9초) |
| CA(2,20,3) | ? | 21 | 21 | 21 | **16** |
| CA(3,12,3) | ? | 71 | 67 | - | **61** |
| CA(3,20,2) | 18 (정확값) | 25 | 26 | - | **21** |
| CA(4,13,2) | 32 (정확값) | 49 | 48 | - | **35** |
- 취합 재현: CA(15;2,13,3) 2.92초 (286만 이동/초), CA(16;2,20,3) 8.88초 (137만 이동/초), 둘 다 독립 검증 미피복 0.
- 검증기: CA(200;5,40,2) 전체 재계수 2.9초.
- 병목: 이진 t=3 최적값처럼 대수 구성이 필요한 경우 순수 SA가 미피복 32개에서 정체한다. 잔여 튜플을 거부 샘플링으로 뽑아 잔여가 적을 때 처리량이 210만에서 15만 이동/초로 떨어진다(O(1) 샘플링 구조로 해결).

**4) 6일 루프 자동 판정 게이트 (`make verify`)**
1. 위생: 외부 의존성 0, WASM 빌드 성공.
2. 인증서: `catalog/*.ca` 전부를 Rust 검증기와 독립 Python 검증기가 미피복 0으로 통과 (전체 60초 이내).
3. 벤치: t=2..4, 균일·혼합 수준 30개 이상 인스턴스에서 인스턴스당 60초 생성 결과가 min(IPOG-F, AETG, allpairspy) 이하이고 기하평균 10% 이상 작음. `lattice-engine`과 PICT도 같은 표에 넣는다.
4. 앵커: CA(15;2,13,3), CA(18;3,20,2), CA(32;4,13,2) 재현.
5. 결정론: 같은 시드와 입력이면 출력 sha256 동일.
6. 제약: 무작위 금지 조합 모델에서 위반 행 0, 유효 t-튜플 전부 피복(소형 공간 전수 대조).
7. 기록: `records.toml`의 각 항목은 인용 출처의 상한보다 작고 검증기를 통과해야 "기록" 태그를 단다.

**5) 토큰 집중 반복 루프**
목표 (t,k,v) 선택 → 대수 시드 생성 → SA/타부 (O(1) 미피복 샘플링, N-1 행 삭제 시도) → 두 검증기 → 카탈로그 커밋 → 정체 시 이웃 연산, 온도 스케줄, 시드 구성 변경. 토큰은 파라미터 계열별 대수 시드 설계, 제약(금지 조합) 처리, 혼합 수준 지원에 집중한다.

---

### 2.3 [3위] `medianet`: min/max 최소 연산 메디안 커널

**1) 한 줄 정의와 난제-도구 결합 구조**
min/max 회로는 단조 사상과 교환하므로, 모든 실수 입력에서 중앙값을 내는 회로와 0-1 입력에서 다수결 MAJ_n을 계산하는 AND/OR 회로는 같다. 따라서 "중앙값의 최소 min/max 연산 수"는 MAJ_n의 단조 회로 크기 문제다. 작은 n(7, 9)은 SAT로 정확값을, 실전 크기(25, 49)는 창 재합성으로 실제 SIMD 비용(죽은 절반을 지운 live min/max 수)을 줄이고, 그 결과 커널을 그대로 SIMD 메디안 필터로 낸다.

**2) 레드팀 통과 근거**
- CE 개수 기록(Dobbelaere 메디안 표)은 붐비므로 경쟁하지 않는다. 지표를 live min/max로 바꾼다. OpenCV 4.x `median_blur.simd.hpp` 715행 주석이 "85 compare-exchanges, 146 min/max once unused halves are dropped"로 바로 이 지표를 쓴다(취합 감사에서 확인). 146을 줄이면 곧 OpenCV 커널 개선이다.
- 정확값: MAJ-3 기저 M(7)=7은 알려져 있지만(Testa et al. 2018), AND/OR(min/max) 기저 정확값은 공개 결과를 찾지 못했다. 루프 시작 전 문헌 게이트를 둔다.
- 도구: Rust의 `imageproc` 메디안은 히스토그램 방식이고, `rankwise` 0.0.1(ndarray+rayon 의존, 18회), `median-filter`(3회) 외에 네트워크 기반 무의존 SIMD 2D 필터가 없다.
- 정직한 한계: OpenCV 대비 속도 이득은 연산 수 감소분(146에서 1개 줄이면 0.7%)뿐이다. Rust 생태계 대비로는 9~12배다.

**3) Micro-PoC 실측과 병목**
- 25입력 OpenCV 네트워크 전수 검증: 트랙 14 ms, 재현 11.4 ms. 비교기 하나를 지운 변이 85개 모두 반례 검출.
- MAJ_5 정확값: 10게이트 SAT 63.8초, 9게이트 UNSAT 22.7초 → 정확값 10 = CE 네트워크 live 10 (n=5까지는 CE 네트워크가 이미 최적).
- MAJ_7: 20게이트(이미 아는 크기)조차 900초 시간 초과 (변수 7,180, 절 117만).
- 5x5 u8 4096x4096: 네트워크 필터 396~435 Mpix/s, Huang 히스토그램 36~44 Mpix/s, 9.0~12.0배, 불일치 0.
- 병목: 정확 합성 확장성. 위상 고정 인코딩, 큐브 앤 컨커 4코어 병렬, 알려진 회로에서 출발하는 창 재합성이 필요하다. 49입력은 2^49 전수가 불가능하므로 열 정렬 후 상태(8^7 = 210만)만 보는 구조적 검증기가 필요하다.

**4) 6일 루프 자동 판정 게이트 (`make verify`)**
1. 모든 커널(`kernels/*.mm`)이 0-1 검증 통과 (n ≤ 25 전수, 가중치 슬라이스 사용; n=49는 열 정렬 상태 검증). 실패 시 반례 출력.
2. 검증기가 다시 센 live 연산 수가 헤더 값과 같고, 기준선(n=9: 30, n=25: 146)보다 작을 때만 "기록" 태그.
3. 최적성 주장은 g게이트 SAT 해(검증 통과)와 g-1게이트 UNSAT의 DRAT 인증서가 함께 있고 `drat-trim`(소스 빌드)이 VERIFIED를 내야 통과.
4. 필터 차분: 무작위·경계 포함 1,000장에서 정렬 기반 레퍼런스와 바이트 단위 일치 (u8/u16/f32, 3x3/5x5/7x7).
5. 성능: 5x5 u8 처리량이 이 머신 기준 396 Mpix/s 이상.

**5) 토큰 집중 반복 루프**
- 루프 A (정확값 전선): MAJ_7 → MAJ_9. 인코딩 변형을 바꿔 가며 SAT/UNSAT 시간을 표로 누적.
- 루프 B (실전 커널): n=9, 25, 49 최선 네트워크에서 8~12연산짜리 창을 잘라 care set 아래 최소 동치 회로를 SAT로 재합성, 바꿔 넣고 0-1 검증(ms 단위). 감소가 나면 커널 갱신.
- 루프 C (필터 수준 공유): 이웃 픽셀과 열 정렬을 공유하는 구조에서 "정렬된 5개 열에서 중앙값 선택"의 최소 연산을 줄인다. 지표는 픽셀당 연산 수.

---

### 2.4 [4위] `sortnet`: 정렬 네트워크 깊이 기록 + SIMD 소형 정렬

**1) 한 줄 정의와 난제-도구 결합 구조**
반사 대칭 접두부 + 탐욕 층 + SAT로 n=29~32 채널의 깊이 13 정렬 네트워크(현재 상한 14)를 찾는다. 같은 생성·검증 파이프라인으로 SIMD 레지스터 내 정렬 커널(8~32 키)과 배치 정렬, top-k를 만들어 무의존 crate로 낸다. 검증기는 medianet과 공유한다(0-1 원리 비트슬라이스).

**2) 레드팀 통과 근거**
- Dobbelaere 표(2026-11-20 갱신, 취합 감사에서 확인): 깊이 상한 n=29는 14 (166 CE), n=30~32는 14 (Batcher odd-even merge), 하한은 10.
- Wang 2025 (arXiv 2511.04107, 실재 확인)는 반사 대칭 접두부와 MiniSat으로 n=27, 28을 14에서 13으로 줄였고(M2 Mac mini 20분 미만), n=29~32는 다루지 않았다. 같은 기법의 확장 여지가 공개적으로 남아 있다.
- 도구: Rust에는 C++ vqsort 바인딩(`vqsort-rs`)과 다운로드 수백 회 수준의 소규모 crate만 있다.
- 약점 (2) △: n=32 SAT 인스턴스가 대칭 없이 약 5,400만 절이고 해 존재 보장이 없다. (3) △: 층 하나(약 7%)가 SIMD 층 수를 줄이지만 기록 네트워크는 불규칙해 셔플 비용이 늘 수 있다. 도구는 기록 없이도 완성된다.

**3) Micro-PoC 실측과 병목**
- n=32 2^32 전수 검증: 트랙 0.632초, 재현 0.705초 (초당 61억 입력). 190 CE 변이는 0.665초에 "NOT SORTING".
- n=16: Green 접두부 + SAT로 깊이 9 해 1.48초, 깊이 8 UNSAT(접두부 조건부) 0.92초.
- n=32: Green5 접두부 7,581개 출력 → 탐욕 6층 후 2,552개 (1.8초). 남은 7층 SAT 추정 변수 56.8만, 절 5,360만.
- 32키 배치 정렬(2^20개 배열): Batcher 네트워크 84.5 ns/배열, std::sort 534.8 ns/배열, 6.3배 (트랙 7.3배).
- 병목: SAT 인스턴스 크기. 반사 대칭(변수와 벡터 약 절반), 더 좋은 6층 목적함수, 벡터 수 수백 개 수준까지의 축소가 필요하다.

**4) 6일 루프 자동 판정 게이트 (`make verify`)**
1. `networks/n<N>_d<D>.txt` 전부가 Rust 비트슬라이스 검증기로 2^N 전수 통과 (N ≤ 32에서 각 1초 이내).
2. "기록" 태그는 D가 스냅샷 상한보다 작을 때만: n=18~20은 11, n=21~24는 12, n=25~28은 13, n=29~32는 14.
3. 커널 차분: 모든 0-1 패턴(n ≤ 16)과 무작위 10^7 배열에서 `slice::sort_unstable`과 일치 (u32, i32, f32 전순서, u64).
4. 성능: 32키 배치 정렬이 이 머신에서 `sort_unstable` 대비 5배 이상.
5. 중단 규칙: 3일차 끝까지 n=29 인스턴스가 절 500만 개 아래로 줄지 않거나 SAT 실행이 한 번도 끝나지 않으면, 기록 루프를 멈추고 남은 토큰을 커널 crate와 "접두부별 UNSAT 결과표"(그 자체로 공개 가능한 음성 결과) 정리에 돌린다.

**5) 토큰 집중 반복 루프**
접두부 가설 생성(반사 대칭 16+16, Green5, Van Voorhis 계열) → 6층 목적함수 변형(출력 집합 크기, 정렬 쌍 수, 빔 탐색) → C++ DIMACS 인코더 → CaDiCaL/kissat 4코어 병렬 → 해 디코딩과 전수 검증 → (SAT/UNSAT/시간초과, 벡터 수)를 로그 표에 누적. 매 반복이 "어떤 접두부가 벡터 수를 얼마나 줄였나"라는 측정 가능한 신호를 남긴다.

---

## 3. 구현 단계 배치

| 후보 | crate | 프로브 이전 위치 | 구현 브랜치 | 시작 자산 |
|---|---|---|---|---|
| tarsync | `crates/tarsync/` | `research/tarsync/` ← `research/track-b/tar-desync/` | `claude/tarsync-core` | 5-오라클 퍼저와 오라클 소스 (Go, Rust, Node) |
| covarr | `crates/covarr/` | `research/covarr/` ← `research/track-d/covering-arrays/` | `claude/covarr-core` | SA·타부 프로브, 그리디 기준선, 독립 검증기 |
| medianet | `crates/medianet/` | `research/medianet/` ← `research/track-a/probe_2_medianet/` | `claude/medianet-core` | 0-1 검증기, MAJ_n SAT 합성기, 5x5 필터 벤치 |
| sortnet | `crates/sortnet/` | `research/sortnet/` ← `research/track-a/probe_1_sortnet/` | `claude/sortnet-core` | 2^32 검증기, 접두부 SAT, 배치 정렬 벤치 |

- 루트 `Cargo.toml`(워크스페이스, `members = ["crates/*"]`)과 루트 `Makefile`(`make verify` = 각 crate의 `verify` 순차 실행)은 첫 구현 PR이 추가한다. 빈 워크스페이스는 cargo가 거부한다.
- medianet과 sortnet은 0-1 원리 비트슬라이스 검증기를 공유할 수 있지만, 서로의 PR을 기다리지 않도록 각자 내장하고 나중에 합친다.
- 트랙 PR #1~#4는 이 문서가 인용하는 프로브 원본을 담고 있으므로 이 PR과 함께 main에 병합되어야 한다.

## 4. 예비 후보와 교체 규칙

선정 후보가 2일차 게이트(위생 + 첫 기능 게이트)를 통과하지 못하거나, 착수 전 문헌 게이트에서 핵심 주장이 무너지면 다음 순서로 교체한다.

1. **B2 `zipcanon`**: tarsync와 같은 거부형 검증기 구조라 코드 재사용이 크다. 6-뷰 차분에서 2,000개 중 87.5% desync, 7클래스 전부 USENIX'25 taxonomy와 대응.
2. **C1 `dec754`**: decimal64 전용으로 범위를 줄이면 `ferrodec-decimal64`(dd* 712/14,428 통과) 대비 빈틈이 있다. 다만 같은 저자가 메우는 중이라 시간 경쟁이다.
3. **B3 `dotenv-canon`**: 실용성과 결실성은 가장 높고 명성 축이 가장 약하다.
