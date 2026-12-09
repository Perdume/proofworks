# CANDIDATES-2.md: Phase 0 2차 발굴 (개발자 실무 수요 우선)

- 작성: 2026-12-08, 2차 발굴 스레드 ("실용적인 난제·도구 추가 발굴")
- 사용자 요청: "사람들에게 도움이 될법한 난제나 도구", "가능한 난제나 도구를 최대한으로 발굴", "개발쪽으로도 도움이 됐으면". 그래서 이번 라운드는 후보 수에 상한을 두지 않고, 레드팀을 통과한 후보는 모두 구현 대상으로 넘긴다. 1차와 같은 이중 조건(검증 가능한 결과 + 외부 의존성 0 도구)은 그대로 지킨다.
- 1차에서 이미 끝난 것(`tarsync`, `covarr`, `medianet`, `sortnet`)과 겹치는 후보는 뺐다.
- 실측 근거: [`research/round2/`](../research/round2/README.md). 원문 로그는 각 폴더의 `LOG.txt`.
- 환경: 4 vCPU Intel Xeon 2.3GHz (AVX2, AVX-512), 15 GB, rustc 1.97, Go 1.26, Node 22.23, Python 3.13, git 2.43, ripgrep 14.1, GNU patch 2.7.6, dpkg 1.22.6, bash 5.2, dash. IPv6 소켓 없음. npm, PyPI, Go 모듈 프록시, crates.io 모두 동작.

---

## 0. 결론: 생존 후보 5개 비교표

| 순위 | 후보 (crate) | 명성 축: 검증 가능한 결과 | 실용 축: 무의존 도구 | 재현된 핵심 실측 | 레드팀 (1)(2)(3)(4) | 6일 결실 전망 | 가장 큰 위험 |
|---|---|---|---|---|---|---|---|
| **1** | **`ignorespec`** | gitignore 의미론의 첫 공개 적합성 스펙과 테스트 스위트(정답 = git 자체), 주요 구현 5곳의 실제 불일치 규명 | git과 똑같이 판정하는 무의존 매처 + `why-ignored` 설명 CLI + WASM | git 대비 틀린 케이스: gitignore_parser 38.0%, sabhiram 15.9%, go-git 10.2%, Rust `ignore` API 4.4%, pathspec 3.6% (유효 패턴에 예외 14건). node-ignore 0%, ripgrep walker 0.1% | O O O O | 높음 | 중첩 `.gitignore`, `info/exclude`, `core.excludesFile` 계층까지 git과 맞추는 범위 |
| **2** | **`fastdate`** | Joffe 2025 64비트 그레고리력 알고리즘(저자: "형식 증명 없음, 전 범위 검사는 M4 Pro로 약 한 달")의 ±1.89조 년 전 범위 증명 인증서, 또는 반례. 같은 파이프라인으로 더 빠른 변형 탐색 | 무의존 `no_std` 날짜·시각 커널: days↔civil, RFC 3339·HTTP-date 포맷/엄격 파싱, 배치 SIMD | int32 일수 2^32개 전수 불일치 0 (9.7초), Hinnant 6.69 ns 대 Joffe 3.61 ns, RFC 3339 포맷 6.5 ns (jiff 22.2, chrono `to_rfc3339` 26.4, chrono `format()` 248.7) | O △ O O | 높음 (증명), 중간 (신기록 변형) | 128비트 곱 단계의 구간 분할 증명이 커질 수 있음 |
| **3** | **`cronspec`** | cronie(Vixie 계열) 기준 cron 적합성 스위트와 방언·DST 불일치 지도, 인기 라이브러리 실제 결함 | 방언(cronie, K8s/robfig, Quartz, GitHub Actions, AWS)별 next/prev 엔진 + "이 식은 X와 Y에서 다르게 돈다" 린트 + DST 정책 | croniter 7.0.0이 요일 `5-5`를 매일로 해석, robfig(K8s)가 요일 7을 거부(현실적 식 7.2%), DST 16개 시나리오 중 6개에서 4개 라이브러리 불일치, robfig는 서머타임 시작일 02:30 작업을 아예 건너뜀 | △ O O O | 높음 | `cronp`(무할당, 방언 타입)가 매칭은 이미 함. 차별점은 next/prev, DST, 스위트, 린트 |
| **4** | **`patchguard`** | 중복 문맥에서 diff 적용기가 "조용히 엉뚱한 곳에" 적용하는 비율의 재현 가능한 벤치마크, 유일 앵커 패치의 정확성 정리 | 모호하면 거부하는 unified diff 적용기 + 헝크마다 유일해질 때까지 문맥을 늘리는 생성기 (git 호환 형식) | 600개 drift 케이스 중 조용한 오적용: jsdiff fuzz=2 35.8%, GNU patch 29.5%, diffy 18.0%, git apply 17.7%, jsdiff fuzz=0 17.7% | △ O O O | 높음 | "알려진 동작"이라는 반론. 수치화와 해결책(유일 앵커)이 기여 |
| **5** | **`dotenv-canon`** | 스펙이 없는 `.env`의 비모호 문법과 6개 구현 불일치 지도 | 어느 런타임에서 읽어도 같은 값을 보장하는 무의존 파서 + 정규화 포매터 + 방언 린트 | 1차 프로브: 6개 구현(python-dotenv, npm dotenv, Node `util.parseEnv`, godotenv, compose-go, dotenvy) 2,000개 중 55.0% 불일치, 20개 구문 중 11개 분기 | O O △ O | 높음 | 명성 축이 가장 약함(수학적 난도 낮음) |

