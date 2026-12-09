# CANDIDATES-3.md: Phase 0 3차 발굴

- 작성: 2026-12-09, 2차와 같은 발굴 스레드. 입력은 `CANDIDATES-2.md` §4의 씨앗과, 프로브 도중 새로 잡은 후보(serde_json의 실수 포맷 알고리즘).
- 원칙은 2차와 같다. 개발자 실무 수요 우선, 후보 수 상한 없음, 레드팀 통과 후보는 모두 구현으로 넘긴다.
- 실측 근거: `research/round3/` (각 폴더 `LOG.txt`). 오라클 설치는 `research/round2/README.md`와 같고, 이번에 추가로 쓴 패키지는 npm `canonicalize json-canonicalize picomatch micromatch minimatch`, PyPI `node-semver semantic_version jcs canonicaljson docker`, Go `distribution/reference go-containerregistry gowebpki/jcs cyberphone/json-canonicalization`, crates `nodejs-semver serde_jcs oci-spec zmij ryu half`다.

## 0. 결론

| 후보 | 판정 | 한 줄 근거 |
|---|---|---|
| **`floatproof`** Żmij(serde_json의 실수→문자열 알고리즘) 전 범위 정확성 증명 + 최단 f16/bf16/FP8 포맷터 | **생존** | 저자가 "증명 있는 알고리즘 중 이전 1위보다 68% 빠르다"고만 쓰고 Żmij 자체의 증명은 없다. 10억 개 무작위 + 경계 650만 개에서 ryu와 불일치 0. Rust `half`는 f16 값의 80.9%, bf16의 97.6%를 최단보다 길게 출력 |
| `globspec` bash 기준 글롭 적합성 | **ignorespec에 합류** | picomatch·micromatch가 기본값에서 POSIX `[!a]` 부정을 지원하지 않아(5.4% 불일치) `[!a]`가 `a`에 맞는다. minimatch 2.8%. 패턴 엔진이 gitignore와 같아 별도 crate보다 `ignorespec`의 글롭 계층으로 넣는 편이 낫다 |
| `npmrange` npm 범위 의미 적합성 | 탈락 | 실무형 범위 8,000쌍에서 Python node-semver 포트, Trivy, Rust nodejs-semver 모두 판정 불일치 0. 결함은 Trivy의 하이픈 범위 전면 거부와 nodejs-semver의 `>X` 같은 가장자리뿐 |
| `imgref` 컨테이너 이미지 참조 해석 | 보류 | 레지스트리가 갈리는 경우는 밑줄 도메인(`reg_x.io/f`) 23건뿐이고, 이 경우 기준 구현(distribution/reference)부터 빈 도메인을 돌려준다. docker-py의 태그+다이제스트 오파싱 129건은 업스트림 보고감 |
| `jcs` RFC 8785 JSON 정규화 차분 | 탈락 | 정식 JCS 구현 4종(npm json-canonicalize, Python jcs, Go gowebpki/jcs, Rust serde_jcs)이 3,000개 문서에서 바이트 단위 불일치 0 |

## 1. [생존] `floatproof`: Żmij 정확성 증명 + 검증된 저정밀도 실수 포맷터

