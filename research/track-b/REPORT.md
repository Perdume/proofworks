# Track B — 형식 문법 파서 + 결함 헌팅 후보 발굴

> Phase 0 산출물. Track B = "스펙 형식 증명 + 오픈소스 파서 차분 퍼징으로 실제 반례 발굴 + 무의존성 안전 파서".
> 아래 3개 후보 모두 **차분 퍼저를 실제로 작성·실행**해 수치를 얻었고, 로그 원문은 각 폴더의 `LOG.txt`에 있다.
> 목표는 공격 도구가 아니라 **모호성을 탐지해 거부하는 정규(canonical) 검증기/안전 파서**다.

## 측정 환경
- 4 vCPU Xeon 2.30GHz, 15 GB RAM, rustc/cargo 1.97.0, go 1.24.7, node 22.23.5, python 3.13.18
- 모든 프로브는 고정 시드(`random.Random(1)` / 결정론적 케이스 테이블)라 제3자가 같은 수치를 재현 가능
- 오라클 파서는 전부 **별도 프로세스**로 분리(언어·구현 독립성 보장), 비교는 "비오류 파서 2개 이상이 서로 다른 멤버 집합을 내면 desync"

---

## 후보 1 — `tarsync` : TAR 헤더 체인 비모호성 검증기 + 안전 스트리밍 파서