순위 기준은 1차와 같다. 두 축을 동시에 만족하는 정도와 6일 안에 게이트를 통과할 확률. `ignorespec`은 공개 요구(아래 출처)와 실측 결함이 모두 가장 뚜렷하고, `fastdate`는 명성 축이 가장 날카롭다(저자 스스로 증명이 없다고 밝힌 최신 알고리즘). `dotenv-canon`은 1차에서 "명성 축 약함"으로 예비 3위였는데, 이번 라운드는 사용자가 실무 효용을 우선했고 `ignorespec`과 같은 범주(널리 쓰이는 포맷의 해석 불일치 규명)라서 일관성을 위해 살렸다.

---

## 1. 후보 15개와 레드팀 판정

레드팀 기준: (1) 유명 OSS·논문이 이미 한계까지 해결했나 (O = 빈틈 있음) (2) 6일 자율 루프로 결실 가능한가 (3) 난제 결과가 도구 경쟁력으로 직결되나 (4) AI 없이 5년 이상 쓰일 수요층이 있나.

| 트랙 | 후보 | 프로브 | (1) | (2) | (3) | (4) | 판정 | 결정적 이유 |
|---|---|---|---|---|---|---|---|---|
| A | A1 `fastdate` 날짜 알고리즘 증명 + RFC 3339 커널 | 있음 | O | △ | O | O | **생존 (2위)** | Joffe 알고리즘은 표본 검증뿐. Rust 포맷터는 6.5 ns 대비 3.4~38배 느림 |
| A | A2 터미널 문자 폭(wcwidth) 표 | 없음 | X | O | △ | O | 탈락 | 정답이 터미널마다 다르고 `ucs-detect`가 이미 실측 표를 공개. Rust `unicode-width`가 사실상 표준 |
| A | A3 LSP용 UTF-16 줄·열 인덱스 | 없음 | X | O | X | O | 탈락 | `line-index`(rust-analyzer) 등 성숙. 증명할 난제가 없음 |
| B | B1 `ignorespec` gitignore 적합성 | 있음 | O | O | O | O | **생존 (1위)** | Nesbitt(2026-02)가 "적합성 스위트나 호환 표를 찾지 못했다"며 CommonMark식 스펙을 제안. 실측 결함 5곳 |
| B | B2 `cronspec` cron 적합성 + 방언·DST | 있음 | △ | O | O | O | **생존 (3위)** | 매칭은 `cronp`·`croner`가 하지만 스위트, DST 정책, 방언 간 린트는 없음. croniter·robfig 실제 결함 |
| B | B3 `dotenv-canon` (1차 예비 3위) | 1차 | O | O | △ | O | **생존 (5위)** | 1차 판정 유지하되 실무 우선 방침에 따라 승격 |
| B | B4 `shellquote` 셸 인용 왕복 검증 | 있음 | X | O | △ | O | 탈락 | Rust `shlex`, `shell-quote`, Python `shlex.quote`, npm `shell-quote`가 3,014개 전부 통과. 결함은 go-shellquote(`#` 69건)와 Rust `shell-words`(`{q,z}`)뿐이라 업스트림 보고감 |
| B | B5 `ssrfguard` SSRF 호스트 판정 | 있음 | X | O | △ | O | 탈락 | 연결 시점 필터(`ssrf-req-filter`, `request-filtering-agent`, Rust `reqwest-ssrf-guard`)가 정답 구조이고 실측 36/36 차단. 문자열 판정 결함은 이미 CVE가 붙은 `ip`, `private-ip`에 몰림 |
| B | B6 YAML 1.1/1.2 스칼라 해석 린트 | 없음 | X | O | △ | O | 탈락 | `yamllint`의 `truthy`, `octal-values` 규칙이 이미 Norway 문제를 잡음 |
| C | C1 `patchguard` 모호성 거부 패치 적용 | 있음 | △ | O | O | O | **생존 (4위)** | git apply, GNU patch, jsdiff, diffy 모두 유일성 검사 옵션이 없음 |
| C | C2 정확 반올림 부동소수 합 | 없음 | X | O | △ | △ | 탈락 | crates.io에 `xsum`, `bitrep`, `primase-exactsum`, `fsum`. Python `math.fsum` |
| C | C3 JSON 정규화(RFC 8785 JCS) 차분 | 없음 | △ | O | O | X | 탈락 | 서명 파이프라인 외 수요가 좁음. 다음 라운드 후보로 보류 |
| D | D1 `verscmp` 생태계별 버전 비교 적합성 | 있음 | X | O | △ | O | 탈락 | Debian·PEP 440·SemVer 12,000쌍에서 Trivy, osv-scalibr, uv, Masterminds, x/mod 불일치 0. 이미 포화 |
| D | D2 그룹 순환 편성(social golfer) | 없음 | △ | △ | O | △ | 탈락 (보류) | 교사·행사 수요는 크지만 사용자가 요청한 개발자 실무와 거리가 멀다 |
| D | D3 키워드 완전 해시 탐색 | 없음 | X | O | △ | △ | 탈락 | `phf`, gperf, PtrHash가 포화. 신기록의 의미가 약함 |

