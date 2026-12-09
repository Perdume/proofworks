# AI 에이전트용 MCP·skill 3회차 선정 (2026-12-09)

1회차([SELECTION.md](SELECTION.md))·2회차([SELECTION-2.md](SELECTION-2.md))에 이어지는 후보다. 판단 기준과
공통 규약은 2회차 §1·§3, mcpserve·devfacts·skill 규약은 1회차 §4와 [skills/README.md](../../skills/README.md)를
그대로 따른다. 이번에도 엔진(E)·devfacts 도구(M)·skill(S)·조사(R)를 각각 다른 스레드로 나눈다.

## 1. 조사 결과

| 영역 | 기존 것 | 한계 | 판단 |
|---|---|---|---|
| 날짜 계산(요일, 며칠 뒤, 영업일) | [date-math](https://mcpservers.org/servers/jowendelapena/date-math), [MCP Time Server](https://mcpservers.org/servers/www-brainycalc-com-2026-08-brainycalc-docs-date-time-html), [time_date_calculator](https://glama.ai/mcp/servers/Jambozx/onlinecybertools-mcp-server/tools/time_date_calculator), [chrono-mcp](https://glama.ai/mcp/servers/@JMoak/chrono-mcp/blob/1237efe66c5c30d32fea359b095a4494d90bc2d4/docs/TIME-CALCULATOR.md) | 이미 여럿 있다 | **만들지 않는다** |
| 날짜 **형식 문자열** | 치트시트([devhints](https://devhints.io/date)), 변환 라이브러리([moment-javaformat](https://github.com/RangerRick/moment-javaformat)), 웹 변환기 | 방언(Java `DateTimeFormatter`, strftime, moment/dayjs, date-fns·ICU, Go 레이아웃, PHP `date`, SQL `to_char`)을 넘나들며 같은 문자열이 무엇을 찍는지 실제로 렌더링해 주는 도구가 없다. `YYYY`(주 기준 연도)·`DD`(Java에선 연중 일)·`mm`/`MM` 혼동은 실제 장애를 낸 함정이다([YYYY vs yyyy](https://dev.to/psstepniewski/difference-between-yyyy-and-yyyy-java-date-pattern-what-is-week-based-year-4h6n)) | **만든다** |
| 이메일 주소 해석 | 라이브러리마다 제각각. PortSwigger [Splitting the email atom](https://portswigger.net/research/splitting-the-email-atom)(파서 차이로 접근 제어 우회), [CVE-2023-27043](https://www.sentinelone.com/vulnerability-database/cve-2023-27043/)(Python `email.utils`) | 여러 파서가 같은 주소를 다르게 읽는지 판정하는 무의존 도구가 없다. AI는 검증 정규식을 즉석에서 만들어 틀린다 | **만든다** (proofkit 계열 불일치 엔진) |
| CSP | Google CSP Evaluator(웹), 보안 스캐너 | 정책이 특정 로드(스크립트 URL, 인라인+nonce, `strict-dynamic`)를 허용하는지 브라우저처럼 판정해 주는 MCP·CLI를 못 찾았다 | **만든다** (Chromium 대조) |
| HTTP 캐시 | `http-cache-semantics`(npm 라이브러리) | AI가 `no-cache`/`no-store`/`private`/`s-maxage`/휴리스틱 신선도를 자주 틀린다. 무의존 판정 도구·MCP 없음 | **만든다** |
| 경로 결합·탈출 검사 | 언어별 표준 라이브러리 | `startsWith(base)` 검사, Windows 드라이브·UNC, 정규화 순서 같은 경로 탈출 검사의 언어별 차이를 판정하는 도구가 없다 | **만든다** (보안) |
| 상대 URL 결합 | 없음(값 파싱은 proofkit `check url`) | `new URL('../x', base)`, Python `urljoin`, Go `ResolveReference`, RFC 3986이 같은 입력에서 다른 결과를 낸다. 엔진(`urlguard`, `uriref`)은 이미 있다 | **devfacts 도구만** |
| Docker Compose | `docker compose config`(Docker 필요) | 변수 치환(`${A:-b}`), `.env` 우선순위, override 병합 규칙을 Docker 없이 판정하는 도구가 없다. AI가 병합 규칙(목록 이어붙이기 vs 교체)을 자주 틀린다 | **만든다** (YAML 파서 Y1 이후) |
| robots.txt | [siteaudit-mcp check_robots_txt](https://glama.ai/mcp/servers/vdalhambra/siteaudit-mcp/tools/check_robots_txt), [robotstxt-ai-mcp](https://socket.dev/npm/package/robotstxt-ai-mcp) | 있긴 하나 Google 파서(최장 일치, Allow 우선)와 Python `robotparser`(첫 일치) 차이를 다루는지 불명 | **4순위**로 만든다 (비개발자 SEO 수요) |

## 2. 스레드 브리프

### 묶음 D. 날짜 형식 문자열

#### D1 (E) `datefmt` 골격 + LDML·strftime 계열 — 선행 없음
- **목표**: 형식 문자열 하나를 방언별로 토큰 해석·렌더링·다른 방언으로 번역하고, 함정을 짚는 무의존 엔진과 CLI `datefmt`.
  API: `tokens(dialect, pattern)`, `render(dialect, pattern, instant, zone, locale=en)`, `translate(from, to, pattern)`(번역 불가 토큰 표시), `lint(dialect, pattern)`.
- **이 스레드의 방언**: LDML 계열(Java `DateTimeFormatter`, `SimpleDateFormat`, ICU/Unicode TR35, date-fns·Kotlin·Swift가 쓰는 같은 기호), strftime 계열(C/glibc, Python `strftime`, Ruby, PHP `strftime`의 차이 포함).
- **함정**: `YYYY`/`yyyy`/`uuuu`, `DD`/`dd`, `mm`/`MM`, `hh`/`HH`/`kk`, `a`, `S`(소수 초) 자릿수, `%U`/`%W`/`%V`/`%G`, 로케일 의존 토큰.
- **오라클**: Java(설치됨) 프로브, Python·Ruby·PHP·glibc C 프로브, Node Intl(ICU 78). 연말·연초(주 기준 연도가 갈리는 날), 윤년, DST 경계를 포함한 시각×패턴 수만 건 기록. 오라클 등록은 2회차 §3.
- 브랜치 `claude/datefmt-core`.

#### D1b (E) `datefmt` JS·Go·SQL 방언 — 선행 D1
- moment·dayjs(대소문자 의미가 LDML과 다름: `DD`=일, `YYYY`=연도), Go 레퍼런스 시각 레이아웃(`2006-01-02`), PHP `date()`, PostgreSQL `to_char`, MySQL `DATE_FORMAT`, .NET 사용자 지정 형식(오라클을 못 돌리면 문서 근거로 표시).
- 오라클: npm 고정 설치(moment, dayjs), Go 1.24, PHP(설치됨), Docker 데몬이 되면 PostgreSQL·MySQL 컨테이너.
- 브랜치 `claude/datefmt-js-go-sql`.

#### D2 (M) devfacts `date_format` — 선행 D1, B2
- {pattern, dialect, instant?(RFC 3339, 기본: 함정이 드러나는 2025-12-29T13:05:09.123Z 같은 대표 시각 묶음), timezone?, translate_to?[]} → 렌더링 결과, 토큰 풀이, 함정 경고, 다른 방언 번역.
- 브랜치 `claude/devfacts-datefmt`.

#### D3 (S) `date-format-strings` — 선행 D1
- 트리거: 날짜 형식 문자열 작성·변환·리뷰("yyyy-MM-dd를 moment로", "왜 12월 말에 연도가 다음 해로 찍혀"), 로그·파일 이름 타임스탬프.
- 절차: 방언 확인 → `datefmt`로 연말 주간 등 대표 시각에 렌더링해 확인 → 번역은 도구로.
- 브랜치 `claude/skills-date-format`.

### 묶음 E. 이메일 주소

#### E1 (E) `emailguard` — 선행 없음
- **목표**: RFC 5321(`Mailbox`)·RFC 5322(`addr-spec`, 주석·quoted-string·obsolete 구문)·HTML 표준 "valid email address" 판정과,
  여러 실제 파서의 해석 모델(로컬 파트·도메인을 어떻게 나누는지), 그 사이 불일치 탐지(같은 문자열을 A는 `x@evil.com`, B는 `x@good.com`으로 읽음).
- 모델 대상: Python `email.utils.parseaddr`(CVE-2023-27043 전후)·`email-validator`, Go `net/mail`, validator.js `isEmail`, PHP `filter_var(FILTER_VALIDATE_EMAIL)`, Jakarta Mail `InternetAddress`, Ruby `URI::MailTo`, Django `EmailValidator`, Chromium `<input type=email>`.
- **오라클**: 위 구현들을 버전 고정으로 실행(PyPI·npm·Go·PHP·Ruby·Java jar, Chromium은 Playwright). 공개 연구의 사례와 생성 사례 수만 건.
- 보안성 결함을 새로 찾으면 공개 문서에 쓰기 전에 코디네이터에게 보고(2회차 §3).
- 브랜치 `claude/emailguard-core`.

#### E2 (통합, proofkit 스레드에 전달) `proofkit check email` — 선행 E1
- 새 스레드가 아니라 proofkit 스레드 작업.

#### E3 (S) `email-validation` — 선행 E1
- 트리거: 이메일 검증 코드·정규식 작성, 가입·초대·도메인 허용목록(SSO 도메인 제한) 구현과 리뷰.
- 절차: 정규식을 새로 만들지 않는다 → 목적(형식 확인 vs 실제 발송 vs 도메인 허용) 구분 → 허용목록은 **발송에 쓰는 파서와 같은 파서**로 도메인을 뽑는다 → `emailguard`로 의심 입력 확인.
- 브랜치 `claude/skills-email-validation`.

### 묶음 CS. Content-Security-Policy

#### CS1 (E) `cspguard` — 선행 없음
- **목표**: CSP Level 3 파서와 "이 정책이 이 로드를 허용하나" 판정(지시어 대체 순서 `script-src-elem`→`script-src`→`default-src`, 소스 식 매칭(스킴·호스트 와일드카드·포트·경로), `'self'`, nonce·hash, `'strict-dynamic'`, `'unsafe-inline'`이 nonce·hash 있으면 무시되는 규칙, 여러 정책의 교집합, report-only), 린트(효과 없는 조합).
- **오라클**: Playwright Chromium으로 사례마다 정책·리소스를 바꾼 로컬 페이지를 띄워 로드 성공·`securitypolicyviolation` 이벤트를 기록.
- 브랜치 `claude/cspguard-core`.

#### CS2 (M) devfacts `csp_check` — 선행 CS1, B2
- {policy(들), page_url, loads[]: {type: script|style|img|connect|frame|…, url? , inline?, nonce?, hash?}} → 로드별 허용 여부와 결정한 지시어, 린트.
- 브랜치 `claude/devfacts-csp`.

#### CS3 (S) `content-security-policy` — 선행 CS1
- 트리거: CSP 헤더 작성·강화, "Refused to load the script because it violates…", 인라인 스크립트·서드파티 위젯 허용.
- 절차: 위반 보고 → `cspguard`로 결정 지시어 확인 → 최소 변경(nonce·hash·`strict-dynamic`) → 다시 판정. `'unsafe-inline'`·`*` 추가를 기본으로 권하지 않는다.
- 브랜치 `claude/skills-csp`.

### 묶음 HC. HTTP 캐시

#### HC1 (E) `httpcache` — 선행 없음
- **목표**: RFC 9111 판정 엔진: 저장 가능 여부(공유·개인 캐시 구분), 신선도 수명(`s-maxage` > `max-age` > `Expires`, 휴리스틱 10% 규칙), 나이 계산, 요청 지시어(`no-cache`, `max-stale`, `min-fresh`), `Vary` 일치, 재검증 필요 여부와 조건부 요청 헤더, `Authorization` 요청의 공유 캐시 규칙.
- **오라클**: npm `http-cache-semantics` 고정 설치 대량 대조(차이는 RFC 조항으로 판정해 FINDINGS에), Chromium 캐시 동작은 대표 사례만 Playwright로.
- 브랜치 `claude/httpcache-core`.

#### HC2 (M) devfacts `http_cache_check` — 선행 HC1, B2
- {request{method, headers}, response{status, headers}, cache: shared|private, response_age_seconds?} → 저장 여부, 신선 기간, 재검증 조건, 결정 규칙.
- 브랜치 `claude/devfacts-httpcache`.

#### HC3 (S) `http-caching` — 선행 HC1
- 트리거: Cache-Control 헤더 설계, CDN 캐시 설정, "왜 배포 후에도 옛 파일이 나와", "로그인 페이지가 캐시됐어".
- 브랜치 `claude/skills-http-caching`.

### 묶음 PA. 경로 결합·탈출 검사

#### PA1 (E) `pathguard` — 선행 없음
- **목표**: 언어별 경로 API(`join`, `normalize`, `resolve`, "base 안에 있나" 관용구)가 사용자 입력 경로를 어떻게 다루는지 모델링하고,
  흔한 탈출 검사(`startsWith(base)` 구분자 누락, 정규화 전 검사, URL 디코딩 순서, Windows 드라이브·UNC·`\`, 절대경로 입력이 base를 버리는 `join`)가
  통과시키는 탈출 입력을 찾는 엔진.
- 대상: Python `os.path`(posix·nt)·`pathlib`, Node `path.posix`/`path.win32`, Go `filepath`(GOOS별)·`filepath.IsLocal`, Java `Path.resolve().normalize().startsWith()`, Rust `std::path`(유닉스 의미).
- **오라클**: 각 언어 실행(설치됨), Windows 의미는 Python `ntpath`·Node `path.win32`·Go `GOOS=windows` 교차 빌드로.
- 브랜치 `claude/pathguard-core`.

#### PA2 (S) `path-traversal-review` — 선행 PA1
- 트리거: 업로드 저장 경로, 압축 해제(zip slip), 정적 파일 서버, 템플릿·플러그인 로더 코드 리뷰.
- K5 `parser-mismatch-review`와 겹치지 않게 그 skill에서 이 skill을 링크(그 스레드가 끝났으면 작은 PR로).
- 브랜치 `claude/skills-path-traversal`.

#### PA3 (통합, proofkit 스레드에 전달) `proofkit check path` — 선행 PA1

### 단독 항목

#### U1 (M) devfacts `url_resolve` — 선행 B2
- {base, references[]} → WHATWG(`urlguard::Url::parse_with_base`, 브라우저·Node), RFC 3986 §5.2(`uriref::resolve`), Python `urllib.parse.urljoin` 모델, Go `ResolveReference` 모델의 결과와 차이.
- Python·Go 모델이 엔진에 없으면 devfacts 안에 두지 말고 `uriref`에 모듈로 추가(오라클: Python 3.13, Go 1.24 수천 건).
- 브랜치 `claude/devfacts-url-resolve`.

### 묶음 DC. Docker Compose

#### DC1 (E) `composespec` — 선행 Y1(YAML 파서)
- **목표**: Compose Specification의 변수 치환(`${A}`, `${A:-b}`, `${A-b}`, `${A:?err}`, `${A:+x}`, `$$`), `.env`·`env_file`·셸 환경 우선순위(`dotenv-canon` 재사용),
  여러 파일 병합 규칙(매핑 병합, 시퀀스 교체 vs 이어붙이기 키별 규칙, `!reset`·`!override` 태그), `extends`, `profiles`를 구현해 `docker compose config`와 같은 실효 설정을 내는 엔진.
- **오라클**: `compose-go`(Go, 버전 고정) 프로그램으로 사례 수천 건의 정규화 결과 기록. Docker 데몬이 있으면 `docker compose config`로도 대조.
- 브랜치 `claude/composespec-core`.

#### DC2 (M) devfacts `compose_config` — 선행 DC1, B2
- {root?, files?[], env?{}, profiles?[]} → 실효 설정(서비스 단위 요약), 각 값의 출처(파일·줄·변수), 미정의 변수 경고.
- 브랜치 `claude/devfacts-compose`.

#### DC3 (S) `docker-compose` — 선행 DC1
- 트리거: compose 파일 작성·override 구성, "환경 변수가 왜 안 들어가", "포트가 왜 이렇게 해석돼".
- 브랜치 `claude/skills-docker-compose`.

### 묶음 R. robots.txt (4순위)

#### R1 (E) `robotsguard` — 선행 없음
- RFC 9309 + Google 파서 동작(최장 일치, 같은 길이면 Allow, `*`·`$`, user-agent 그룹 병합, 500 KiB 한도), Python `urllib.robotparser`(첫 일치)와의 차이.
- 오라클: [google/robotstxt](https://github.com/google/robotstxt) 특정 커밋을 cmake로 빌드, Python 3.13.
- 브랜치 `claude/robotsguard-core`.

#### R2 (M) devfacts `robots_check` — 선행 R1, B2
#### R3 (S) `robots-txt` — 선행 R1
- 트리거: robots.txt 작성·검토, "이 페이지가 구글에 막혔나", AI 크롤러 차단(GPTBot 등 user-agent 그룹). 비개발자(SEO 담당)도 쓰도록 쉬운 말로.
- 브랜치 `claude/skills-robots-txt`.

## 3. 시작 순서

1. **바로**: D1, E1, CS1, HC1, PA1 (선행 없음, 서로 다른 크레이트). R1은 자리가 남을 때.
2. **엔진 병합 후**: D1b·D3(←D1), E3·E2(←E1), CS3(←CS1), HC3(←HC1), PA2·PA3(←PA1), DC1(←Y1)→DC3, R3(←R1).
3. **B2 devfacts 골격 병합 후**: D2, CS2, HC2, U1, DC2, R2.