### 1. 한 줄 정의 및 난제-도구 결합 구조
POSIX `pax`/GNU tar 헤더 체인의 **단일 해석(canonical interpretation)을 형식적으로 고정**하고, 그로부터 벗어나는 아카이브(= 파서마다 다른 멤버 목록을 내는 아카이브)를 거부하는 무의존성 Rust 크레이트.
- **난제 축**: "모든 적합 파서가 동일 멤버 열을 내는 tar 아카이브"의 형식 술어를 정의하고, 그 술어를 통과한 입력에 대해서는 desync가 발생하지 않음을 (차분 오라클 + 축소 모델 증명으로) 보장.
- **도구 축**: 한 바이트라도 모호하면 거부하는 `verify()` + 안전 스트리밍 리더. CI/패키지 레지스트리/AV 게이트웨이가 "스캐너가 본 것 = 추출기가 쓰는 것"을 보장하는 데 바로 쓰임.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- CVE-2025-62518 (astral-tokio-tar, PAX size override desync), CVE-2026-53655 (node-tar, PAX override가 중간 GNU long-name 헤더에 적용) 등 **2025–2026년에도 상용 tar 파서에서 헤더 desync가 반복 발생**. 각각은 개별 패치로 끝났고, **"적합 파서 공통 해석"을 형식화한 검증기는 없음**. ([CVE-2025-62518](https://osv.dev/vulnerability/CVE-2025-62518), [CVE-2026-53655](https://osv.dev/vulnerability/CVE-2026-53655))
- GNU tar 자체의 list vs extract desync 리포트(2026-03, de Angel Garcia)도 **표준 도구 하나 안에서조차** 해석이 갈림을 보임 — PoC는 있으나 체계적 퍼저·불변식 없음. ([GNU tar Desync](https://go.mail-archive.com/bug-tar@gnu.org/msg06608/GNU_tar_Desync.pdf))
- 즉 ZIP의 "My ZIP isn't your ZIP"에 해당하는 **tar판 체계적 차분 + 거부형 검증기**가 비어 있음.

### 3. Micro-PoC 실측 결과 (`research/track-b/tar-desync/`, 로그: `LOG.txt`)
문법 인식 헤더 체인 퍼저(`probe_tar.py`). 오라클 5종: **CPython tarfile · Go archive/tar · Rust tar-rs 0.4.46 · node-tar 8.1.5 · GNU tar 1.35 (`-t`)**. 각 아카이브 = `pre` 정상 + 변형 유닛 1개 + `post` 정상 + EOF 변종.

```
throughput archives/s: {'python': 13478, 'gnu': 349, 'go': 44866, 'rust': 89371, 'node': 17594}
archives=3000 desync=1000 (33.3%) distinct (shape, split) classes=24
```
대표 disagreement 클래스(발생 수):
```
167  csum signed=True          node | python+gnu+go      # 체크섬 부호 해석(서명/무부호) 차이
143  pax-then-gnuL             gnu+go+rust | python       # PAX size override가 중간 GNU long-name 헤더에 적용 (CVE-2026-53655류)
 81  pax-size ps!=hs           node | python              # PAX size vs ustar size 우선순위
 40  type3-nonzero-size        python | rust              # 특수 typeflag(문자/블록/FIFO)에 nonzero size → body 소비 여부 (CVE-2025-62518류)
```
- **5개 중 임의 2개를 뽑으면 1/3이 서로 다른 멤버 목록**을 보고. 생성·비교 포함 초당 수천 아카이브 탐색.
- 재현: `python3 probe_tar.py 3000` (NODE_PATH에 node-tar 설치 경로). 오라클 소스는 `oracles/{go,node,rust}/`.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify`)
- **G1 (soundness)**: 퍼저가 만든 N개 중 `tarsync::verify()`가 "OK"로 통과시킨 전부에 대해, 5개 오라클 중 비오류 파서들의 멤버 목록이 **완전 일치**. 위반 0건이어야 통과.
- **G2 (completeness 하한)**: 알려진 desync 클래스(csum-sign, pax-then-gnuL, pax-size, special-type-size) 대표 입력을 `verify()`가 **전부 거부**.
- **G3 (안전 파서 동치)**: `tarsync` 리더가 내는 멤버 목록 = canonical 해석. 100k 랜덤 입력에서 panic/UB 0 (fuzz-safe).
- 게이트는 전부 수초 내 판정(오라클 처리량 기준).

### 5. 핵심 반복 루프 설계 (토큰 집중 소모처)
`생성(문법 변형) → 5-오라클 차분 실행 → 신규 (shape, split) 클래스면 축소(delta-debug)해 코퍼스 등록 → verify()가 놓친 클래스면 거부 규칙 추가 → 재검증`. 루프의 중심 산출물은 **불변식 집합 + 축소된 반례 코퍼스**이고, 토큰은 "새 클래스 발견 → 규칙 보강 → 재퍼징" 사이클에 집중.

### 레드팀 4기준 자체 평가
| 기준 | 평가 |
|---|---|
| (1) 유명 OSS/논문이 한계까지 해결? | ✅ 빈틈 있음. CVE는 개별 패치뿐, "공통 해석 형식화 + 거부형 검증기"는 부재 |
| (2) 6일 자율 루프로 결실? | ✅ 오라클·퍼저·게이트 전부 당일 작동 확인(위 수치). 탐색공간 유한(헤더 필드 조합) |
| (3) 난제 결과 → 도구 경쟁력 직결? | ✅ "비모호성 증명"이 곧 `verify()`의 핵심 로직 |
| (4) AI 없이 5년+ 수요? | ✅ tar는 컨테이너·패키징·백업의 기반, 파서 혼동은 지속 위협 |

---

## 후보 2 — `zipcanon` : ZIP 단일 해석 검증기 (중앙 디렉터리 ↔ 로컬 헤더 ↔ EOCD 정합성)

### 1. 한 줄 정의 및 난제-도구 결합 구조
"어떤 적합 파서가 읽어도 같은 파일 집합을 내는 ZIP"의 술어를 고정하고, **스트리밍(로컬 헤더) 뷰와 중앙 디렉터리 뷰가 갈리는 아카이브를 거부**하는 무의존성 Rust 크레이트/단일 바이너리.
- **난제 축**: USENIX Security 2025 "My ZIP isn't your ZIP"가 정리한 14종 semantic gap을 **거부 술어**로 형식화.
- **도구 축**: `zipcanon::verify()` — AV 게이트웨이가 스캔한 내용과 추출기가 푸는 내용의 불일치(= 보안 우회)를 사전 차단. PyPI가 2025-08 휠에 도입한 ZIP 혼동 거부 규칙과 동일 문제를 **재사용 가능한 라이브러리**로.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- [USENIX Security '25 "My ZIP isn't your ZIP"](https://www.usenix.org/conference/usenixsecurity25/presentation/you): 19개 언어 50개 파서에서 14종(신규 10종) 모호성, CVE 3건(Go/LibreOffice/Spring Boot), Gmail 등 바운티. 하지만 공개물은 **차분 퍼저(ZipDiff)와 공격 구성**이며 **정규 검증 라이브러리는 없음**. ([ZipDiff](https://github.com/ouuan/ZipDiff))
- [PyPI 2025-08 wheel confusion 대응](https://blog.pypi.org/posts/2025-08-07-wheel-archive-confusion-attacks/): 5가지 거부 규칙을 **PyPI 서버 내부에만** 적용, 오픈소스 재사용 라이브러리로 공개 안 함.
- 빈틈 = **언어 독립 거부 규칙을 무의존성 크레이트 + 적합성 코퍼스로 묶은 것**이 없음.

### 3. Micro-PoC 실측 결과 (`research/track-b/zip-canon/`, 로그: `LOG.txt`)
`probe_zip.py`. 오라클 6종: **CD 기반 5종(CPython zipfile · Go archive/zip · Rust zip 2.6.1 · node yauzl 3.4.0 · Info-ZIP `unzip -Z1`) + 스트리밍 LFH 스캐너 1종**(AV가 보는 뷰).

```
throughput zips/s: {'cd-python': 65994, 'unzip': 308, 'cd-go': 70712, 'cd-rust': 138746, 'cd-yauzl': 3952, 'stream-lfh': 130444}
zips=2000 desync=1750 (87.5%) classes=7
```
7개 클래스 전부가 논문 taxonomy와 대응:
```
250  LFH!=CD-name          CD파서 5종=[EVIL] vs stream-lfh=[good]     # 스캐너와 추출기가 다른 파일을 봄
250  extra-LFH-not-in-CD   CD파서=[good] vs stream=[good,EVIL]        # CD에 없는 숨은 LFH
250  CD-entry-no-LFH       CD파서=[good,EVIL] vs stream=[good]
250  EOCD-in-comment       CD파서=[] vs stream=[good] vs unzip=Empty  # EOCD 위치 모호
250  prepended-junk        CD파서=[good] vs stream=[]                 # 선행 junk 폴리글롯
250  double-EOCD           CD파서=[] vs stream=[good] vs unzip=Empty
250  EOCD-count-mismatch   python+stream=[good,EVIL] vs rust+yauzl=[good]  # EOCD nrec vs 실제 CD 레코드 수
```
- **스트리밍 뷰 vs 중앙 디렉터리 뷰 불일치가 핵심 보안 갭** — "스캐너는 못 보는데 추출기는 푸는 파일"을 2000개 중 87.5%에서 재현.
- 재현: `python3 probe_zip.py 2000`.

### 4. 자동 판정 게이트 (`make verify`)
- **G1**: `zipcanon::verify()`가 OK로 통과시킨 입력은 6개 뷰(CD 5 + 스트리밍 1)가 **동일 파일 집합**. 위반 0.
- **G2**: 7개 클래스 대표 입력을 전부 거부.
- **G3**: 100k 랜덤/변형 입력에서 panic 0, 선형 시간(백트래킹 없음).

### 5. 핵심 반복 루프
`ZIP 구조 변형 생성 → 6-뷰 차분 → 신규 split 클래스 축소·등록 → 거부 규칙(불변식) 추가 → 재검증`. 토큰은 "CD/LFH/EOCD/Zip64/data-descriptor 조합 폭발을 어떤 최소 규칙 집합으로 전부 막는가"의 규칙 최소화에 집중.

### 레드팀 4기준 자체 평가
| 기준 | 평가 |
|---|---|
| (1) SOTA 한계? | ⚠️ 논문이 모호성 taxonomy는 완성 → 신규 발견 여지는 작음. 그러나 **거부형 재사용 라이브러리**는 공백 |
| (2) 6일 결실? | ✅ 퍼저·6오라클·게이트 당일 작동(87.5% 재현). 규칙 수렴이 핵심 작업 |
| (3) 난제→도구 직결? | ✅ taxonomy의 각 모호성이 곧 거부 규칙 |
| (4) 5년+ 수요? | ✅ ZIP은 jar/docx/apk/wheel의 기반, AV 우회는 상시 위협 |
→ **주의**: 난제의 "미개척성"은 tar보다 약함(논문이 이미 정리). 경쟁력은 "증명"보다 "무의존 거부 라이브러리 + 적합성 코퍼스"의 실용성에 있음.

---

## 후보 3 — `dotenv-canon` : .env 형식 정규 문법 + 적합성 스위트 + 무의존 파서

### 1. 한 줄 정의 및 난제-도구 결합 구조
**스펙이 사실상 없는 `.env` 포맷**에 대해 하나의 모호성 없는(unambiguous) 문법을 형식 정의하고, 주요 구현들이 서로 어디서 갈리는지 기계 검증 가능한 **적합성 코퍼스**로 고정한 뒤, 그 문법을 따르는 무의존성 Rust 파서를 제공.
- **난제 축**: "비모호 문법 정의 + 기존 파서들이 그 문법에서 벗어나는 지점의 체계적 규명" = Track B의 "스펙 형식 증명 + 기존 파서 실제 결함".
- **도구 축**: `dotenv-canon` — 어떤 런타임(Python/Node/Go/Rust/Docker Compose)에서 로드해도 **같은 키·값**을 보장. 설정 드리프트로 인한 사고를 차단.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **공식 스펙 부재**: 가장 진지한 시도인 [php-xdg/dotenv-spec](https://github.com/php-xdg/dotenv-spec)조차 star 5개 수준이고 구현 비교/적합성 결과가 없음. [env.dev 가이드](https://env.dev/guides/env-file-syntax)도 비공식.
- 구현마다 `${VAR}` 확장·따옴표·인라인 주석·이스케이프 처리가 제각각 — 아래 실측대로 **6개 구현이 11개 구문에서 갈림**. "언어 독립 적합성 스위트 + 정규 파서"는 공백.

### 3. Micro-PoC 실측 결과 (`research/track-b/dotenv-portable/`, 로그: `LOG.txt`)
`probe_env.py`. 오라클 6종: **python-dotenv 1.2.3 · npm dotenv 18.0.10 · Node 내장 `util.parseEnv` · Go godotenv 1.5.1 · Go compose-go 2.17.0 (Docker Compose) · Rust dotenvy 0.15.7**. 20개 구문 케이스.

```
throughput files/s: {'python-dotenv': 4939, 'go(x2)': 57046, 'node(x2)': 28879, 'dotenvy': 196390}
files=2000 desync=1100 (55.0%)  constructs-with-any-disagreement=11/20
```
대표 불일치(한 입력에 **최대 5가지 결과**):
```
unquoted-expand  A=${B}y  → xy (python/godotenv/compose/dotenvy) vs ${B}y (npm/util)   # 변수 확장 여부
escaped-dollar   A=\${B}  → \x / \${B} / ${B} / \x  (구현마다 4가지)
quote-then-garbage A="q"trail → {} / "q"trail / q / qtrail  (5가지)
inline-comment   B=2# tight → 2 (npm/util) vs 2# tight (나머지)
backtick         A=`cmd`  → cmd (npm/util strip) vs `cmd` (나머지)
utf8-bom         BOM+A=1  → util.parseEnv만 키에 BOM 잔류(﻿A)
colon-and-yaml   A: 1     → 무시(python/util) vs A=1 (나머지)
```
- **같은 `.env`를 Docker Compose로 읽을 때와 Node 앱으로 읽을 때 값이 달라짐**을 2000개 중 55%에서 재현.
- 재현: `python3 probe_env.py 2000`.

### 4. 자동 판정 게이트 (`make verify`)
- **G1**: `dotenv-canon`이 "정규 적합"으로 받아들인 입력은, 6개 구현 중 해당 구문을 지원하는 것들이 **같은 키·값**을 내거나, 아니면 정규 파서가 **모호로 거부**. "조용히 다른 값" 0건.
- **G2**: 11개 분기 구문의 대표 입력에 대해, 정규 문법이 명시한 유일 해석과 일치 + 비모호 거부 규칙 적용.
- **G3**: 적합성 코퍼스(.env + 기대 결과 JSON)가 언어 독립 — CI에서 각 구현을 코퍼스로 돌려 "스펙 준수율" 산출.

### 5. 핵심 반복 루프
`구문 변형 생성 → 6-구현 차분 → 신규 분기 구문 발견 시 정규 문법에 결정 추가(확장/따옴표/주석/이스케이프 규칙) → 코퍼스 + 파서 갱신 → 재검증`. 토큰은 "확장·따옴표·이스케이프의 상호작용을 모두 덮는 최소·무모호 문법" 설계와 코퍼스 확장에 집중.

### 레드팀 4기준 자체 평가
| 기준 | 평가 |
|---|---|
| (1) SOTA 한계? | ✅ 공식 스펙·적합성 스위트 사실상 부재(php-xdg 5 star) |
| (2) 6일 결실? | ✅ 6구현 오라클·퍼저 당일 작동(55% 재현). 구문 공간 유한 |
| (3) 난제→도구 직결? | ✅ "비모호 문법"이 곧 파서·적합성 스위트 |
| (4) 5년+ 수요? | ✅ .env는 12-factor 앱의 사실상 표준, 다언어 스택에서 상시 사용 |
→ **주의**: "난제" 강도는 tar/zip보다 수학적 깊이가 얕음(형식 증명보다 문법 설계+차분). 대신 **실용 수요와 6일 결실 가능성은 가장 높음**.

---

## 종합 (취합 스레드 전달용)
| 후보 | desync율(파서 수) | 난제 미개척성 | 6일 결실성 | 실용 수요 | 비고 |
|---|---|---|---|---|---|
| **1. tarsync** | 33.3% (5) | **높음** (tar판 체계 검증기 공백) | 높음 | 높음 | 2025–26 CVE 반복, 형식화 여지 큼 |
| **2. zipcanon** | **87.5%** (6) | 중 (논문이 taxonomy 완성) | 높음 | 높음 | 거부형 무의존 라이브러리는 공백 |
| **3. dotenv-canon** | 55% (6) | 낮음 (스펙 설계+차분) | **매우 높음** | **매우 높음** | 공식 스펙 자체가 없음 |

**Track B 추천 우선순위: tarsync > zipcanon ≈ dotenv-canon.** tarsync는 "미개척 난제(형식적 비모호성) + 반복되는 실제 CVE + 무의존 도구" 세 축이 가장 균형 있게 결합. zipcanon은 재현율이 압도적이나 난제 미개척성이 약하고, dotenv-canon은 실용성·결실성 최고이나 수학적 난도는 가장 낮음.