### 1.1 탈락 후보에서 나온 결함 (업스트림 보고 후보, 원문은 `research/round2/rejected/`)
- go-shellquote `Join("#")`이 `#`를 인용하지 않아 셸이 주석으로 읽고 인자가 사라진다 (3,014개 중 69개, bash와 dash 모두).
- Rust `shell-words` 1.1.1 `quote("{q,z}")`가 인용 없이 나와 bash에서 인자 2개로 확장된다 (POSIX sh에서는 문제없음).
- npm `shescape` 3.0.2는 `\r`과 줄바꿈을 지우거나 공백으로 바꾼다. 문서에 적힌 의도된 손실이라 결함이 아니다.
- npm `ip` 2.0.1 `isPublic()`은 `0`, `0.0.0.0`, `127.1` 류 110개 내부 주소 표기를 공개로 본다(CVE-2024-29415 계열, 고쳐지지 않음). `private-ip` 3.0.2는 `0:0:0:0:0:0:0:1`, `0:0:0:0:0:ffff:127.0.0.1` 등 확장형 IPv6 51개를 공개로 본다. 신규 여부는 CVE-2025-8020 범위와 대조가 필요하다.
- Python `ipaddress`는 우회 0이지만 `0x7f.1` 같은 95개를 "IP 아님"으로 돌려주고, glibc는 이것을 내부 주소로 연결한다. 호출 코드가 이 경우를 호스트명으로 넘기면 우회가 된다.
- 버전 비교에서 Rust `semver`의 `Ord`가 빌드 메타데이터까지 비교해 node-semver와 2쌍이 다르다. 문서화된 의도이고 `cmp_precedence`는 일치한다.

---

## 2. 생존 후보 상세

공통 규약은 1차와 같다. 각 crate의 `make verify`는 4 vCPU 60초 안의 빠른 게이트, 오래 걸리는 검사는 `make verify-full`. `cargo tree -e normal -p <crate>`는 자기 자신 한 줄(외부 의존성 0), `#![forbid(unsafe_code)]`가 기본이고 SIMD처럼 꼭 필요한 `unsafe`는 모듈 하나에 격리하고 스칼라 레퍼런스와 차분 테스트를 붙인다. 외부 오라클(git, croniter, chrono 등)은 crate 의존성이 아니라 `research/<crate>/` 스크립트가 만든 고정 기대값 파일로만 들어온다.

### 2.1 [1위] `ignorespec`: gitignore 적합성 스펙 + git과 똑같은 무의존 매처

**1) 한 줄 정의와 난제-도구 결합 구조**
gitignore는 git, ripgrep, fd, Docker, npm, prettier, eslint, VS Code, Cargo가 모두 쓰는 포맷인데 형식 스펙이 없다. git 소스(`dir.c`, `wildmatch.c`)의 의미론을 CommonMark처럼 "규칙 + 예시" 스펙으로 쓰고, 예시의 기대값을 실제 git이 낸 결과로 고정한 적합성 스위트를 만든다. 이 스위트를 100% 통과하는 무의존 매처가 도구다. 스위트와 차분 하네스가 곧 다른 구현의 결함 탐지기라서, 난제(정확한 의미론 규명)와 도구(정확한 매처)가 같은 산출물이다.

**2) 레드팀 통과 근거**
- Andrew Nesbitt, ["The many flavors of ignore files"](https://nesbitt.io/2026/02/12/the-many-flavors-of-ignore-files) (2026-02-12): 적합성 스위트나 호환 표를 찾지 못했다고 쓰고, CommonMark를 본뜬 레벨별 스펙과 공용 테스트 스위트를 제안했다. git의 `t3070-wildmatch.sh`는 패턴 매칭만 덮고 계층·앵커·디렉터리 의미는 덮지 않는다고 지적한다. 이번 후보가 그 제안의 실행이다.
- 실측 결함(아래)이 널리 쓰이는 구현에 있다. go-git은 Go 도구들의 기본 git 라이브러리, pathspec은 black 등 파이썬 도구가 쓰는 라이브러리, `ignore`는 ripgrep의 crate다.
- 경쟁: gitoxide의 `gix-ignore`가 git 기준 테스트를 갖췄지만 의존성이 많고 언어 중립 스위트가 아니다. crates.io의 `gitignored`, `ignored`는 소규모다.

**3) Micro-PoC 실측과 병목** (`research/round2/ignorespec/LOG.txt`)
- 생성기: 패턴 조각(`*`, `?`, `**`, `[ab]`, `[!a]`, `[a-]`, `\*`, `\ `, `#a`, `!a`, 후행 공백, 앵커 `/`, 디렉터리 `/`, 부정 `!`) 1~4줄과 파일 4~10개짜리 트리 3,000개. 정답은 실제 디렉터리에 파일을 만들고 `git ls-files -o -i --exclude-standard`로 얻었다(초당 약 150케이스).