**1) 한 줄 정의와 난제-도구 결합 구조**
serde_json 1.0.157은 실수 출력을 `zmij` 1.0.23(Victor Zverovich의 Żmij를 dtolnay가 옮긴 것)에 맡긴다. Żmij는 Schubfach에 Xiang JunBo의 최적화를 더해 192비트 곱 한 번으로 최단 자릿수를 낸다. 저자의 소개 글([vitaut.net, 2025](https://vitaut.net/posts/2025/faster-dtoa/))은 Dragonbox를 "증명이 있는 알고리즘 중 이전 1위"라고 부를 뿐 Żmij의 증명은 내놓지 않았고, Rust 포트의 검증은 실행마다 바뀌는 무작위 f64 1억 개를 ryu와 비교하는 테스트([tests/ryu_comparison.rs](https://docs.rs/crate/zmij/latest/source/tests/ryu_comparison.rs))다.
`floatproof`는 Ryu 논문의 방식대로, 지수 2,046개마다 잘린 10의 거듭제곱 근사와 128비트 절단이 만드는 오차가 반올림 결정(`round_up`, `round_down`, 마지막 자리)을 뒤집을 수 있는 가수가 존재하는지 모듈러 최소·최대(min-max Euclid)로 판정해 인증서로 남긴다. 결과는 "모든 유한 f64에서 Żmij 출력 = 최단 왕복 + 짝수 쪽 동률 규칙" 증명이거나 구체적 반례다. 같은 기계가 "최악 가수" 코퍼스를 만들어, 다른 포맷터(yy, xjb, 표준 라이브러리) 작성자가 CI에서 돌리는 검사 도구가 된다. 도구 축의 두 번째 산출물은 Rust 생태계에 빠진 f16, bf16, FP8(E4M3, E5M2) 최단 포맷터로, 비트 패턴이 2^16 이하라 전수 증명이 쉽다.

**2) 레드팀 통과 근거**
- (1) O: Żmij의 증명은 공개되지 않았다. serde_json은 crates.io에서 가장 많이 내려받는 crate 축이라 파급이 크다.
  - **정정(구현 중 확인)**: C++ zmij 저장소에는 2026-08-25부터 binary64 정칙 경로의 Lean 증명(`test/Zmij.lean`, `extra_shift = 9`)이 있다. serde_json이 쓰는 Rust 포트 zmij 1.0.23은 `extra_shift = 6` 상수와 f32·비정규·2의 거듭제곱 경로를 가져 그 증명이 덮지 않는다. floatproof 인증서는 이 Rust 포트 전체를 덮는다. 자세한 내용은 `research/floatproof/REPORT.md`.
- (2) △: 지수별 조건 유도가 코드 경로(정규/비정규, 32비트 경로, 짝수 처리, `fractional == 1<<62` 특례)마다 필요하다. 막히면 f32 경로 전수 증명, 최악 가수 코퍼스, 부분 증명으로 결실을 낸다.
- (3) △: 증명 기계가 곧 검사 도구(코퍼스 + 판정기)다. 포맷 자체는 zmij가 이미 무의존이라, 도구 경쟁력은 저정밀도 포맷터와 검사 도구에서 나온다.
- (4) O: JSON, 로그, 설정 직렬화는 계속 쓰인다. ML 쪽 f16/bf16 출력 수요도 크다(`half`는 candle, burn, image 등이 쓴다).

**3) Micro-PoC 실측과 병목** (`research/round3/floatproof/LOG.txt`)
- zmij 대 ryu: 지수별 최저·최고 가수 512개씩(209만 개) 0.2초, `k×10^p` 근처 ±3 ulp(438만 개) 0.7초, 무작위 비트 패턴 10억 개 124초. 불일치 0.
- 같은 세션의 이전 실행: Rust 표준 `format!("{:e}")`는 무작위 2억 개 중 50,144개(0.025%)에서 ryu·zmij와 마지막 자리가 다르다. 예: 2^-25 = 2.98023223876953125e-8은 17자리 후보 두 개의 정확히 가운데라 ryu·zmij는 짝수(…312), 표준은 올림(…313)을 고른다. 둘 다 왕복은 된다. serde_json 출력과 `format!("{}")`이 마지막 자리에서 다를 수 있다는 상호운용 관찰이다.
- `half` 2.7.1 Display, 2^16 비트 패턴 전수: 왕복 실패 0, 최단보다 긴 출력 f16 51,338개(유한값의 80.9%), bf16 63,696개(97.6%). 예: f16 최소 비정규수 `0x0001`을 `0.000000059604645`로 출력하지만 f16으로 왕복하는 최단 표기는 1자리(`6e-8`)다.
- 병목: 무작위 검사는 초당 약 800만 개라 2^64 전수는 불가능하다. 지수당 가수 2^52개를 모듈러 구조로 한꺼번에 다루는 증명이 필요하다.

**4) 6일 루프 자동 판정 게이트 (`make verify`)**
1. 위생: 외부 의존성 0, `no_std`, wasm32 빌드, `forbid(unsafe_code)`.
2. 인증서: `proofs/zmij_f64.cert`를 crate 안의 독립 검사기가 정수 연산만으로 30초 안에 확인. 인증서는 지수마다 최악 여유(margin)와 그 가수를 담는다.
3. 최악 가수 코퍼스: 지수마다 결정 경계에 가장 가까운 가수들(코퍼스 파일)에서 crate 안의 큰 정수 기반 최단 레퍼런스와 zmij 출력이 같다(zmij 비교는 `research/floatproof/` 하네스, crate 게이트는 레퍼런스 자기 일관성).
4. 저정밀도 포맷터: f16, bf16, E4M3, E5M2 전 비트 패턴에서 최단성, 왕복, 짝수 동률 규칙을 큰 정수 레퍼런스와 대조해 불일치 0.
5. f32 경로: 2^32 전수를 레퍼런스와 대조(`verify-full`, 4스레드).
6. 성능: f16 포맷 10 ns 이하.

