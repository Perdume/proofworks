# AI 에이전트용 MCP·skill 2회차 선정 (2026-12-09)

1회차([SELECTION.md](SELECTION.md))의 B1~B5·K1~K6이 모두 진행 중이다. 사용자 지시("사용량이 다할 때까지
반복", "스레드는 최대한 나눠서")에 따라 2회차 후보를 발굴하고, **엔진·MCP 도구·skill을 각각 다른
스레드로** 잘게 나눈 브리프를 둔다. 공통 규약은 1회차 §4(mcpserve API, devfacts 배치, skill 형식은
[skills/README.md](../../skills/README.md))를 그대로 따른다.

## 1. 2회차 판단 기준 (1회차와 같음, 하나 추가)

1. AI가 추측으로 자주 틀리는 질문인가.
2. 정답을 내는 실제 프로그램(오라클)을 이 컨테이너에서 돌릴 수 있는가. 2회차 시점 환경 실측:
   네트워크 열림(pypi, npm registry, raw.githubusercontent.com, unicode.org 응답 200), Go·Java·Ruby·PHP·Perl·
   cmake·g++·Docker 클라이언트 있음, Node 22.23(ICU 78, Unicode 17), Python 3.13(unicodedata 15.1, PyYAML 6.0.3,
   packaging 26.3), Playwright Chromium 있음, npm 내장 `minimatch`·`picomatch`·`semver`·`ignore-walk`.
3. 기존 MCP·skill과 비교해 더 낫거나 없는가.
4. **(추가) 토큰을 아끼는가.** AI가 5,000줄짜리 lockfile diff나 YAML을 직접 읽는 대신 도구가 10줄로 요약하면
   비용과 오류가 같이 준다.

## 2. 조사 결과

| 영역 | 기존 것 | 한계 | 판단 |
|---|---|---|---|
| glob 매칭 | [glob-pattern-tester MCP](https://vinkius.com/client/claude-code/connect/glob-pattern-tester-mcp), [glob tester(웹)](https://flaviocopes.com/tools/glob-tester/) | 방언 하나(주로 minimatch). `.dockerignore`(Go), GitHub Actions `paths`, gitignore, Python `pathlib`, bash가 같은 패턴을 다르게 읽는 것을 보여 주지 않는다 | **만든다** (방언별 판정 + 불일치) |
| 문자열 길이 | [string-length-server](https://github.com/jacksteamdev/string-length-server)(단위 미표기), [twitter-mcp-server count_tweet_characters](https://glama.ai/mcp/servers/serima/twitter-mcp-server/tools/count_tweet_characters)(twitter-text 가중 길이), [charactercounter-mcp](https://www.pkgstats.com/pkg:@wagnergpnc/charactercounter-mcp) | UTF-8 바이트·UTF-16 단위·코드 포인트·자소 클러스터·표시 폭을 한 번에 주지 않고, SMS 분할·CP949 바이트·DB 컬럼 의미(MySQL utf8mb4 vs SQL Server nvarchar)는 없다. LLM은 글자 수를 셀 수 없다 | **만든다** (비개발자 수요도 큼: 문자 메시지, 공공 시스템 바이트 제한) |
| CORS | 실서버에 요청을 보내 헤더를 보는 도구([cors_test](https://glama.ai/mcp/servers/operantlabs/operant-mcp/tools/cors_test), [dossier_cors](https://glama.ai/mcp/servers/hikmahtech/drwhome/tools/dossier_cors), [cors-checker](https://policylayer.com/tools/ia-qa-api/cors-checker)), 웹 디버거 | 배포 전(로컬 설정, 프레임워크 코드)에는 못 쓰고, 브라우저가 **왜** 막는지 Fetch 표준 단계로 설명하지 않는다 | **만든다** (요청·응답 헤더만으로 브라우저 판정 재현, Chromium 대조) |
| lockfile 변경 | [dep-diff-mcp](https://raw.githubusercontent.com/DigiCatalyst-Systems/dep-diff-mcp/HEAD/README.md)(패키지명+버전 입력, 온라인, lockfile 미파싱), [lockdiff](https://github.com/sulthonzh/lockdiff), [lockvet](https://pkg.go.dev/github.com/matteo-sung/lockvet@v0.4.5), [diff-lockfiles](https://www.npmjs.com/package/diff-lockfiles) | 오프라인 lockfile 자체 diff는 일부 있으나 생태계가 좁고, `resolved` URL이 레지스트리 밖으로 바뀌거나 버전은 같은데 integrity만 바뀐 경우(lockfile 주입 공격) 같은 보안 신호, 전이 의존성 중복 증가는 다루지 않는다 | **만든다** (토큰 절약 + 보안 신호) |
| YAML | yamllint `truthy` 규칙, 블로그 글([Norway problem](https://hn.jakechampion.name/reader/https://lab174.com/blog/202601-yaml-norway/), [YAML document from hell](https://ruuda.nl/2023/the-yaml-document-from-hell)) | 리더별(PyYAML·go-yaml v2/v3·js-yaml·Kubernetes·Compose) 실제 해석 차이를 판정하는 도구는 못 찾았다 | **만든다** (proofkit 계열 불일치 엔진) |
| GitHub Actions | 표현식: [gha-expression-proof](https://docs.rs/crate/gha-expression-proof/latest/source/README.md), [actionlint](https://www.github.com/rhysd/actionlint/blob/main/docs/checks.md); 매트릭스: [ghmatrix(웹)](https://stevenli-phoenix.github.io/toolbox/ghmatrix.html) | 표현식은 이미 있다. 매트릭스 include/exclude와 `paths`/`branches` 필터는 웹 도구·문서뿐 | **매트릭스·필터만** 만든다(3순위) |
| PEP 440 범위·wheel 태그 | `packaging`(Python 라이브러리) | AI가 Python 없이 판정할 무의존 도구가 없고, `~=`·`==1.*`·프리릴리스·로컬 버전(`+cu121`)에서 자주 틀린다 | **만든다** |
| 셸 인용 | 없음(일반 셸 skill들은 규칙을 글로만 설명) | `ssh host "…"`, `sh -c`, CI YAML 안 명령처럼 중첩 인용에서 AI가 자주 깨뜨린다 | **skill만** 만든다 (proofkit `sh` 사용) |

빼는 것: 표현식 평가기(기존 것 충분), 정규식 방언 비교(가치는 크나 엔진 규모가 커서 4회차 이후로), 범용 JSON
Schema 검증(ajv 등 충분).

## 3. 공통 규약 (2회차 엔진 크레이트)

- 위치·형식은 저장소 관례 그대로: `crates/<name>/`(README, Makefile의 `verify`(60초 이내)·`verify-full`,
  외부 의존성 0, 가능하면 `no_std`+`alloc`과 wasm32 빌드, `#![forbid(unsafe_code)]`), 연구·오라클 스크립트는
  `research/<name>/`.
- 오라클: 실제 구현으로 만든 코퍼스를 커밋하고 `scripts/oracle-drift.sh`·`scripts/oracle-pins.env`에 등록해
  `make oracle-drift.<crate>`가 재생성·비교하게 한다(npm은 `package.json`+lock, Go는 `go.mod`+`go.sum`, PyPI는
  `requirements.txt` `==` 고정).
- CLI는 GAPS.md §G5 규약(도움말 stdout·종료 0, 오류 `<이름>: <메시지>` + `Try '<이름> --help'.`, 종료 0/1/2,
  `--json`은 입력당 JSON 한 줄). "CLI 사용법 통일" 스레드의 공용 CLI 코드와 `cli-conformance` 검사가 main에
  있으면 그것을 쓴다.
- 루트 README 크레이트 표에 한 줄, PR 제목은 `<crate>: ...`.
- devfacts 도구 스레드는 1회차 §4.2 배치를 따르고 새 모듈 파일(`src/tools/<group>.rs`) 하나만 추가한다.
- skill 스레드는 skills/README.md "Writing a skill here"를 따른다.
- 비공개 결함 기록(`/mnt/project-files/`의 `*private*`, `PRIVATE-*`, `private-issues/`)은 공개 저장소로 옮기지 않는다.
  새로 찾은 보안성 결함은 공개 FINDINGS에 쓰기 전에 사용자 판단을 받는다(코디네이터에게 보고).

## 4. 스레드 브리프

표기: **E** 엔진 크레이트, **M** devfacts 도구, **S** skill, **R** 조사. "선행"이 main에 병합된 뒤 시작한다.

### 묶음 G. glob 방언

#### G1 (E) `globdiff` 골격 + JS·git 계열 방언 — 선행 없음
- **목표**: "이 패턴이 이 경로와 맞나"를 도구별로 정확히 답하는 무의존 엔진과 CLI `globdiff`.
  API: `matches(dialect, pattern, path, &Options) -> Result<bool, PatternError>`, `compare(pattern, path) -> Vec<(Dialect, Result<bool,_>)>`,
  패턴 목록 의미(뒤가 이김, `!` 부정)가 있는 방언은 `PatternList`로.
- **이 스레드의 방언**: minimatch(npm 내장 버전과 최신 10.x, 옵션 `dot`·`matchBase`·`nocase`), picomatch(jest·vite·fast-glob이 씀),
  bash(재사용: `ignorespec::glob`), gitignore(재사용: `ignorespec`), EditorConfig(재사용: `ecfg::matches`).
  방언마다 모듈 하나(`src/dialect/<name>.rs`)와 등록 표 하나로 나눠 G1b·G1c가 충돌 없이 붙게 한다.
- **오라클**: Node로 minimatch·picomatch를 버전 고정 설치해 패턴×경로 수만 건(생성 + 각 라이브러리 테스트 스위트의 사례)을 기록, bash는 `shopt -s globstar extglob` 실측, git은 `git check-ignore`.
- **산출**: 불일치 사례 표(`FINDINGS.md`, 예: `**/*.js`가 `a.js`를 bash globstar·minimatch·gitignore에서 각각 어떻게 보는지).
- 브랜치 `claude/globdiff-core`.

#### G1b (E) `globdiff` Python·Go·Docker 방언 — 선행 G1
- 방언: Python `fnmatch.fnmatchcase`, `pathlib.PurePath.match`(3.12 이전·이후 차이 포함)와 `full_match`(3.13), `glob.glob(recursive=True)`,
  Go `path.Match`/`filepath.Match`, `.dockerignore`(moby `patternmatcher`, BuildKit이 쓰는 버전).
- 오라클: Python 3.13 표준 라이브러리, Go 1.24 + `github.com/moby/patternmatcher` 버전 고정 `go.mod`.
- 브랜치 `claude/globdiff-python-go`.

#### G1c (E) `globdiff` GitHub 방언 — 선행 G1
- 방언: GitHub Actions `on.<push|pull_request>.paths`/`paths-ignore`/`branches`/`tags` 필터 패턴(공식 문서의 "Filter pattern cheat sheet" 사례 전부를 테스트로), CODEOWNERS(재사용: `codeowners`).
- 오라클이 GitHub 서버 안에 있어 직접 돌릴 수 없으므로 문서 사례를 기준으로 하고, 가능하면 이 저장소에서
  전용 브랜치(`oracle/gha-filters-*`)로 실제 push 이벤트를 일으켜 워크플로 실행 여부를 기록한다(사용자 저장소의 Actions 기록이 늘어나니 실행 횟수는 최소화하고 끝나면 브랜치 삭제).
- 브랜치 `claude/globdiff-github`.

#### G2 (M) devfacts `glob_match` — 선행 G1, B2
- {patterns[](순서 있음), paths[], dialects?[](기본: 전부), root?} → 경로마다 방언별 일치 여부와 결정한 패턴, 방언 간 불일치 요약.
  `file`(예: `.dockerignore`) 인자를 주면 파일 이름으로 방언을 고른다.
- 브랜치 `claude/devfacts-glob`.

#### G3 (S) `glob-dialects` — 선행 G1
- 트리거: `.dockerignore`·`.gitignore`·`.prettierignore`·`.eslintignore`·tsconfig `include`·jest `testMatch`·GitHub Actions `paths`·CODEOWNERS·`package.json` `files` 작성·디버깅, "이 패턴이 왜 안 맞아".
- 내용: 파일 → 방언 대응표(각 항목은 해당 도구 문서 링크 또는 실제 실행으로 확인), 대표 함정(`**` 의미, 앞 `/` 고정, `.dockerignore`의 `!` 순서, 점 파일), console 예시는 `globdiff`로.
- 브랜치 `claude/skills-glob-dialects`.

### 묶음 T. 텍스트 길이·표시 폭

#### T1 (E) `textmeasure` 핵심 — 선행 없음
- **목표**: 문자열 하나의 UTF-8 바이트, UTF-16 코드 단위(JS `.length`, HTML `maxlength`), 코드 포인트(Python `len`),
  확장 자소 클러스터(UAX #29, Unicode 17.0), 터미널 표시 폭(East Asian Width + 결합 문자 0폭, wcwidth 의미),
  보이지 않는 문자·방향 제어 문자·제어 문자 목록을 정확히 내는 무의존 엔진과 CLI `textmeasure`.
- **데이터**: unicode.org의 UCD 파일(GraphemeBreakProperty, emoji-data, EastAsianWidth, DerivedCoreProperties)로
  표를 생성하는 스크립트를 `research/textmeasure/`에 두고 생성된 표를 커밋한다(빌드 시 네트워크 없음).
- **오라클**: 자소 = 공식 `GraphemeBreakTest.txt` 전부 + Node 22 `Intl.Segmenter`(ICU 78) 대량 대조, 폭 = Python `wcwidth`(PyPI 고정)와 glibc `wcwidth`(C 프로브) 차이 기록.
- 브랜치 `claude/textmeasure-core`.

#### T2 (E) 유니코드 정규화 — 선행 없음
- NFC/NFD/NFKC/NFKD(UAX #15)와 "정규화하면 같아지나" 판정. 별도 크레이트 `unorm` 또는 T1 크레이트의 모듈(먼저 시작하는 쪽이 정하고 README에 적는다).
- 오라클: 공식 `NormalizationTest.txt` 전부(Unicode 17.0), Python `unicodedata`(15.1) 차이는 버전 차이로 기록.
- macOS 파일 이름(NFD)과 한글 자모 분리 문제를 README 예시로.
- 브랜치 `claude/unorm-core`.

#### T3 (E) 플랫폼별 길이 규칙 — 선행 T1
- X(Twitter) 가중 길이(twitter-text v3 설정: 가중치 범위, URL 23자, 이모지), SMS 분할(GSM 03.38 기본·확장 문자, UCS-2 전환, 160/153·70/67), 한국 레거시 바이트(CP949/EUC-KR, 표현 불가 문자 표시), DB 컬럼 의미(MySQL utf8mb4/utf8mb3 `VARCHAR(n)`, PostgreSQL `varchar(n)`, SQL Server `nvarchar(n)`의 UTF-16 쌍, Oracle `VARCHAR2(n BYTE|CHAR)`).
- 오라클: twitter-text npm 고정 설치, Python `cp949`/`euc_kr` 코덱, SMS는 3GPP TS 23.038 표 + 공개 계산기 라이브러리(npm 고정) 대조, DB는 Docker 데몬이 되면 실제 MySQL·PostgreSQL 컨테이너에 삽입해 확인(안 되면 문서 근거로 표시하고 "미검증" 명시).
- 브랜치 `claude/textmeasure-platforms`.

#### T4 (M) devfacts `text_measure` — 선행 T1, B2 (T3 병합 후 플랫폼 항목 추가)
- {text, targets?[]: x|sms|cp949|mysql_utf8mb4|postgres|sqlserver_nvarchar|oracle_byte…, limit?} → 단위별 길이, 대상별 길이와 한도 초과 여부, 한도 안으로 자르는 안전한 위치(자소 경계).
- 브랜치 `claude/devfacts-text`.

#### T5 (S) `text-length-limits` — 선행 T1 (T3 후 보강)
- 트리거: 입력 길이 검증 코드(`maxlength`, `.length`, `len`), DB 스키마 길이, 문자 메시지·트윗·제목 바이트 제한, "글자 수 세 줘", "몇 바이트야", 이모지·한글·결합 문자가 섞인 자르기.
- 원칙: 모델이 직접 세지 않는다. 항상 도구로 세고, 어떤 단위인지 말한다.
- 브랜치 `claude/skills-text-length`.

### 묶음 C. CORS

#### C1 (E) `corsguard` — 선행 없음
- **목표**: 요청(출처, 메서드, 헤더, credentials 모드, redirect 여부)과 응답 헤더만으로 브라우저가 (1) preflight를 보내는지,
  (2) preflight를 통과하는지, (3) 본 응답을 JS에 노출하는지, (4) 어떤 응답 헤더를 읽을 수 있는지를 Fetch 표준 단계 그대로 판정하고
  실패한 단계와 고칠 헤더를 알려 주는 엔진·CLI `corsguard`.
- 규칙 범위: CORS-safelisted 메서드·요청 헤더(값 제약, 128바이트 한도 포함), credentials와 `*` 금지, `Access-Control-Allow-Headers: *`가
  `Authorization`을 덮지 않음, Expose-Headers, Max-Age, `null` 출처, 리다이렉트, Private Network Access(Chrome 정책은 별도 표시).
- **오라클**: Playwright Chromium + 사례마다 헤더를 바꾸는 로컬 서버 두 개(다른 포트 = 다른 출처). 생성 사례 수천 건의 브라우저 결과(성공·콘솔 오류 문구)를 기록.
- 브랜치 `claude/corsguard-core`.

#### C2 (R) 프레임워크 CORS 미들웨어 실측 — 선행 없음
- Express `cors`, Starlette/FastAPI `CORSMiddleware`, Flask-CORS, django-cors-headers, Go `rs/cors`, Spring `@CrossOrigin`/`CorsConfiguration`, nginx `add_header` 관용구를 버전 고정 설치해, 설정×요청 표에 대해 실제 응답 헤더를 기록(`research/corsguard/frameworks/`). 예: credentials 허용 + `*` 설정을 각 프레임워크가 어떻게 바꾸는지.
- 결과는 C4 skill의 근거 자료. 브랜치 `claude/corsguard-frameworks`.

#### C3 (M) devfacts `cors_check` — 선행 C1, B2
- {origin, url, method, request_headers{}, credentials, response_headers{}, preflight_response_headers?{}} → 단계별 판정, 실패 단계, 고칠 헤더, 브라우저 콘솔에 나올 오류 요지.
- 브랜치 `claude/devfacts-cors`.

#### C4 (S) `cors-debugging` — 선행 C1 (C2 후 보강)
- 트리거: "CORS 에러", "blocked by CORS policy", preflight 실패, 쿠키가 안 실려 감, 커스텀 헤더를 못 읽음.
- 절차: 브라우저 오류 문구 → 단계 → `corsguard`로 현재 헤더 판정 → 프레임워크별 수정(C2 실측표) → 다시 판정. `*`로 덮는 수정, 프록시 우회 권고를 기본으로 하지 않는다.
- 브랜치 `claude/skills-cors`.

### 묶음 L. lockfile 변경 요약

#### L1 (E) `lockdiff` 골격 + npm — 선행 없음
- **목표**: 두 lockfile(변경 전·후)을 받아 패키지 단위 변화(추가·제거·버전 변경과 semver 분류, 중복 버전 증감, 직접/전이 구분)와
  **보안 신호**(같은 버전인데 `integrity` 변경, `resolved`가 레지스트리 밖 호스트·git·tarball URL로 변경, 설치 스크립트 플래그 신규 등장)를
  짧게 내는 엔진·CLI `lockdiff`. 형식별 파서는 모듈 하나씩(L2·L3가 붙는다).
- 이 스레드: `package-lock.json` v1/v2/v3, `npm-shrinkwrap.json`. semver 분류는 `semverreq`/`verdiff` 재사용.
- **오라클**: 인기 저장소 수십 곳의 실제 lockfile 이력(GitHub에서 받음)으로 `npm ls --all --json --package-lock-only` 결과와 패키지 집합 비교.
- 브랜치 `claude/lockdiff-core`.

#### L2 (E) `lockdiff` yarn·pnpm — 선행 L1
- `yarn.lock` v1, Yarn Berry(`__metadata`), `pnpm-lock.yaml` v6~v9(YAML: Y1 파서가 main에 있으면 그것, 없으면 pnpm lockfile에 필요한 부분집합만).
- 오라클: corepack의 yarn·pnpm으로 `--frozen-lockfile` 해석 결과 대조. 브랜치 `claude/lockdiff-yarn-pnpm`.

#### L3 (E) `lockdiff` Cargo·Python·Go — 선행 L1
- `Cargo.lock`(`tomlguard` 재사용), `poetry.lock`, `uv.lock`, `pdm.lock`, 해시 고정 `requirements.txt`, `go.sum`/`go.mod`.
- 오라클: `cargo metadata`, `uv`(PyPI 고정), `go mod graph`. 브랜치 `claude/lockdiff-cargo-python-go`.

#### L4 (M) devfacts `lockfile_diff` — 선행 L1, B2
- {root?, path, base_ref?(git 기준, 기본 `HEAD`)} 또는 {before, after, format?} → 요약, 변경 목록(상위 N개+총수), 보안 신호. `git show <ref>:<path>`로 이전 판을 읽는다(쓰기 없음).
- 브랜치 `claude/devfacts-lockfile`.

#### L5 (S) `dependency-update-review` — 선행 L1 (L4 후 보강)
- 트리거: Dependabot·Renovate PR 리뷰, "이 lockfile 변경 괜찮아?", 의존성 업그레이드 PR.
- 절차: lockfile 원문을 읽지 말고 `lockdiff`로 요약 → 메이저 변경·새 전이 의존성·보안 신호만 깊게 → 각 메이저 변경의 공식 changelog 링크 → 결론.
- 브랜치 `claude/skills-dependency-review`.

### 묶음 Y. YAML 리더 차이

#### Y1 (E) `yamlguard` 파서 — 선행 없음
- **목표**: YAML 1.2 이벤트·노드 파서(블록·흐름, 앵커·별칭, 태그, 여러 줄 스칼라, 다중 문서), 무의존·no_std.
- **오라클**: 공식 [yaml-test-suite](https://github.com/yaml/yaml-test-suite) 특정 커밋 고정, 전 사례의 이벤트 스트림 일치율을 게이트로(목표 100%, 못 맞춘 사례는 목록으로 명시). 별칭 폭탄(billion laughs) 한도.
- 브랜치 `claude/yamlguard-parser`.

#### Y2 (E) `yamlguard` 리더 모델·불일치 — 선행 Y1
- 스칼라 해석 모델: YAML 1.1 계열(PyYAML, go-yaml v2, Ruby Psych, SnakeYAML 1.x), 1.2 core 계열(js-yaml 4, go-yaml v3, eemeli/yaml, ruamel), Kubernetes(`sigs.k8s.io/yaml`), Docker Compose(`compose-go`), GitHub Actions 워크플로 파서는 문서 근거.
- 탐지: Norway(`no`/`off`/`y`), 8진수(`010`, `0o10`), 60진수(`1:30`), 버전처럼 보이는 실수(`1.10`), 타임스탬프, null 표기, `<<` 병합 키, 중복 키, 최상위 `on:` 키가 `true`가 되는 1.1 리더.
- 오라클: PyYAML 6.0.3(설치됨), js-yaml·yaml(npm 고정), go-yaml v2/v3·sigs.k8s.io/yaml·compose-go(go.mod 고정), Psych(Ruby), SnakeYAML(jar 고정).
- 브랜치 `claude/yamlguard-readers`.

#### Y3 (S) `yaml-pitfalls` — 선행 Y2
- 트리거: Kubernetes 매니페스트·Compose·GitHub Actions·Ansible·Helm values 작성, "왜 이 값이 false/숫자가 돼".
- 절차: 어떤 리더가 읽는지 확인 → `yamlguard`로 판정 → 따옴표 등 모든 리더가 같게 읽는 표기로 수정.
- 브랜치 `claude/skills-yaml-pitfalls`.

#### Y4 (통합, proofkit 스레드에 전달) `proofkit check yaml`·`scan` YAML 지원 — 선행 Y2
- 새 스레드가 아니라 proofkit 스레드 작업으로 넘긴다(그 스레드의 `check`/`scan` 범위).

### 묶음 P. Python 패키징

#### P1 (E) PEP 440 지정자 — 선행 없음
- `~=`, `==1.*`, `!=`, `<=`, `>=`, `===`, 지정자 집합, 프리릴리스 포함 규칙(`prereleases` 기본 동작), 로컬 버전(`+cu121`), epoch.
  `verdiff`에 이미 PEP 440 모듈이 있으니 거기에 `SpecifierSet`을 추가하는 것이 기본안(verdiff를 고치는 다른 스레드가 있으면 조율).
  proofkit 스레드가 보고한 빈틈(post/dev/pre 구분 미노출, `1.2.3-post.1` 위험 미탐지)도 함께 고친다.
- 오라클: `packaging` 26.3(설치됨, PyPI 고정)으로 수만 건 대조. 브랜치 `claude/verdiff-pep440-specifiers`.

#### P2 (E) wheel 태그 호환 `wheeltags` — 선행 없음
- wheel 파일 이름 파싱, 인터프리터·플랫폼(manylinux glibc 버전, musllinux, macOS 버전·아키텍처·universal2, Windows)에 맞는 태그 우선순위 목록, "이 wheel이 이 환경에 설치되나, 아니면 왜 안 되나".
- 오라클: `packaging.tags`의 명시 인자 함수들(`cpython_tags`, `compatible_tags`, `mac_platforms`, manylinux 목록)과 pip `--dry-run --platform --python-version --only-binary`. 브랜치 `claude/wheeltags-core`.

#### P3 (M) devfacts `python_requirement_check`·`wheel_compat` — 선행 P1(·P2), B2
- 브랜치 `claude/devfacts-python`. K6 `version-ranges` skill에 PEP 440 절 추가는 이 스레드가 함께 한다.

### 묶음 A. GitHub Actions (3순위)

#### A1 (E) `ghaflow` 매트릭스 전개 — 선행 없음
- `strategy.matrix`의 곱, `include`(기존 조합에 덧붙이기 vs 새 조합 추가 규칙), `exclude`(부분 일치), 원래 키 덮어쓰기 금지 규칙, 256개 한도, `fromJSON` 동적 매트릭스.
- 오라클: 공식 문서 사례 전부 + 이 저장소 전용 브랜치에서 실제 워크플로를 돌려 `toJSON(matrix)` 기록(실행 횟수 최소, 끝나면 브랜치 삭제).
- 브랜치 `claude/ghaflow-matrix`.

#### A2 (S) `github-actions-workflows` — 선행 A1, G1c
- 매트릭스·필터·`on.schedule.timezone`(cron-schedules 참조)·`permissions` 기본값·`concurrency`·`if:` 기본 `success()` 함정.
- 브랜치 `claude/skills-github-actions`.

### 단독 항목

#### S1 (S) `shell-quoting` — 선행 없음 (proofkit `sh` 사용)
- 트리거: 셸 명령 문자열을 코드로 만들 때(`subprocess(shell=True)`, `sh -c`, `ssh host "…"`, `docker exec … sh -c`, CI YAML `run:`, Makefile), 중첩 인용, 공백·따옴표가 든 경로.
- 절차: 가능하면 인자 배열로(셸 생략), 꼭 셸이면 `proofkit sh quote`로 인용하고 `proofkit sh split`으로 의도한 단어가 나오는지 확인, 중첩 단계마다 반복. POSIX sh 기준이며 PowerShell·cmd.exe는 범위 밖이라고 명시.
- proofkit CLI 계약(README, `--help`)을 따르고 명령이 바뀌면 proofkit 스레드가 알려 준다. 브랜치 `claude/skills-shell-quoting`.

#### M1 (M) devfacts `gitconfig_explain` — 선행 B2 ("git 설정 파서 만들기" 스레드와 조율)
- {root?, key?, url?} → 실효 값과 출처 파일·줄(include·includeIf 포함), URL 재작성(`insteadOf`/`pushInsteadOf`) 결과, URL에 대해 실행될 credential helper 목록, 별칭이 git에서 거부되는 이유. `gitconfig` 엔진 API를 쓴다.
- 브랜치 `claude/devfacts-gitconfig`.

#### S2 (S) `git-config-doctor` — 선행 M1
- 트리거: "커밋 이메일이 왜 회사 것으로", "includeIf가 안 먹어", "push가 다른 URL로 가", "credential 계속 물어봐".
- 브랜치 `claude/skills-git-config`.

## 5. 시작 순서

1. **바로**: G1, T1, T2, C1, C2, L1, Y1, P1, P2, S1, A1 (선행 없음, 서로 다른 크레이트).
2. **엔진 병합 후**: G1b·G1c·G3(G1), T3·T5(T1), C4(C1), L2·L3·L5(L1), Y2(Y1)→Y3·Y4, A2(A1·G1c).
3. **B2 devfacts 골격 병합 후**: G2, T4, C3, L4, P3, M1→S2.