| 구현 | 틀린 케이스 | 예외 | 틀린 파일 판정 |
|---|---:|---:|---:|
| node-ignore 7.x | 0 (0.0%) | 0 | 0 |
| ripgrep 14.1.0 실제 walker (1,500개) | 1 (0.1%) | 0 | `a\  ` 패턴 |
| pathspec 1.1.1 `GitIgnoreSpec` | 109 (3.6%) | 14 | 126 |
| pathspec `gitwildmatch` | 97 (3.2%) | 14 | 124 |
| Rust `ignore` 0.4.35 `matched_path_or_any_parents` | 133 (4.4%) | 0 | 200 |
| go-git v5.19.4 gitignore | 305 (10.2%) | 0 | 681 |
| sabhiram/go-gitignore | 478 (15.9%) | 0 | 1,080 |
| gitignore_parser 0.1.13 | 1,141 (38.0%) | 186 | 1,594 |
| moby patternmatcher (`.dockerignore`, 의도적으로 다른 방언) | 1,568 (52.3%) | 0 | 2,435 |

- 대표 최소 사례: pathspec은 `a\  `(이스케이프 공백 + 후행 공백, git에서 유효)에 `GitIgnorePatternError`를 던진다. go-git은 `[!a]`, `[a-]`, `/**`에서 git과 다르다. Rust `ignore`의 `matched_path_or_any_parents`는 `*/`, `**/`가 루트의 파일(`ba`, `#a`)까지 무시한다(ripgrep walker는 정상). gitignore_parser는 `a\ /`(디렉터리 전용)가 파일 `a `를 무시한다.
- 처리량: Go 44만 케이스/초, Rust 4만, node 3만, Python 1.8만. 병목은 git 정답 생성(초당 150)이라 루프에서는 정답을 캐시하고 새 클래스만 git에 묻는다.

**4) 6일 루프 자동 판정 게이트 (`make verify`)**
1. 위생: 외부 의존성 0, `no_std` + `alloc`, `forbid(unsafe_code)`, `wasm32-unknown-unknown` 빌드.
2. 적합성 스위트: `spec/cases/*.txt`(패턴, 트리, git이 낸 무시 집합) 전부 통과. 스위트는 git 2.43 이상이 낸 값이고, `verify-full`은 설치된 git으로 다시 만들어 기대값이 그대로인지 확인한다.
3. 차분: 고정 시드 2,000개 캐시 케이스에서 불일치 0 (빠른 게이트), `verify-full`은 새 시드 20,000개를 git과 직접 비교해 불일치 0.
4. 계층: 중첩 `.gitignore`, `.git/info/exclude`, `core.excludesFile`, 상위 디렉터리 제외 시 재포함 불가 규칙을 덮는 케이스 묶음 통과.
5. 결함 장부: `FINDINGS.md`의 각 항목(go-git, pathspec, `ignore` API, sabhiram, gitignore_parser)이 고정 버전, 최소 재현, git 출력과 함께 있고 `verify-full`이 다시 재현.
6. 성능: 리눅스 커널 `.gitignore` 묶음 × 경로 10만 개 판정이 `ignore` crate의 `Gitignore` 이상 속도.

**5) 토큰 집중 반복 루프**
문법 인식 생성(와일드매치 기능 × 앵커 × 디렉터리 전용 × 부정 × 이스케이프 × 중첩 파일) → git 정답 → 7개 구현 차분 → 새 불일치 클래스면 델타 최소화 → 스펙 문단과 예시 추가 → 매처 수정 → 스위트 재실행. 토큰은 git의 실제 의미를 사람이 읽을 수 있는 규칙 목록으로 적는 일과 그 규칙의 경계 예시 설계에 집중한다.

---

### 2.2 [2위] `fastdate`: Joffe 64비트 날짜 알고리즘의 전 범위 증명 + 무의존 날짜·시각 커널

**1) 한 줄 정의와 난제-도구 결합 구조**
Ben Joffe의 ["A Very Fast 64-Bit Date Algorithm"](https://benjoffe.com/fast-date-64)(2025)은 곱셈 4번으로 일수를 연·월·일로 바꾸고 Neri–Schneider보다 38~44% 빠르다고 보고한다. 저자는 ±1.89조 년 범위가 맞다고 주장하지만 형식 증명이 없고, 전 범위 검사는 M4 Pro로 약 한 달이 걸려 일부 구간만 표본 검증했다고 밝힌다. 각 곱셈-시프트 단계를 Neri–Schneider의 유클리드 아핀 함수 정리([arXiv 2102.06959](https://arxiv.org/pdf/2102.06959))로 정확한 바닥 나눗셈과 같다고 보이고, 단계 사이 도달 가능 구간을 정확한 정수 구간 연산으로 추적하는 증명 인증서를 만든다. 독립 검사기가 수 초 안에 인증서를 다시 확인한다. 같은 파이프라인으로 상수와 시프트를 바꾼 더 빠른 변형도 찾아 증명한다. 증명된 커널이 그대로 날짜·시각 포맷/파싱 crate의 핵심이다.

**2) 레드팀 통과 근거**
- 명성 축: 공개 최신 알고리즘에 증명이 없다는 것을 저자가 직접 적었다. 증명이든 반례든 그대로 검증 가능한 결과다.
- 실용 축: Rust의 RFC 3339 포맷은 jiff 22.2 ns, chrono `to_rfc3339()` 26.4 ns, chrono `format()` 248.7 ns다(아래). 로그, 직렬화, CSV·JSON 내보내기, Arrow 문자열 변환이 모두 이 경로를 탄다.
- 경쟁: `rfc3339-fast`(SIMD 파싱·포맷, serde 선택 의존)가 있어 도구 축은 (1) △다. 차별점은 증명된 변환 커널, `no_std` 무의존, HTTP-date와 엄격 파서, 배치 API다. Joffe 페이지가 소개한 Rust 구현 `fasttime`도 확인 대상이다.