**5) 토큰 집중 반복 루프**
코드 경로 하나를 골라 정확한 수학식으로 옮김 → 오차 항 유도 → 지수별 min-max Euclid로 위험 가수 탐색 → 위험 가수가 나오면 큰 정수 레퍼런스로 실제 오류인지 확인(오류면 반례 보고, 아니면 경계를 더 정밀하게) → 인증서 갱신 → 검사기 재실행. 토큰은 오차 유도와 경로별 조건 설계에 집중한다.

## 2. [ignorespec 합류] 글롭 계층

`research/round3/globspec/LOG.txt`: bash 5.2(globstar, nullglob)를 정답으로 1,500개 (패턴, 트리)를 비교했다.

| 구현 | 불일치 | 주요 원인 |
|---|---:|---|
| Python `glob.glob(recursive=True)` | 0 (0.0%) | 괄호 확장만 하네스가 대신 펼침 |
| minimatch 11.0.12 | 42 (2.8%) | `x/**`가 디렉터리 `x` 자신을 포함하지 않음 |
| picomatch 4.0.7, micromatch 4.0.8 | 81 (5.4%) | 기본값에서 `[!a]`를 `(?:\[!a\]|[!a])`로 컴파일. `{posix: true}`일 때만 POSIX 부정 |

picomatch는 fast-glob, chokidar, vite 등의 기반이라 `[!a]`를 쓴 설정이 bash와 반대로 동작한다. 이 결과는 `ignorespec`의 패턴 계층(글롭 레벨) 적합성 스위트로 넣는다.

## 3. 탈락·보류 근거

- **npmrange**: 무작위 문법 6,000쌍에서는 Masterminds(176/22, 의도된 프리릴리스 규칙 차이), semantic_version NpmSpec(23 + 거부 278), Rust nodejs-semver(`>X`를 참으로, `=x.x || >=1` 오판, 거부 141)가 다르지만, 권고문·package.json 모양 8,000쌍에서는 판정 불일치가 0이다. Trivy의 go-npm-version은 하이픈 범위(`1.2.3 - 2.0.0`) 448쌍을 모두 거부하는데, GitHub 권고문은 `>= a, < b` 형식이라 실제 영향은 작다.
- **imgref**: distribution/reference 기준 452개 유효 참조 중 다른 레지스트리로 가는 경우는 23건이고 모두 밑줄 도메인이다. go-containerregistry는 태그와 다이제스트가 함께 오면 태그를 버리지만 Docker도 다이제스트로 당기므로 같은 이미지다. docker-py는 다이제스트가 붙으면 태그를 경로에 붙여 버리는 오파싱이 129건 있다. 명성 축이 약해 보류한다.
- **jcs**: 4개 JCS 구현 불일치 0. RFC 저자의 Go 구현은 최상위 스칼라를 거부(의도된 동작)하고, Python canonicaljson은 Matrix 형식이라 비교 대상이 아니다.

## 4. 구현 배치

| 후보 | crate | 프로브 위치 | 구현 브랜치 |
|---|---|---|---|
| floatproof | `crates/floatproof/` | `research/round3/floatproof/` → `research/floatproof/` | `claude/floatproof-core` |
| globspec | `crates/ignorespec/`의 글롭 계층 | `research/round3/globspec/` | ignorespec 스레드가 이어서 |

## 5. 4차 라운드 씨앗

- 다른 무증명 고속 알고리즘: yyjson의 `yy` 실수 포맷, xjb, jeaiii 정수 포맷, 고속 UTF-8·Base64 SIMD 커널의 검증 상태 조사.
- HTTP 쿠키, `Content-Disposition` 파일명, `multipart/form-data` 경계 파싱 차분.
- `.editorconfig`, CODEOWNERS(GitHub·GitLab) 패턴 의미론: `ignorespec` 확장 후보.
- SQL 식별자·문자열 인용(Postgres, MySQL, SQLite) 왕복 검증: 셸 인용과 같은 방법론.