**3) Micro-PoC 실측과 병목** (`research/fastdate/LOG_round2.txt`, 구현 후 `research/fastdate/`로 옮김)
- int32 전 범위(2^32개 일수, 약 ±1,170만 년) Hinnant 레퍼런스와 전수 비교: 불일치 0, 4스레드 9.7초.
- 주장 범위(±6.9×10^14일)에서 2,000만 개 표본: 불일치 0.
- 속도: Hinnant 6.69 ns/날짜, Joffe 3.61 ns/날짜 (1.85배).
- Rust RFC 3339 포맷(5×10^6개): Joffe + 두 자리 숫자 표 6.5 ns, jiff 22.2, chrono `to_rfc3339` 26.4, humantime 41.5, chrono `format()` 248.7. 1900~2200년 10^6개에서 chrono와 바이트 단위 불일치 0.
- 병목: 전 범위 전수는 이 머신에서 약 4일(1.4×10^15회 ÷ 4×10^9회/초)이라 불가능하다. 그래서 증명은 구간 분할과 아핀 함수 정리로 해야 한다. 특히 `ypt`, `bump`, `shift` 단계는 하위 64비트(`low`)의 도달 구간이 4년 주기 잔차별로 나뉘는 점을 써야 한다.

**4) 6일 루프 자동 판정 게이트 (`make verify`)**
1. 위생: 외부 의존성 0, `no_std`, wasm32 빌드, SIMD `unsafe`는 한 모듈에만.
2. 증명 인증서: `proofs/joffe64.cert`를 crate 안의 독립 검사기(`cargo run --release --bin check-cert`)가 10초 안에 확인. 검사기는 인증서의 각 구간에 대해 아핀 함수 오차 조건을 u128/u256 정수로 다시 계산한다.
3. 전수: i32 일수 전 범위를 내장 Hinnant 레퍼런스와 비교 (4스레드 15초 이내). `verify-full`은 ±2^40 구간 전수.
4. 포맷·파싱 적합성: RFC 3339 ABNF 유효/무효 코퍼스(윤초 `:60`, 소문자 `t`/`z`, 오프셋 `-00:00`, 소수 초 9자리 초과 등)와 IMF-fixdate 코퍼스 100%. 왕복(format → parse) 10^7개 불일치 0.
5. 차분: `research/fastdate/`의 chrono·jiff 하네스가 만든 기대값 10^6개와 바이트 단위 일치.
6. 성능: 스칼라 포맷 8 ns 이하, 파싱 10 ns 이하, AVX2 배치 포맷이 스칼라의 3배 이상.
7. 기록: "더 빠른 변형" 태그는 같은 머신에서 Joffe 대비 측정 우위가 있고 인증서가 통과할 때만.

**5) 토큰 집중 반복 루프**
단계별 정리 적용 → 구간 분할 → 인증서 생성 → 검사기 확인 → 실패 구간은 더 잘게 나누거나 반례 후보로 전수 → 통과하면 상수·시프트 공간에서 곱셈 수와 지연을 줄이는 변형 탐색(z3 비트벡터로 작은 폭 동치 확인 후 같은 인증서 파이프라인) → 벤치. 토큰은 증명 분해 설계와 변형 탐색 공간 설계에 집중한다.

---

### 2.3 [3위] `cronspec`: cron 적합성 스위트 + 방언·DST 린트 + 무의존 엔진

**1) 한 줄 정의와 난제-도구 결합 구조**
cron 식은 crontab, Kubernetes CronJob(robfig/cron), GitHub Actions, AWS EventBridge, Celery·Airflow(croniter), Node 스케줄러가 모두 쓰지만 같은 식이 구현마다 다르게 돈다. cronie 소스(`entry.c`의 `get_range`, `cron.c`의 DOM/DOW 규칙과 시각 변경 처리)를 기준 의미론으로 삼아 "식 × 시작 시각 → 다음 발화 시각들" 적합성 스위트를 만들고, 방언별 차이와 DST 정책을 표로 고정한다. 도구는 방언별 next/prev 계산 엔진과 "이 식은 crontab과 K8s에서 다르게 돈다", "서머타임 시작일에 이 작업은 건너뛰어진다" 같은 린트다.

**2) 레드팀 통과 근거**
- 실측 결함: croniter 7.0.0(Airflow 2.x 등이 씀)이 요일 `5-5`, `1-1,3` 같은 단일 값 범위를 `*`로 해석해 매일 실행한다. robfig/cron v3.0.1(Kubernetes CronJob)은 요일 7(일요일)을 거부하고, `timeZone`을 쓴 서머타임 시작일에 02:30 작업을 건너뛴다(다른 3개는 03:00 또는 03:30에 실행). 가을 반복 시간에는 croniter와 robfig가 01:30 작업을 두 번, cron-parser와 croner는 한 번 실행한다.
- 알려진 함정의 체계화: `*/n`이 DOM/DOW에 있을 때 AND/OR가 바뀌는 cronie 규칙([crontab.guru cron bug](https://crontab.guru/cron-bug.html))을 구현마다 다르게 따른다. 무작위 식 2,000개에서 robfig 43.9%, croniter 48.2%가 cronie 규칙과 다르다.
- 경쟁: [`cronp`](https://github.com/al8n/cronp)는 방언을 타입으로 나눈 무할당 매처지만 "시계도 달력 계산도 없다"고 밝혀 next/prev와 DST가 없다. `croner`(Rust)는 next를 계산하지만 DST 정책과 방언 간 린트, 언어 중립 스위트가 없다. 그래서 (1) △.

**3) Micro-PoC 실측과 병목** (`research/round2/cronspec/LOG.txt`, `dst/LOG.txt`)
- 기준: cronie master의 파싱(`*`, `*/s`, `n`, `n-m`, `n-m/s`, 요일 0~7, `x-0`은 `x-7`)과 매칭(DOM이나 DOW가 `*`로 시작하면 AND, 아니면 OR)을 옮긴 레퍼런스. 2026-01-01 UTC부터 다음 12회.

| 구현 | 현실적 식 1,600개 불일치 | 무작위 식 2,000개 불일치 | 처리량 (식/초) |
|---|---:|---:|---:|
| cron-parser 5.10.7 | 0 | 76.4% (유효 식 거부 1,373) | 1,724 |
| croner 11.1.0 (JS) | 0 | 26.6% | 2,726 |
| croner 5.0.1 (Rust) | 0 | 57.7% | 83,524 |
| gronx 1.20 (Go) | 0 | 4.0% | 3,909 |
| croniter 7.0.0 | **1.0%** (`5-5` 결함) | 48.2% | 1,640 |
| robfig/cron v3.0.1 | **7.2%** (요일 7 거부) | 43.9% | 43,245 |
| saffron, Rust `cron` | 49~50% | 71~87% | 13~24만 |

  saffron과 Rust `cron`은 일요일 = 1 방언이라 결함이 아니라 방언 차이로 분류한다. 무작위 식 불일치의 대부분은 `3-22,*`처럼 드문 문법이라 결함 주장은 현실적 식에서 나온 것만 한다.
- DST(America/New_York 2026 전환, 16개 시나리오): 하네스 산물 2개를 빼면 6개에서 4개 라이브러리가 서로 다르다.
- 병목: 레퍼런스가 소스 판독 기반이다. cronie를 직접 빌드해 `cronnext`로 대조하려 했으나 이 환경에서 빌드 단계가 막혀, 구현 단계에서 cronie 파서 소스를 독립 하네스로 옮겨 재확인한다.

**4) 6일 루프 자동 판정 게이트 (`make verify`)**
1. 위생: 외부 의존성 0, `no_std` + `alloc`(시간대는 POSIX TZ 문자열 내장 파서, 선택적으로 `/usr/share/zoneinfo` TZif 읽기), wasm32 빌드.
2. 적합성 스위트: `suite/<dialect>/*.txt`(식, 시작 시각, 기대 발화 12회) 전부 통과. 기대값은 레퍼런스 모델이 내고 분 단위 전수 열거기로 교차 확인한 값.
3. 전수 오라클: 무작위 식 2,000개에서 엔진의 next()가 8년 분 단위 전수 열거와 일치 (`verify-full` 2만 개).
4. DST: 5개 시간대 × 전환 2회 × 정책(cronie, skip, once) 전 시나리오가 정책 정의표와 일치.
5. 린트: `cronspec lint`가 낸 "방언 X와 Y가 다르다" 주장 각각이 `research/cronspec/`에서 실제 라이브러리를 돌린 기록과 일치.
6. 결함 장부: croniter `N-N`, robfig 요일 7, robfig DST 건너뜀을 고정 버전 최소 재현으로 `FINDINGS.md`에 두고 `verify-full`이 재현.

**5) 토큰 집중 반복 루프**
식 생성(현실적 모양 + 문법 경계) → 레퍼런스 모델과 6개 구현 → 불일치 분류(결함 / 방언 / 문서화된 확장) → 린트 규칙과 스위트 갱신 → 엔진 수정. 토큰은 방언별 의미 차이를 규칙으로 정확히 적는 일과 DST 정책 정의에 집중한다.

---

### 2.4 [4위] `patchguard`: 모호하면 거부하는 diff 적용기와 유일 앵커 생성기

**1) 한 줄 정의와 난제-도구 결합 구조**
unified diff 헝크의 문맥이 파일 안에서 여러 곳과 맞으면, 기존 적용기는 줄 번호에 가까운 쪽을 골라 조용히 적용한다. 같은 코드 블록이 반복되는 파일(보일러플레이트, 테스트, 설정)에서 다른 변경이 끼면 엉뚱한 복사본이 고쳐진다. `patchguard`는 (a) 헝크마다 기준 파일에서 정확히 한 곳과만 맞을 때까지 문맥을 늘리는 생성기와 (b) 모든 후보 위치를 찾아 둘 이상이면 거부하고 진단을 내는 적용기다. 명성 축은 "조용한 오적용" 벤치마크와, 유일 앵커 패치는 앵커 영역을 보존하는 모든 drift에서 정확하거나 거부한다는 정리(작은 모델 전수 + 구성적 증명)다.

**2) 레드팀 통과 근거**
- git apply, GNU patch, jsdiff, diffy, patch-ng 어느 것도 문맥 유일성 검사 옵션이 없다(실측에서 모두 조용한 오적용 발생).
- AI 코딩 도구가 diff를 대량으로 적용하는 지금 수요가 크다. 검색·치환 방식 편집기(예: 고유 문자열을 요구하는 편집 도구)는 같은 통찰을 다른 형식으로 쓰지만, 표준 unified diff 쪽에는 그런 보장이 없다.
- (1) △ 이유: 오프셋·퍼즈 동작 자체는 알려져 있다. 기여는 수치화, 재현 가능한 벤치, 표준 형식을 유지한 해결책이다.

**3) Micro-PoC 실측과 병목** (`research/round2/patchguard/LOG.txt`)
- 6줄 블록이 2~4개 반복되는 파일에서 한 복사본을 고친 diff를 만들고, 기준 파일에 무관한 줄 삽입(1~3회)과 다른 복사본 삭제(50%)를 섞은 600케이스.

| 적용기 | 정확 | 거부 | 조용한 오적용 |
|---|---:|---:|---:|
| GNU patch 2.7.6 | 416 | 7 | **177 (29.5%)** |
| git apply 2.43 | 279 | 215 | **106 (17.7%)** |
| jsdiff `applyPatch` fuzz=0 | 279 | 215 | **106 (17.7%)** |
| jsdiff `applyPatch` fuzz=2 | 377 | 8 | **215 (35.8%)** |
| Rust diffy | 277 | 215 | **108 (18.0%)** |
| python patch-ng 1.19.1 | 96 | 499 | 5 (0.8%) |

- 병목: 유일성 판정은 롤링 해시나 접미사 배열로 파일 길이에 선형이라 성능 병목은 없다. 어려운 부분은 "거부"를 줄이면서 오적용 0을 지키는 앵커 설계(함수 머리 줄, 들여쓰기 경계)다.

**4) 6일 루프 자동 판정 게이트 (`make verify`)**
1. 위생: 외부 의존성 0, `forbid(unsafe_code)`, wasm32 빌드.
2. 오적용 0: drift 벤치(고정 시드 2,000개)에서 조용한 오적용 0, 정확 적용 수는 git apply 이상.
3. 호환: 모호하지 않은 케이스(이 저장소의 실제 커밋 diff + 생성 케이스)에서 결과가 git apply와 바이트 단위 100% 일치.
4. 생성기: `patchguard diff`가 낸 패치는 git apply와 GNU patch로도 적용되고(표준 형식), 모든 헝크가 기준 파일에서 유일하게 맞음을 검사기가 확인.
5. 속성 퍼징: 무작위 편집 10^5개에서 apply(diff(A, B), A) == B, drift된 A′에서 조용한 오적용 0.
6. 정리: 줄 6개 이하 알파벳 3개 파일의 작은 모델 전수 검사로 유일 앵커 정리를 확인.

**5) 토큰 집중 반복 루프**
drift 생성기 확장(삽입, 삭제, 이동, 반복 블록 수, 공백 변경) → 6개 적용기 벤치 → 오적용·거부 사례 분류 → 앵커 규칙과 진단 개선 → 벤치 재실행. 토큰은 거부를 줄이는 안전한 앵커 규칙 설계에 집중한다.

**구현 현황 (2026-12-09)**: `crates/patchguard`로 구현. 게이트 1, 3~6과 게이트 2의 오적용 0은 통과했다. 게이트 2의 "정확 적용 수 ≥ git apply"는 프로브 계열에서만 충족했고(242 대 241), 혼합 계열에서는 683 대 808로 미달이다(넓어진 문맥이 근처 편집에 걸려 거부). 수치는 `research/round2/README.md`의 구현 결과 절과 `crates/patchguard/bench/BENCH.md`에 있다.

---

### 2.5 [5위] `dotenv-canon`: .env 비모호 문법 + 적합성 스위트 + 무의존 파서

**1) 한 줄 정의와 난제-도구 결합 구조**
스펙이 없는 `.env` 포맷에 비모호 문법을 정의하고, 6개 구현(python-dotenv, npm dotenv, Node `util.parseEnv`, godotenv, compose-go, dotenvy)이 어디서 갈리는지 적합성 코퍼스로 고정한다. 도구는 그 문법의 무의존 파서, 어떤 `.env`든 6개 구현이 같게 읽는 형태로 바꾸는 정규화 포매터, "이 줄은 Docker Compose와 Node에서 다른 값이 된다" 린트다.

**2) 레드팀 통과 근거**
- 1차 트랙 B 보고(`research/track-b/REPORT.md` 후보 3): 공식 스펙 부재. 가장 진지한 시도인 php-xdg/dotenv-spec도 구현 비교가 없다.
- 실무 효용이 가장 직접적이다. 같은 `.env`를 Compose와 Node 앱이 다르게 읽는 일이 2,000개 중 55%에서 재현된다.
- (3) △ 이유: 명성 축이 "포맷 해석 불일치 규명"뿐이라 수학적 난도는 낮다. 1차에서 예비 3위였던 이유 그대로다.

**3) Micro-PoC 실측과 병목** (`research/track-b/dotenv-portable/LOG.txt`, 1차 실측)
- 2,000개 중 1,100개(55.0%) 불일치, 20개 구문 중 11개 분기. 한 입력에 최대 5가지 결과(`A="q"trail`).
- 처리량(파일/초): python-dotenv 4,939, Go 57,046, node 28,879, dotenvy 196,390.
- 대표 분기: `A=${B}y` 확장 여부, `A=\${B}` 4가지 결과, `B=2# tight` 인라인 주석, 백틱 따옴표, BOM이 키에 남는 `util.parseEnv`, `A: 1` YAML식 줄.

**4) 6일 루프 자동 판정 게이트 (`make verify`)**
1. 위생: 외부 의존성 0, `no_std` + `alloc`, wasm32 빌드.
2. 정규 적합 입력에서 "조용히 다른 값" 0: 파서가 받아들인 입력은 해당 구문을 지원하는 구현들이 모두 같은 키·값을 내거나, 파서가 모호로 거부.
3. 11개 분기 구문의 대표 입력이 스펙의 유일 해석과 일치.
4. 정규화 포매터: 출력 파일을 6개 구현이 모두 같은 키·값으로 읽음(`research/` 하네스 기록과 대조).
5. 언어 중립 코퍼스(`.env` + 기대 JSON)로 각 구현의 준수율 표를 자동 생성.

**5) 토큰 집중 반복 루프**
구문 변형 생성 → 6개 구현 차분 → 새 분기 구문이면 문법 결정 추가 → 코퍼스와 파서 갱신 → 재검증. 토큰은 확장·따옴표·주석·이스케이프 상호작용을 모두 덮는 최소 비모호 문법 설계에 집중한다.

---

## 3. 구현 배치

레드팀을 통과한 5개 모두를 사용자 선택 없이 구현한다(프로젝트 지침 §4). 후보마다 스레드 하나로 병렬 진행한다.

| 후보 | crate | 프로브 위치 | 구현 브랜치 | 시작 자산 |
|---|---|---|---|---|
| ignorespec | `crates/ignorespec/` | `research/round2/ignorespec/` → `research/ignorespec/` | `claude/ignorespec-core` | 3,000개 git 정답 케이스 생성기, 7개 구현 하네스 |
| fastdate | `crates/fastdate/` | `research/round2/fastdate/` → `research/fastdate/` | `claude/fastdate-core` | Joffe·Hinnant C++ 전수 검증기, Rust 포맷 벤치 |
| cronspec | `crates/cronspec/` | `research/round2/cronspec/` → `research/cronspec/` | `claude/cronspec-core` | cronie 규칙 레퍼런스, 8개 구현 하네스, DST 하네스 |
| patchguard | `crates/patchguard/` | `research/round2/patchguard/` → `research/patchguard/` | `claude/patchguard-core` | drift 벤치 생성기, 6개 적용기 하네스 |
| dotenv-canon | `crates/dotenv-canon/` | `research/track-b/dotenv-portable/` → `research/dotenv-canon/` | `claude/dotenv-canon-core` | 6개 구현 오라클, 20개 구문 케이스 |

## 4. 다음 라운드 후보 (3차 발굴 씨앗)

사용자가 사용량이 다할 때까지 발굴과 제작을 이어 가라고 했으므로, 이번에 프로브하지 못한 개발자 실무 후보를 다음 라운드 입력으로 남긴다.
- 컨테이너 이미지 참조(`registry/name:tag@digest`) 해석 불일치: distribution/reference(Go, containerd·Docker 기준) 대 Python·Rust·JS 파서. 허용 목록 우회와 직결.
- 글롭 의미론(minimatch, picomatch, globset, Python `pathlib`, Go `doublestar`, bash globstar)과 CODEOWNERS: `ignorespec`의 패턴 계층 확장.
- 버전 범위 번역(npm 범위 ↔ Cargo 요구사항 ↔ PEP 440 지정자 ↔ OSV 범위): 비교는 포화였지만 범위 의미 번역은 미측정.
- JSON 정규화(RFC 8785) 구현 차분: 서명 파이프라인용.
- HTTP 쿠키·`Content-Disposition` 파일명 파싱 차분.
- Windows 명령줄 인용(BatBadBut 계열): Windows 오라클이 없어 이 환경에서는 막힘.
