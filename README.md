# proofworks

검증 가능한 결과를 핵심 엔진으로 삼는 **외부 의존성 0개** Rust 도구 모음. 크레이트마다
실제 레퍼런스 구현(브라우저, git, Go/Python/Node 표준 라이브러리, 공식 적합성 스위트)과
바이트 단위로 대조한 기록을 저장소에 함께 두고, `make verify`가 그 기록을 다시 확인한다.

- 크레이트 149개(2026-12-10 기준), 외부 의존성 0. 엔진은 `cargo tree -e normal`이 자기 자신 한 줄이고, 여러 엔진을 묶는 번들(proofkit, devfacts, 오프라인 앱 등)만 이 저장소 안의 크레이트에 의존한다. 대부분 `no_std` + `wasm32` 빌드.
- 크레이트마다 CLI 하나와 `README.md`, `Makefile`(`verify` / `verify-full` 게이트).
- 모든 바이너리가 같은 명령줄 규칙(`--help`, `--version`, 종료 코드 0/1/2, `--json` JSON Lines)을 따른다: [CLI.md](CLI.md).
- 지금 어디까지 됐는지는 [PROGRESS.md](PROGRESS.md), 알려진 빈틈과 후속 작업은 [GAPS.md](GAPS.md).

## proofkit: 개발자 도구는 이 바이너리 하나로

[proofkit](crates/proofkit)이 개발자용 도구 전부의 단일 진입점이다. 바이너리 하나를 설치하면

- 저장소의 개발자 도구 65개를 하위 명령으로 쓴다: `proofkit globdiff`, `proofkit lockdiff`, `proofkit cronspec`,
  `proofkit ignorespec`, `proofkit corsguard`, `proofkit httpcache`, `proofkit yamlguard`, `proofkit datefmt` …
  (`proofkit list tools`가 전부 보여 준다). 각 도구 바이너리의 코드를 그대로 넣었으므로 옵션·출력·종료 코드가 같고,
  `make cli`가 도구마다 자기 바이너리와 같은지 확인한다.
- `proofkit mcp` 하나가 MCP 서버 전부다: proofkit의 파서 검사와 [devfacts](crates/devfacts)의 도구(git 무시 판정,
  CODEOWNERS, EditorConfig, robots.txt, cron, npm 범위, SPDX, Kubernetes 수량, 조합 테스트 표, lockfile 변경, CORS, 날짜 형식, 상대 URL 해석, 텍스트 길이, Python 의존성 줄)를 함께 제공한다.
- [skill 플러그인](skills/README.md)(`proofworks`)도 이 바이너리 하나와 MCP 서버 하나만 쓴다.

```sh
cargo install --git https://github.com/Perdume/proofworks proofkit
claude mcp add proofkit -- proofkit mcp      # Claude Code에 MCP 서버 등록
proofkit list tools
```

```console
$ proofkit globdiff -d minimatch10,gitignore,fnmatch,gha '*.js' src/app.js
*.js  vs  src/app.js
  no     minimatch10   minimatch 10.2.6
  yes    gitignore     gitignore (git 2.56)
  yes    fnmatch       Python fnmatch.fnmatchcase
  no     gha           GitHub Actions filter
  => DIFFER
```

기존 개별 바이너리(`globdiff`, `lockdiff`, `devfacts` …)는 이미 쓰고 있는 스크립트를 위해 그대로 남겨 두었고,
크레이트는 라이브러리로 계속 쓸 수 있다. 비개발자용 오프라인 웹 앱(아래 "사무 문서·개인정보")은 proofkit에 넣지 않았다.

proofkit 자체의 검사도 같은 바이너리에 있다. 값 하나를 넣으면
어떤 파서가 무엇으로 읽는지, 왜 위험한지, 모두가 똑같이 읽는 표기는 무엇인지 알려 주고,
`proofkit scan`은 저장소의 파일을 같은 방식으로 검사해 파일과 줄 번호로 알려 준다.

```console
$ proofkit scan demo
demo/.env:3  high  env/unquoted-hash
    DB_PASS: python, godotenv, compose, dotenvy read 9 characters; npm, node read 4
    characters
demo/Dockerfile:4  high  dockerfile/heredoc-phantom-instruction
    `USER app` is heredoc text of the RUN at line 2 (shell, not an instruction); parsers
    without heredoc support read it as USER
  ...
11 findings in 7 of 7 files checked: 8 high, 3 medium.
```

```console
$ proofkit check url 'http://127.0.0.1:80\@example.com/'
DIVERGENT  url  http://127.0.0.1:80\@example.com/
Parsers do not agree on where this URL points.

  who reads what
    WHATWG (browsers, fetch, Node)   127.0.0.1 port 80
    Go net/url                       rejects (net/url: invalid userinfo)
    Python urllib.parse              example.com port 80 (userinfo)
    Python urllib3                   127.0.0.1 port 80
    Python requests connects to      127.0.0.1 port 80
  ...
```

- `scan`: 저장소의 Dockerfile, `.env`, Terraform, TOML, JSON, CSV, git 설정 파일을 git이 보는 대로 훑어, 프로그램마다 다르게 읽는 줄을 보고 (7종). 값은 보고서에 나오지 않고, CI용 출력(`--format github`, `--format sarif`)이 있다
- `check`: URL, 호스트·IP, 도메인(IDNA), 쿼리 문자열, 쿠키, Content-Type, data: URL, base64, hex, percent, 정수, 실수, JSON, 컨테이너 이미지, 버전 문자열, 이메일 주소를 실제 파서들이 어떻게 읽는지 비교 (16종)
- `canon`: 모두가 똑같이 읽는 정규 표기(JSON, URL, IP, CIDR, 이미지 참조, 이메일 주소)
- `encode` / `decode` / `hash` / `sh`: 레퍼런스와 바이트 단위로 같은 코덱·체크섬·셸 단어 처리
- `mcp`: 같은 검사와 아래 devfacts 도구 전부를 MCP 서버 하나로 제공한다. `claude mcp add proofkit -- proofkit mcp` 한 줄이면 Claude Code가 파서 동작, git·GitHub·cron·npm·Kubernetes·CORS 동작을 추측하지 않고 물어본다. 파일은 프로젝트 루트 아래만 읽고, 파일을 쓰거나 네트워크에 연결하는 도구는 없다
- `--json`, `--lines`, `--fail-on`, 종료 코드 0/1/2로 스크립트와 CI에서 바로 쓴다
- `<도구>`: 위의 개발자 도구 65개. 옵션은 각 도구의 것이다(`proofkit globdiff --help`)

proofkit은 워크스페이스 크레이트만 묶는 번들이라 외부 의존성은 여전히 0이다
(`scripts/hygiene.sh`의 번들 규칙이 확인한다).

## devfacts: proofkit MCP 서버의 프로젝트 도구

[devfacts](crates/devfacts)는 AI가 git(무시 규칙과 설정)·GitHub·EditorConfig·robots.txt·cron·npm·Kubernetes·브라우저 CORS·HTTP 캐시·날짜 형식 문자열·URL 해석·pip 의존성 지정자·wheel 태그·글자 수 한도·glob 패턴의 동작을 추측하지 않고 정답을 받게 하는 MCP 서버다.
경로가 무시되는지와 결정한 규칙(추적 중인 파일, 제외된 디렉터리 안의 `!`), `.gitignore` 수정의 영향 미리보기,
CODEOWNERS 소유자(마지막 일치 줄, GitHub와 gitignore 방언 차이), 파일의 실효 EditorConfig 속성과 출처,
robots.txt가 크롤러의 URL 접근을 막는지(Googlebot과 Python `urllib.robotparser` 릴리스별 판정, 결정한 줄, 엇갈림)를 알려 준다.
cron 식이 스케줄러(cronie·Kubernetes·Quartz·GitHub Actions·AWS)별로 실제 언제 도는지(시간대·서머타임 포함),
npm 버전 범위가 받는 버전, SPDX 라이선스 식의 유효성과 승인 목록 충족 여부, Kubernetes 수량이 저장되는 값,
날짜 형식 문자열(`yyyy-MM-dd`, `%Y-%m-%d`)이 Java·SimpleDateFormat·ICU·date-fns·C·Python·Ruby·PHP에서 실제로 찍는 값과
함정(주 기준 연도 `YYYY`, 연중 일 `DD`, 다른 계열 문법)·같은 계열 라이브러리와의 차이·검증된 번역도 답한다.
lockfile 변경(npm·Cargo·uv·Poetry·PDM·requirements·go.mod·go.sum, git 기준 판과 작업 트리, 두 판, 두 파일)을 패키지 관리자가 읽는 그대로 요약해 추가·제거·semver 단계별 업그레이드·직접 의존성과
같은 버전의 integrity 변경, 새 호스트, 새 설치 스크립트 같은 변조 신호를 알려 준다(`lockfile_diff`, 엔진 [lockdiff](crates/lockdiff)).
교차 출처 `fetch()`를 Chrome이 CORS로 막는지(preflight 여부와 이유, 막힌 단계, Chromium 콘솔 메시지, 고칠 응답 헤더, JavaScript가 읽을 수 있는 헤더)도 판정한다(`cors_check`, 엔진 [corsguard](crates/corsguard)).
응답을 CDN(공유 캐시)과 브라우저(개인 캐시)가 저장하는지, 신선 기간과 그 출처, 몇 초 뒤 같은 요청이 캐시에서 나가는지 재검증되는지(보낼 `If-None-Match`·`If-Modified-Since`)와 그 답이 바뀌는 시점, npm http-cache-semantics·Chromium과 다른 곳도 알려 준다(`http_cache_check`, 엔진 [httpcache](crates/httpcache)).
상대 URL·리다이렉트가 브라우저(WHATWG)·RFC 3986·Python `urljoin`·Go `net/url`에서 각각 어디로 풀리는지와 그 이유도 답한다(`url_resolve`, 엔진 [urlguard](crates/urlguard)·[uriref](crates/uriref)).
Python 의존성 줄(PEP 508)과 버전 지정자가 pip에서 받는 버전과 고를 버전, 마커가 주어진 Python·플랫폼에서 참인지와 비교마다 적용된 규칙(`python_version in` 부분 문자열, 문자열 `<`·`>`는 항상 거짓)도 답한다(`python_requirement_check`, 엔진 [verdiff](crates/verdiff)의 `pep508`). wheel이 주어진 Python·머신이나 `pip --platform`에서 설치되는지와 안 되는 이유, 여러 wheel 중 pip가 고르는 것도 답한다(`wheel_compat`, 엔진 [wheeltags](crates/wheeltags)).
글자 수를 단위마다(UTF-8 바이트·UTF-16·코드 포인트·자소 클러스터·터미널 폭) 세고, X 게시물·SMS·CP949/EUC-KR·MySQL/PostgreSQL/SQL Server/Oracle 컬럼에 들어가는지(오류 코드, 저장 못 하는 문자, 끝 공백 버림)와 한도 안으로 자를 위치(자소 경계, 바이트·JavaScript·Python 인덱스)를 알려 준다(`text_measure`, 엔진 [textmeasure](crates/textmeasure)).
git 설정 값이 어느 파일 몇째 줄에서 왔는지(`include`·`includeIf` 포함, 적용되지 않은 `includeIf`의 이유), URL이 `insteadOf`·`pushInsteadOf`로 어디로 바뀌는지, 그 URL에 어떤 credential helper가 실행되는지, 별칭이 git에서 왜 실패하는지도 알려 준다(`gitconfig_explain`, 엔진 [gitconfig](crates/gitconfig)).
glob 패턴 목록(또는 프로젝트의 `.gitignore`·`.dockerignore`·`CODEOWNERS`·`.editorconfig`, 파일 이름이 방언을 고른다)이 각 경로를 고르는지를 minimatch 9/10/11·picomatch 2/4·bash·git·EditorConfig·Python fnmatch/pathlib/glob·Go·BuildKit·GitHub Actions 필터·CODEOWNERS마다 그 도구의 목록 규칙으로 판정하고, 결정한 패턴, 도구끼리 갈리는 경로, GitHub 워크플로가 push에 대해 도는지를 알려 준다(`glob_match`, 엔진 [globdiff](crates/globdiff)).
각 도구는 실제 git·Python(packaging 포함)·node-semver·npm SPDX 패키지·apimachinery·Chromium·http-cache-semantics·날짜 라이브러리 8종·Go·Intl.Segmenter·twitter-text·데이터베이스 4종·BuildKit·github.com과 엔진의 기록 사례로 대조 검증된다.

devfacts의 도구는 proofkit MCP 서버에 그대로 들어 있다. `proofkit mcp` 하나가 proofkit의 파서 검사와 devfacts 도구를 함께
제공하므로 서버를 둘 등록할 필요가 없다(등록은 위 proofkit 절). `devfacts` 바이너리는 이미 등록해 둔 환경을 위해 남겨 둔다.
아래 skill 플러그인(`proofworks`)을 설치하면 이 proofkit MCP 서버 하나가 함께 등록된다(바이너리는 `cargo install ... proofkit`으로 설치).

## Claude Code skill: 추측 대신 도구 실행

[skills/](skills/README.md)는 AI 에이전트가 cron, git, npm 같은 도구의 동작을 추측하지 않고 이 저장소의
검증된 엔진을 실행해서 답하게 하는 skill 모음이다. skill 안의 `console` 예시는 `make skills`가 실제
바이너리로 실행해 출력까지 대조한다.

- [cron-schedules](skills/cron-schedules/SKILL.md): GitHub Actions·Kubernetes·crontab·Quartz·EventBridge의
  방언 차이와 DST를 `cronspec`으로 확인
- [gitignore-doctor](skills/gitignore-doctor/SKILL.md): 파일이 왜 무시되는지(안 되는지)를 결정한 파일·줄과 함께,
  이미 추적 중인 파일, git이 적용하지 않는 `!` 규칙, `.gitignore` 수정 전 영향 미리보기를 `ignorespec`으로 확인
- [glob-dialects](skills/glob-dialects/SKILL.md): `.gitignore`·`.dockerignore`·ESLint·tsconfig·Jest·GitHub Actions
  `paths`·CODEOWNERS·npm `files`의 glob이 실제로 무엇을 고르는지를 그 도구의 규칙대로 `globdiff`로 확인
- [parser-mismatch-review](skills/parser-mismatch-review/SKILL.md): SSRF 필터·리다이렉트 검사·쿠키·JSON 서명·업로드
  파일명·tar 압축 해제처럼 검사기와 사용처가 같은 입력을 따로 파싱하는 코드를 리뷰할 때, 두 파서가 실제로 다르게
  읽는 입력을 `proofkit`·`multiguard`·`tarsync`로 찾아 재현 입력과 함께 보고
- [shell-quoting](skills/shell-quoting/SKILL.md): `subprocess(shell=True)`·`sh -c`·`ssh host "…"`·`sudo sh -c`·
  CI `run:`·Makefile처럼 셸이 읽는 명령 문자열을 만들 때 손으로 이스케이프하지 않고, 셸을 빼거나 값을 위치
  인자로 넘기거나 `proofkit sh quote`로 인용한 뒤 `sh split`과 `printf` 시험 실행으로 단계마다 단어를 확인(POSIX 셸 한정)
- [dependency-update-review](skills/dependency-update-review/SKILL.md): Dependabot·Renovate 같은 의존성 업데이트
  PR을 리뷰할 때 수천 줄 lockfile diff를 읽지 않고 `lockdiff`로 요약한 뒤, 변조 신호(같은 버전의 해시 변경, 다른
  호스트의 URL, 새 설치 스크립트)·메이저 변경·새 전이 의존성만 깊게 보고 공식 changelog 링크와 병합 판단을 내게 함
- [date-format-strings](skills/date-format-strings/SKILL.md): 날짜 형식 문자열(Java `DateTimeFormatter`·
  `SimpleDateFormat`, ICU, date-fns, C·Python·Ruby·PHP strftime)을 쓰거나 바꾸거나 리뷰할 때 글자 뜻을 추측하지
  않고 `datefmt`로 12월 말·ISO 53주·자정 같은 함정 시각에 렌더링해 확인. moment·Day.js·Luxon·Go·PHP `date()`·
  PostgreSQL은 실제 라이브러리로 기록한 출력표를 씀
- [http-caching](skills/http-caching/SKILL.md): `Cache-Control`·`ETag`·`Vary`를 쓰거나 리뷰할 때, CDN·nginx 캐시를
  설정하거나 "배포했는데 옛 JS가 나온다"를 고칠 때, 실제 요청·응답 헤더를 `httpcache`(RFC 9111 엔진)에 넣어 CDN과
  브라우저가 저장하는지, 언제까지 다시 쓰는지 확인
- [version-ranges](skills/version-ranges/SKILL.md): `package.json`·`Cargo.toml`·`requirements.txt`·`go.mod`의 버전 범위가
  어떤 버전을 받는지 npm·Cargo·pip·Go가 읽는 그대로 `semverreq`·`verdiff`로 확인(`^0.x`, `~=`, 프리릴리스)
- [text-length-limits](skills/text-length-limits/SKILL.md): 글자 수·바이트 수를 모델이 직접 세지 않고 `textmeasure`로
  재서 단위(UTF-8 바이트, UTF-16 단위, 코드 포인트, 자소 클러스터, 표시 폭)와 함께 답하게 함. `maxlength`와 서버 검사가
  어긋나는 이유(단위 차이, 줄바꿈 CRLF), DB 컬럼별 한도(MySQL·PostgreSQL·SQL Server·Oracle), 이모지·한글을 자소 경계에서
  자르기, X 가중 길이, 한국 문자 90바이트(EUC-KR)와 생기부 바이트(`neiscount`)
- [email-validation](skills/email-validation/SKILL.md): 이메일 정규식·검증기, 가입·초대, 회사 도메인 허용목록(SSO
  도메인 제한)을 쓰거나 리뷰할 때 새 정규식을 만들지 않고, 형식 확인·수신 확인·도메인 허가를 나눈 뒤 `emailguard`로
  RFC·HTML 판정과 실제 라이브러리 12개의 해석을 확인. 허용목록에는 모든 라이브러리가 같은 주소로 읽는 평범한 주소만
  받는 6개 언어 코드(코퍼스 110,618건으로 검증)를 씀
- [pairwise-tests](skills/pairwise-tests/SKILL.md): 조합 테스트 표를 손으로 쓰지 않고 `covarr`로 만들고 모든 쌍을
  다시 세며, 기존 테스트 표가 놓친 조합과 제약을 어긴 행을 줄 번호로 찾아 빠진 행만 덧붙임(3원 상호작용은 하위 모델로만)
- [safe-patch](skills/safe-patch/SKILL.md): 남이 준 diff·`.patch`를 `patchguard`로 hunk마다 유일한 위치에서만
  적용하고(같은 블록이 여러 번 나오면 후보를 모두 보여 주고 거부), 보낼 패치는 엉뚱한 사본에 붙을 수 없게 만든다

skill이 부르는 도구(`cronspec`, `globdiff`, `lockdiff`, `textmeasure`, `emailguard` …)는 모두 `proofkit <도구>` 하위
명령으로 들어 있어서, 플러그인과 함께 설치할 바이너리는 proofkit 하나다(생기부 바이트용 `neiscount`만 따로).

```sh
claude plugin marketplace add Perdume/proofworks
claude plugin install proofworks@proofworks
```

Claude Code 세션 안에서는 `/plugin install proofworks --marketplace perdume/proofworks` 한 줄로도 된다.

## 설치

미리 빌드한 바이너리: 태그 릴리스가 나오면 [Releases](https://github.com/Perdume/proofworks/releases)에서
플랫폼 압축 파일 하나(Linux x86_64/arm64 정적 빌드, macOS Apple silicon/Intel, Windows x86_64)만 받으면
도구가 모두 들어 있다. 릴리스를 만드는 방법은 [RELEASING.md](RELEASING.md).

crates.io에는 아직 올리지 않았다(이름 결정 대기, [GAPS.md](GAPS.md) G4). Rust가 있으면 Git에서 바로 설치한다.
개발자 도구는 proofkit 하나면 된다(`proofkit <도구>`, MCP 서버 `proofkit mcp`). 개별 바이너리도 그대로 설치할 수 있다.

```sh
cargo install --git https://github.com/Perdume/proofworks proofkit       # 개발자 도구 전부 + MCP 서버
cargo install --git https://github.com/Perdume/proofworks <크레이트>     # 개별 바이너리, 예: tarsync, csvfix
```

라이브러리로 쓸 때:

```toml
[dependencies]
urlguard = { git = "https://github.com/Perdume/proofworks" }
```

## 크레이트 목록

아래 "파서 불일치 보안 도구", "개발 환경·인프라 설정", "패키지·버전·SBOM", "웹·API 표준", "코덱·해시·이메일" 표의 CLI와
covarr·checkdigit는 `proofkit <이름>`으로도 실행된다(k8squantity는 `proofkit k8sq`). 크레이트는 라이브러리로도 쓴다.

### 검증된 알고리즘 커널

| 크레이트 | 한 줄 정의 |
|---|---|
| [covarr](crates/covarr) | t-wise 커버링 어레이 생성기(PICT 호환 모델). 결과마다 수 초 안에 재검사 가능한 인증서 |
| [seqcov](crates/seqcov) | 이벤트 순서 테스트 생성기(순서 커버링 배열): 순서 제약, 기존 테스트 유지, 검증기 2종, t=3 v≤30·t=4 v≤16 카탈로그(읽은 최선값보다 작은 후보 14개). SeqCAN(3,11) 탐색 기록 |
| [locarr](crates/locarr) | 실패 원인을 짚어 주는 테스트 묶음(위치 배열) 생성기: 통과·실패 결과만으로 어느 두 값의 조합이 문제인지 가려낸다(`gen`·`verify`·`locate`). 발표된 크기보다 작은 배열 22개 |
| [sortnet](crates/sortnet) | 2^n 비트슬라이스 정렬망 검증기, SAT 깊이 탐색, SIMD 소형·배치 정렬과 top-k 커널 |
| [medianet](crates/medianet) | 0-1 원리로 전수 검증한 min/max 커널로 만든 SIMD 메디안 필터(3x3, 5x5, 7x7) |
| [ramsey](crates/ramsey) | 램지 그래프 검증기, RUP 증명을 남기는 한 정점 확장 탐색, 정규 표지, 대칭 램지 CNF 생성기, DRAT 검사기. R(5,5) 부분 결과의 인증서 |
| [unitdist](crates/unitdist) | 단위거리 그래프(평면 색칠 문제) 검사기: 거리 1을 원분체 정수 산술로 정확히 판정하고, 색칠 인증서와 색칠 불가능 증명(DRUP/DRAT)을 확인. 449정점 그래프 G449가 4색으로 안 칠해진다는 것을 독립 재검증 |
| [fastdate](crates/fastdate) | Joffe 64비트 날짜 알고리즘의 전범위 증명 + Joffe 날짜·시각 시리즈의 범위 주장 309개 판정(64비트는 증명서) + 엄격한 RFC 3339/HTTP-date 커널 |
| [floatproof](crates/floatproof) | f16·bf16·FP8 최단 왕복 출력(전 비트 패턴 증명) + serde_json 실수 출력기 인증서(비트에서 텍스트까지, 실제 zmij 소스와 기계적 연결) + yyjson(yy) 실수 출력기 인증서(yyjson 0.13.0 f64·f32, yy_double.c) |
| [srscert](crates/srscert) | 재작성 시스템 종료성 증명서(자연수·arctic 행렬 해석) 검사기 + 콜라츠 잔여류 정리의 정확 판정기. Yolcu–Aaronson–Heule 재현, 새 mod 16·32 정리(그래프 정리 45건 전부 Lean 4 검증) |
| [checkdigit](crates/checkdigit) | 검사 숫자 28종(Luhn·Verhoeff·Damm·GS1·ISBN·ISO 7064 전부·IBAN·사업자/법인/주민등록번호 등) 계산·검증 + 오류 종류별 미검출률 정확 계산. Verhoeff(1969) 미해결 질문의 답: 한 자리·자리바꿈·쌍둥이 오류를 모두 잡는 4자리 10진 코드(`q10-l4`, SAT 발견) |

### 파서 불일치 보안 도구 (같은 입력을 레이어마다 다르게 읽는 문제)

| 크레이트 | 한 줄 정의 |
|---|---|
| [tarsync](crates/tarsync) | 주요 tar 리더 6종이 똑같이 읽는 아카이브만 통과시키는 검증기 |
| [multiguard](crates/multiguard) | 11개 폼 파서가 같게 읽는 multipart 바디만 수용 + 파일명 경로 탈출 검사 |
| [pathguard](crates/pathguard) | Python·Node·Go·Java·Rust 경로 API를 실측과 일치하게 모델링해 "base 디렉터리 안쪽" 검사 34종을 뚫는 최단 입력 탐색 + POSIX/Windows가 실제로 여는 위치 판정 |
| [urlguard](crates/urlguard) | WHATWG URL 파서 + 브라우저와 백엔드가 호스트를 다르게 보는 URL 탐지(SSRF) |
| [ipresolve](crates/ipresolve) | glibc·musl의 connect() 경로와 똑같이 IP/호스트를 해석해 실제 접속 대상 판정 |
| [idnaguard](crates/idnaguard) | 브라우저 일치 UTS #46 IDNA + IDNA2003/2008 엔진 + 표준 간 불일치 탐지 |
| [mimeguard](crates/mimeguard) | WHATWG Content-Type 파서 + 브라우저/백엔드 charset 불일치 탐지 |
| [dataurlguard](crates/dataurlguard) | WHATWG data: URL 파서 + 백엔드가 다르게 디코드하는 data: URL 탐지 |
| [b64strict](crates/b64strict) | 정규형 전용 base64(전단사 증명) + 실제 디코더 25종 모델로 malleability 측정 |
| [protocanon](crates/protocanon) | 스키마(FileDescriptorSet) 기반 protobuf 정규 바이트 검사기: 정규형 전단사(전수·무작위 검증) + 고정 파서 11종(Go·C++·Java·Python 각 2종, protobuf-es, protobuf.js, prost)이 다르게 읽는 입력을 ambiguous로 판정 |
| [qsguard](crates/qsguard) | 쿼리스트링/form 파서 + HTTP 파라미터 폴루션 불일치 탐지 |
| [cookieguard](crates/cookieguard) | RFC 6265bis 쿠키 저장·전송 알고리즘 + `__Host-`/`__Secure-` 강제 + 서버 스택 10종 Cookie 헤더 불일치 탐지 |
| [cspguard](crates/cspguard) | Chromium과 같은 CSP Level 3 판정: 파서·폴백·소스 매칭·nonce/hash·`'strict-dynamic'`·다중/report-only 정책, 효과 없는 조합 린트 (Chromium 158 실측 6,750건 일치) |
| [robotsguard](crates/robotsguard) | Google robots.txt 파서·매처 바이트 단위 포팅 + CPython robotparser 5개 버전대 모델 + 판독기별 차이 린트 |
| [emailguard](crates/emailguard) | RFC 5321/5322/HTML 이메일 주소 판정(RFC 원문 ABNF 독립 검증과 일치) + 실제 파서·검증기 12종(Python, Go, Jakarta, validator.js, PHP, Django 등) 해석 불일치 탐지 |
| [jsonguard](crates/jsonguard) | 무손실 숫자 모델 JSON 파서 + Go/Python/Node 상호운용 불일치 탐지 |
| [numguard](crates/numguard) | 엄격한 정수 문자열 파서 + Go/Python/Node/C 해석 불일치 탐지 |
| [floatparse](crates/floatparse) | 엄격한 실수 문자열 파서 + 4개 런타임 해석 불일치 탐지 |
| [hexguard](crates/hexguard) | 엄격한 hex 디코더 + Go/Python/Node 해석 불일치 탐지 |
| [pctguard](crates/pctguard) | 엄격한 percent 디코더 + Go/Python/Node 해석 불일치 탐지 |
| [csvguard](crates/csvguard) | 축자 보존 RFC 4180 CSV 리더 + CSV 리더 8종 불일치 린터·포매터 |

### 개발 환경·인프라 설정

| 크레이트 | 한 줄 정의 |
|---|---|
| [gitconfig](crates/gitconfig) | git 바이너리와 바이트 단위로 같게 읽고 쓰는 .gitconfig 파서·편집기·doctor |
| [ignorespec](crates/ignorespec) | git과 모든 경로를 같게 판정하는 gitignore 매처 + 적합성 스위트 |
| [ecfg](crates/ecfg) | EditorConfig 코어(글롭·root 워크·속성 해석), 공식 구현과 일치 |
| [globdiff](crates/globdiff) | 이 글롭이 이 경로에 맞는가: minimatch 9/10/11·picomatch 2/4·bash·gitignore·EditorConfig·Python fnmatch/pathlib/glob·Go path/filepath·.dockerignore·GitHub Actions `paths`/`branches` 필터·CODEOWNERS 각각의 답(실제 프로그램 94만 답과 일치, GitHub 답은 github.com에서 워크플로 실행 1,247회로 기록한 8,600여 답과 일치) + 불일치 표, `list -d gha --filter paths`로 워크플로가 도는지 판정 |
| [dotenv-canon](crates/dotenv-canon) | 6개 .env 로더가 같게 읽는 문법: 엄격 파서, 정규 포매터, 런타임별 린트 |
| [tomlguard](crates/tomlguard) | TOML 1.0/1.1 버전 고정 파서 + 1.1→1.0 다운그레이드 + 이식성 린트 |
| [yamlguard](crates/yamlguard) | yaml-test-suite 402개 사례를 전부 맞히는 YAML 1.2 파서(이벤트·노드 트리·core schema JSON) + 별칭 폭탄·깊이 한도, 참조 파서·libfyaml·eemeli/yaml과 차분 검증. `yamlguard readers`: PyYAML·Psych·SnakeYAML·go-yaml·kubectl·compose·js-yaml·GitHub Actions 등 리더 13종이 같은 파일을 어떻게 다르게 읽는지(`no`, `010`, `1:30`, 날짜, `<<`, 중복 키, `on:`) 위치별로 보고, 실제 라이브러리 기록 49,452건 중 49,449건과 바이트 단위 일치 |
| [cronspec](crates/cronspec) | cronie·Kubernetes·Quartz·GitHub Actions·EventBridge 방언별 cron 엔진·린트 |
| [datefmt](crates/datefmt) | 날짜 형식 문자열을 java.time·SimpleDateFormat·ICU·date-fns·C·Python·Ruby·PHP strftime·moment·Day.js·Go·PHP `date()`·PostgreSQL `to_char`·MySQL `DATE_FORMAT`·.NET이 읽는 그대로 풀이·렌더링(15개 라이브러리 실제 출력 60만 건과 바이트 일치)·방언 간 번역·함정 린트(`YYYY`, `DD`, `mm`, `%G`, `%s`, moment `dd`, PostgreSQL `HH`, MySQL `%M`, Go `2006-01-02`) |
| [dockerguard](crates/dockerguard) | buildkit과 바이트 단위로 같은 Dockerfile 파서 + 스캐너 오독 린터 |
| [composespec](crates/composespec) | Docker 없이 `docker compose config`와 바이트 단위로 같은 결과: 보간·.env/env_file 우선순위·다중 파일 병합(!reset/!override)·extends·프로필·Swarm 전용 속성 경고, 변수 출처 추적(docker compose v5.8.1 실행 4,627건과 일치) |
| [hclguard](crates/hclguard) | Terraform(hashicorp/hcl v2)과 같은 HCL 파서 + 스캐너 불일치 린터 |
| [k8squantity](crates/k8squantity) | Kubernetes resource.Quantity를 apimachinery와 비트 단위로 재현(+ [C ABI/WASM](crates/k8squantity-ffi)) |
| [patchguard](crates/patchguard) | 모호한 hunk를 거부하는 unified diff 적용기 + 유일 위치 diff 생성기 |
| [codeowners](crates/codeowners) | GitHub·gitignore 두 방언으로 CODEOWNERS 소유자를 해석하고 갈리는 곳 표시 |
| [ghaflow](crates/ghaflow) | GitHub Actions `strategy.matrix` 전개: 실제 실행과 같은 작업 순서·값·체크 이름, 거부되는 매트릭스, include/exclude 함정 |

### AI 에이전트 도구 (MCP)

| 크레이트 | 한 줄 정의 |
|---|---|
| [mcpserve](crates/mcpserve) | 외부 의존성 0 MCP stdio 서버 층: 2026-07-28 무상태 프로토콜과 2024-11-05~2025-11-25 `initialize`를 한 프로세스에서, 공식 schema·SDK 클라이언트와 대조 |

### 패키지·버전·SBOM

| 크레이트 | 한 줄 정의 |
|---|---|
| [verdiff](crates/verdiff) | SemVer·PEP 440·Go semver가 다르게 수용·정렬하는 버전 문자열 탐지, PEP 440 지정자(`~=`, `==1.*`, `!=`, `===`, 프리릴리스·로컬 버전 규칙) 판정과 버전 순서(pip 26.3이 쓰는 packaging 26.3과 대조) |
| [semverreq](crates/semverreq) | node-semver와 같은 npm 범위 매처(`satisfies`) |
| [lockdiff](crates/lockdiff) | lockfile 변경 요약(추가·제거·버전 등급·직접/전이) + 줄 diff가 숨기는 변조 신호. package-lock.json은 npm 12, yarn.lock(Yarn 1·Berry)은 yarn 1·Yarn 4, pnpm-lock.yaml(5.4-9.0)은 pnpm 8·10, Cargo.lock·uv.lock·poetry.lock·pdm.lock·requirements.txt·go.sum·go.mod는 cargo·uv·Poetry·PDM·pip·go와 같게 읽음 |
| [purl](crates/purl) | packageurl-go와 바이트 단위로 같은 Package URL 파서·정규화기 |
| [spdx](crates/spdx) | npm과 같은 SPDX 라이선스 표현식 파서 + 라이선스 만족 판정 |
| [imgref](crates/imgref) | 컨테이너 이미지 레퍼런스 정규화 + distribution/containerd/ggcr 불일치 탐지 |
| [wheeltags](crates/wheeltags) | pip과 같은 wheel 호환 판정: 파일 이름·태그 우선순위(manylinux·musllinux·macOS·Windows)와 설치 안 되는 이유. `pip --platform`의 조용한 동작까지 재현 |

### 웹·API 표준

| 크레이트 | 한 줄 정의 |
|---|---|
| [uritemplate](crates/uritemplate) | RFC 6570 URI Template 확장기, 공식 스위트 통과 |
| [sfield](crates/sfield) | RFC 8941 HTTP Structured Fields 파서·직렬화기, 공식 스위트 통과 |
| [cbor](crates/cbor) | RFC 8949 CBOR 디코더 + 결정론적 인코더, 공식 벡터 통과 |
| [jsonpatch](crates/jsonpatch) | RFC 6902 JSON Patch + RFC 7386 Merge Patch + RFC 6901 Pointer |
| [jcs](crates/jcs) | RFC 8785 JSON 정준화(서명·해시 입력용) |
| [uriref](crates/uriref) | RFC 3986 §5.2 URI 참조 해석 + remove_dot_segments |
| [httpdate](crates/httpdate) | RFC 9110 HTTP-date 파서·포매터 |
| [ipcanon](crates/ipcanon) | 엄격한 IPv4/IPv6·CIDR 파서 + RFC 5952 정준 텍스트 |
| [punycode](crates/punycode) | RFC 3492 Punycode(IDN `xn--`) 변환, 오버플로 검사 |
| [textmeasure](crates/textmeasure) | 글자 수를 단위마다 정확히: UTF-8 바이트·UTF-16(JS `.length`, HTML `maxlength`)·코드 포인트(Python `len`)·자소 클러스터(UAX #29, Unicode 17, GraphemeBreakTest 766건·`Intl.Segmenter` 61만 건 일치)·터미널 폭(Python wcwidth와 전 코드 포인트 일치), 숨은·방향 제어·태그 문자 탐지, 자소 경계에서 자르기, 플랫폼 길이: X 가중 길이(twitter-text 3.1.0 공식 44건·4.8만 건 일치, URL을 끊지 않는 자르기)·SMS 분할(GSM-7/UCS-2, Twilio 계산기 4.8만 건 일치)·CP949/EUC-KR 바이트(EUC-KR 폼 전송 Chromium 일치)·DB `VARCHAR(n)`(MySQL·PostgreSQL·SQL Server·Oracle 실서버 6,592건 일치) |
| [unorm](crates/unorm) | 유니코드 정규화 NFC/NFD/NFKC/NFKD(18.0, NormalizationTest 전 줄 통과) + "같은 글자인가" 판정 + macOS NFD 파일 이름 탐지 |
| [corsguard](crates/corsguard) | 요청과 응답 헤더만으로 Chromium과 같게 CORS 판정(preflight·리다이렉트·읽을 수 있는 헤더): 막힌 단계, Chromium 콘솔 메시지, 고칠 응답 헤더 |
| [httpcache](crates/httpcache) | 요청·응답 헤더만으로 RFC 9111 캐시 판정(공유·개인 캐시 저장 여부, 신선도 수명, 나이, 재사용·재검증과 조건부 헤더, 304 갱신), 조항 근거와 헤더 린트. npm `http-cache-semantics` 4.3.0을 quirk 30개로 정확 재현(6,036건 일치), Chromium 158 대표 사례 59건 대조 |

### 코덱·해시·이메일

| 크레이트 | 한 줄 정의 |
|---|---|
| [base32](crates/base32) | 정규형만 받는 RFC 4648 base32/base32hex |
| [base85](crates/base85) | Ascii85(PDF·git diff)와 RFC 1924 base85 |
| [qprint](crates/qprint) | quoted-printable(RFC 2045) 코덱, Python binascii와 일치 |
| [mimeword](crates/mimeword) | RFC 2047 encoded-word 헤더 디코더 |
| [uucode](crates/uucode) | uuencode/uudecode 라인 코덱 + begin/end 파일 봉투 |
| [maildate](crates/maildate) | RFC 5322 이메일 Date: 파서 |
| [checksum](crates/checksum) | CRC-32·CRC-32C·Adler-32·CRC-64/XZ |
| [fnv](crates/fnv) | FNV-1/FNV-1a 32·64·128비트, Go hash/fnv와 일치 |
| [shlex](crates/shlex) | POSIX 셸 단어 분리 + 셸 안전 인용, Python shlex와 일치 |

### 사무 문서·개인정보 (안올림: 파일을 올리지 않는 도구)

| 크레이트 | 한 줄 정의 |
|---|---|
| [kpii](crates/kpii) | 검증하는 한국 개인정보 탐지기(주민·외국인번호 검증숫자·880 바코드 제외, 전화, 카드 Luhn, 계좌 문맥, 주소, 이름) + 표시제한·전체·복원 가능한 가명 가리기 |
| [kmask](crates/kmask) | **개인정보 가리개**: AI·외주에 넘기기 전 글과 CSV에서 개인정보를 가리고 받은 답을 되돌리는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/kmask/dist/kmask.html)) + CLI. 옛 한글(CP949)·UTF-16 파일도 읽음 |
| [ooxmlscan](crates/ooxmlscan) | 엑셀(.xlsx)의 숨은 곳 41종(숨긴·아주 숨긴 시트, 숨긴 행·열, `;;;` 서식, 흰 글씨, 메모, 피벗 캐시, 외부 링크 값, 문서 속성, 사진 GPS 등)을 찾아 글 조각으로 내주고 지운 사본·가린 사본을 만드는 엔진. expat과 5만 문서 일치하는 XML 토크나이저 |
| [sendcheck](crates/sendcheck) | **보내기 전 점검** 제품: 엑셀 파일의 숨은 곳마다 개인정보가 몇 건인지 세고, 지우고 가린 사본을 만든 뒤 다시 점검한다. CLI + WASM, 브라우저 앱 [apps/sendcheck](apps/sendcheck) |
| [mailmerge](crates/mailmerge) | **문구 만들기**: 엑셀 명단으로 사람마다 이름을 넣은 단체 문자·메일 문구를 만든다. `{이름}이/가`처럼 쓴 조사를 이름의 받침(숫자는 읽는 소리, 대문자는 글자 이름)에 맞춰 고르고, EUC-KR 바이트로 단문(90)·장문(2,000)을 판정하고, 이모지·KS X 1001 밖 글자·빈 칸·휴대폰이 아닌 번호·앞의 0이 지워진 번호·잘못 쓴 메일 주소·두 번 받는 사람을 찾는다. CLI + WASM, 브라우저 앱 [apps/mailmerge](apps/mailmerge) |
| [hanenc](crates/hanenc) | 한국어 글자 저장 방식 엔진: UTF-8·UTF-16·CP949 판별(이유와 확신도 포함), WHATWG euc-kr과 다이제스트 일치하는 CP949 코덱(못 담는 글자 보고), Unicode 17 NFC/NFD/NFKC/NFKD, 윈도우 파일 이름 검사 |
| [zipkit](crates/zipkit) | 압축파일(ZIP) 엔진: 읽기(ZIP64, 데이터 디스크립터, 유니코드 경로 필드), 데이터를 건드리지 않고 이름만 다시 쓰기, 쓰기, DEFLATE 압축·풀기. 겹치는 항목(zip 폭탄 모양)은 거부. `no_std`·wasm |
| [zipfix](crates/zipfix) | **압축파일 이름 고치기**: 맥과 윈도우를 오가며 깨진 ZIP 속 한글 이름(자소 분리, CP949)과 `__MACOSX` 찌꺼기를 안의 데이터는 건드리지 않고 고치는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/zipfix/dist/zipfix.html)) + CLI |
| [ooxml](crates/ooxml) | 칸 값을 그대로 지키는 엑셀(.xlsx) 작성기와 판독기: 글자 칸·15자리 숫자·자릿수 서식·고정 머리글·거르기·시트 나누기·칸별 배경색. 표 1만 개 50만 칸을 openpyxl·LibreOffice가 그대로 읽음 |
| [xlsxread](crates/xlsxread) | 엑셀(.xlsx·.xlsm) 칸 판독 엔진: 값과 함께 엑셀 화면에 보이는 글자(`2024-01-15`, `00123`, `1,234.50원`)를 서식에서 되살리고 수식, 병합 칸, 숨긴 시트도 읽음. 엑셀을 읽는 앱들이 함께 씀. `no_std`·wasm |
| [xlslegacy](crates/xlslegacy) | 옛 엑셀(.xls) 판독 엔진: 은행·학교·관공서가 주는 세 종류(엑셀 97-2003·5.0/95 BIFF, HTML 위장 .xls, 엑셀 2003 XML)를 [xlsxread](crates/xlsxread)와 같은 표로 읽음. 수식과 캐시 값, 날짜 서식, 병합 칸, euc-kr. 암호 걸린 파일은 알아보고 알림. `no_std`·wasm |
| [mdparse](crates/mdparse) | AI 답변 마크다운을 Word·HWP용 문서 모델(문단, 굵게·기울임 런, 목록, 표, 각주, 수식)로 읽는 CommonMark 0.31.2 + GFM 파서. 공식 예제 652/652·672/672 바이트 일치, `**"인용"**을` 같은 한국어 강조는 CJK 개정안 레퍼런스와 4,028건 일치, 병적 입력 선형 시간 |
| [csvfix](crates/csvfix) | **CSV 엑셀 깨짐 고치기**: CSV를 엑셀에서 열면 깨지는 한글, 사라지는 0, 15자리 넘는 번호, 날짜로 바뀌는 값을 칸마다 미리 보여 주고, 값이 그대로 남는 .xlsx나 엑셀용·옛 프로그램용(CP949)·웹용 CSV로 바꾸는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/csvfix/dist/csvfix.html)) + CLI |
| [depositmatch](crates/depositmatch) | **입금 대조**: 통장 거래내역(은행에서 받은 .xls·.xlsx·CSV)과 명단을 맞춰 입금마다 누구 몫인지 이유와 함께 짝 짓고(보호자 이름, 형제가 한 번에 낸 돈, 나눠 낸 돈, 두세 달 치), 같은 이름·`하은맘`·`외1`처럼 애매한 입금은 후보와 추천을 보여 주고 버튼으로 정하게 하며, 안 낸 사람·결과 엑셀·입금자명을 기억한 명단을 주는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/depositmatch/dist/depositmatch.html)) + CLI |
| [docxwrite](crates/docxwrite) | 워드(.docx) 작성기: 제목은 Word 내장 "제목 1~6"(탐색 창·목차), 9단계 목록은 `numbering.xml`(1. 가. 1)), 표·인용·코드·링크, 한글 글꼴(맑은 고딕, eastAsia) 기본, 보고서·공문 양식. 무작위 문서 2,000개를 LibreOffice가 같은 구조로 읽고 ECMA-376 스키마 통과. `hwpxwrite`와 같은 문서 모델·JSON |
| [hwpxwrite](crates/hwpxwrite) | 한글(.hwpx) 작성기: 제목은 한글 "개요 1~6"(개요 보기·차례), 10단계 문단 번호(1. 가. 1) 가) (1) (가) ① ㉮), 표(머리 행 반복)·인용·코드·링크, 함초롬바탕·함초롬돋움 기본, 보고서·공문(휴먼명조, 공문 여백) 양식. 무작위 문서 1,000개를 python-hwpx 7.3.1이 OWPML 스키마·열기 안전 검사 통과로 같게 읽음. `docxwrite`와 같은 문서 모델·JSON |
| [aidoc](crates/aidoc) | **AI 답변을 한글·워드 문서로**: ChatGPT·Claude·Gemini 답변(마크다운이나 웹 화면 복사)을 붙여넣으면 `**`·`#`·`|---|` 없이 제목·목록·표·코드가 살아 있는 .hwpx와 .docx로. 기본·보고서(1. 가. 1) 제목 번호)·공문(항목 기호, 붙임, 끝., 날짜·금액 표기) 양식, 기호 없는 깨끗한 글 복사. 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/aidoc/dist/aidoc.html)) + CLI. `mdparse`·`docxwrite`·`hwpxwrite`·`gongmun`·`zipkit` 묶음 |
| [doctext](crates/doctext) | 문서 본문 추출 엔진: 워드(.docx)·한글(.hwpx)·ODT·TXT에서 문단과 제목 수준, 보이는 그대로의 목록 번호(`제1조`, `1.`, `가.`, `①`), 표(병합 칸 격자 유지), 각주·미주, 머리말·꼬리말을 따로, 변경 내용 추적은 반영·거부·둘 다 표시로, 숨은 글은 표시해 꺼냄. 옛 .hwp·.doc는 알아보고 HWPX·DOCX로 저장하라고 안내. LibreOffice가 저장한 무작위 문서 500개와 python-hwpx 문서 500개에서 원본 모델과 차이 0 |
| [secretmask](crates/secretmask) | **비밀 키 가리개**: 로그·설정을 AI·이슈·메신저에 붙이기 전 API 키·토큰·비밀번호·개인 키를 가리고 받은 답을 되돌리는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/secretmask/dist/secretmask.html)) + CLI(`--check`로 pre-commit·CI). 엔진 [secretscan](crates/secretscan)이 검증 숫자·키 수식으로 진짜형과 문서 예시를 가름, `--pii`로 한국 개인정보(kpii)도 |
| [pwko](crates/pwko) | 한국 사용자에 맞춘 **비밀번호 강도 검사** 엔진: 맞히는 데 드는 시도 횟수와 0~4점(zxcvbn 방식)에 영문 자판으로 친 한글(`dkssud` = 안녕), 한글·로마자 이름과 낱말, 한국식 생년월일·전화·주민등록번호 모양, 자판 따라 치기를 더해 무엇이 쉬운지 한국어로 설명. 유출 비밀번호 목록은 쓰지 않음. `no_std`, 의존성 0. 같은 낱말 목록의 zxcvbn 4.5.0과 2,062개 점수 일치, 두벌식 풀이는 파이썬 2차 구현과 11,172음절 일치. [데모 화면](apps/pwko)([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/pwko/dist/pwko.html), [WASM](crates/pwko-demo)) |
| [secretscan](crates/secretscan) | 비밀값 탐지·가리기 엔진: API 키와 토큰(GitHub·npm·PyPI·Slack·AWS 등), JWT, 개인 키, URL과 설정 속 비밀번호를 찾고, 검증 숫자와 키 수식으로 진짜 형식과 문서 예시를 가름. 일부·전체·되돌릴 수 있는 가리기 |
| [kakaolog](crates/kakaolog) | 카카오톡 대화 내보내기 판독 엔진: PC·안드로이드·아이폰 `.txt`(한국어·영어)와 PC·맥 `.csv`를 메시지 표(시각·보낸 사람·종류·글·원래 줄 번호)로 읽는다. 형식은 출처 달린 데이터 표([SPEC.md](crates/kakaolog/SPEC.md)), 메시지 안에 붙여 넣은 대화 줄은 고르지 않고 의심 표시(재현율: 한 줄 인용 99%, 묶음 99%) |
| [sheetmerge](crates/sheetmerge) | **엑셀 합치기**: 지점·반·월별 엑셀·CSV 수십 개(압축파일도)를 한 표로. 제목 줄 밑 머리글 찾기, 순서·이름이 다른 열 맞추기(`금액(원)`=`금액`, `연락처`↔`전화번호`는 물어봄), 합계·빈 줄·중복 빼기, 출처 열, 0과 긴 번호를 지키는 .xlsx나 CSV로 받는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/sheetmerge/dist/sheetmerge.html)) + CLI |
| [apidata](crates/apidata) | **공공데이터 엑셀로**: 공공데이터포털 같은 오픈API에서 받은 JSON·XML 응답(쪽별로 받은 여러 파일, EUC-KR·UTF-16도)을 한 표로. 목록(`item`) 찾기, 묶인 값은 `place.addr.road` 같은 열로, 배열은 열마다·한 칸에·줄마다, 코드와 앞의 0·긴 번호는 글자로 숫자는 숫자로, 인증키·호출 한도 같은 API 오류 코드와 받다 만 쪽을 쉬운 말로 알려 주고 .xlsx나 CSV로 받는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/apidata/dist/apidata.html)) + CLI |
| [tablediff](crates/tablediff) | 표 비교·합치기 엔진: 키 열 추천, 키나 순서로 짝지은 줄 차이와 바뀐 칸, 중복·빈 키, 옮긴 줄, 여러 표의 머리글 맞추기, 중복을 뺀 합치기. `no_std`·wasm |
| [satkit](crates/satkit) | SAT·MaxSAT 풀이 엔진: 브라우저에서도 도는 CDCL 풀이기, 부딪치는 조건 골라내기, DRAT 증명 출력과 검사기, 개수·가중치 조건 변환, 가중 MaxSAT. 자리 배치와 시험 감독 배정이 씀. `no_std` |
| [rostermodel](crates/rostermodel) | 근무표 조건 엔진: 필요 인원·경력자·금지 순서·연속 제한·휴무 수·요청·공정성을 가중 MaxSAT 식으로 바꾸고, 풀이를 근무표로 되돌리고, 어긴 조건을 말로 설명(`5일 D: 1명 부족 (필요 5명, 배정 4명)`). [dutyroster](crates/dutyroster)의 엔진. `no_std`·wasm |
| [seatplan](crates/seatplan) | **자리 배치·모둠 편성**: 떨어뜨리기·짝으로·앞쪽 줄·자리 고정·지난번 짝 피하기를 모두 지키고 남녀·수준을 고르게 맞춘 배치를 [satkit](crates/satkit)으로 찾고, 안 되면 부딪치는 조건만 골라(DRAT 증명 검사) 보여 주는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/seatplan/dist/seatplan.html)) + CLI. 다시 섞기, 손으로 바꾸기, 인쇄·엑셀·기록 파일 |
| [proctor](crates/proctor) | **시험 감독 배정**: 시험 시간표·교사 명단(과목, 담임 반, 감면 %, 빠지는 날)·고사실(정·부감독, 복도)을 엑셀로 넣으면 자기 과목 시간·담임 반·하루 최대·연속 교시를 모두 지키고 감면 비율대로 고르게(1교시·끝 교시, 정·부도) 나눈 배정을 [satkit](crates/satkit)으로 찾고, 안 되면 부딪치는 조건만 말로(DRAT 증명 검사) 보여 주는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/proctor/dist/proctor.html)) + CLI. 칸 고치기·고정하고 다시 배정, 인쇄용 엑셀 두 시트, 교사별 .ics |
| [choicealloc](crates/choicealloc) | 희망 배정 엔진: 지망 순위(또는 점수)와 정원으로 정해진 정책에서 가장 좋은 배정을 최소 비용 흐름으로 찾고, 최적성 증명서와 독립 검사기를 함께 줌. 학교에서 흔한 방식과 비교. 위원 배정과 동아리 배정이 씀. `no_std` |
| [panelassign](crates/panelassign) | **위원 배정·상담 시간 배정**: 지원자마다 심사위원 r명을 같은 소속·신고한 이해충돌은 빼고, 위원 정원을 지키며, 분야가 맞는 위원으로 채우는 배정(빈 자리 최소 → 분야 안 맞는 배정 최소 → 점수 합 최대 → 부담 고르게)을 최소 비용 흐름으로 찾고 최적성 증명서를 붙이는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/panelassign/dist/panelassign.html)) + CLI. 못 채운 자리는 "제척 n명, 정원 찬 위원 n명"으로 이유를 대고, 손 배정(앞에서부터)과 한 줄 비교. 상담·면접 시간 배정(1~3지망이나 구글 설문 체크박스, 배정 못 받는 사람 최소·1지망 최대), 안내 문구. 증명서 시트가 든 엑셀과 위원별 명단 .hwpx. [choicealloc](crates/choicealloc) 엔진 |
| [clubassign](crates/clubassign) | **동아리·방과후·선택과목 희망 배정**: 구글 설문지·네이버 폼 내보내기(그리드 "희망 동아리 [1지망]" 열, CP949 CSV, 엑셀)와 정원을 넣으면 "미배정 최소" 또는 "1지망 최대" 정책의 가장 좋은 배정을 [choicealloc](crates/choicealloc) 최소 비용 흐름으로 찾아 학교 방식(1지망 추첨 후 남은 자리, 추첨 순서대로 고르기)과 막대로 나란히 보여 주는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/clubassign/dist/clubassign.html)) + CLI. P31 600명에서 미배정 2명(흔한 방식은 추첨 20번 평균 72명). 철자 실수 묶기, 고정 배정·작년 동아리 제외·학년 우선, 공개 시드 추첨([drawproof](crates/drawproof)), 증명서 시트가 든 엑셀·동아리별 명단 .hwpx·CSV, 받은 엑셀을 다시 넣어 "최선"/"바뀐 결과" 확인 |
| [fairdraw](crates/fairdraw) | **공정한 추첨기**: 경품·주차·동호수·발표 순서·조 편성 추첨을 아무도 미리 정할 수 없고 누구나 다시 확인하게. 약속 번호를 먼저 공지하고, 추첨일 로또 번호와 주최자의 비밀을 섞어 뽑고, 검증 기록을 이 파일 하나에 붙이면 같은 결과인지·약속과 같은지 확인하는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/fairdraw/dist/fairdraw.html)) + CLI. 엑셀 명단, 전화번호 뒤 4자리, 등수별·대기 순번. [drawproof](crates/drawproof) 엔진 |
| [labelprint](crates/labelprint) | **주소 라벨·봉투 인쇄**: 엑셀 주소록(.xlsx·.xls·CSV·붙여넣기)을 시중 A4 라벨지(8-65칸)나 규격 봉투·대봉투에 칸 맞춰 찍는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/labelprint/dist/labelprint.html)) + CLI. 인쇄 전에 옛 6자리·앞자리 0이 빠진·시·도가 다른 우편번호, 군위군·전남광주통합특별시·인천 영종·검단 같은 바뀐 지역, 같은 분 두 번을 행 번호로 알림. 시작 칸, 우편번호 순서, 인쇄 위치 맞추기, 자로 잰 라벨지. 인쇄한 PDF에서 글자가 칸 안, 정한 자리 1 mm 안인지 검증 |
| [drawproof](crates/drawproof) | 검증 가능한 추첨 엔진: 비밀과 명단을 먼저 약속하고, 나중에 정해지는 공개 값을 섞어 치우침 없이 뽑고(SHA-256), 누구나 다시 확인할 수 있는 글 기록을 남김. `no_std` |
| [img2pdf](crates/img2pdf) | **사진을 PDF로**: 서류 사진·스캔·캡처 여러 장을 PDF 하나로. JPEG은 그림 데이터를 한 바이트도 바꾸지 않고 넣고(화질 손실 0), 휴대폰 EXIF 방향대로 바로 세우고, 위치정보·촬영 정보는 빼고, 용량 상한을 주면 그 안으로 줄이는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/img2pdf/dist/img2pdf.html)) + CLI. 자르기·비스듬한 문서 펴기, pypdf·poppler로 검증 |
| [gongmun](crates/gongmun) | 공문서 표기 점검·자동 수정 엔진: 날짜 `2026. 12. 9.`·틀린 요일, 24시각제 시각, 금액 `금113,560원(금일십일만삼천오백육십원)`과 한글 불일치, 항목 기호 1.→가.→1)→가)→(1)→(가)→①→㉮, `끝.`·붙임, 쌍점·쉼표·괄호와 괄호 뒤 조사, 맞춤법·띄어쓰기·다듬은 말·극존칭. 규칙마다 2025 행정업무운영 편람 쪽수 |
| [hangulkit](crates/hangulkit) | 한글 처리 엔진(es-hangul 2.4.0과 같은 결과): 자모 분해·조합, 초성 검색(`ㄱㅅ`→`검색`), 받침, 조사(`URL`+으로/로→`URL로`), 숫자·금액 읽기와 되읽기, 공문서 금액 `금113,560원(금일십일만삼천오백육십원)`, 표준 발음, 로마자 표기, 두벌식 자판 변환. es-hangul 자체 테스트 965건·무작위 9,000건 차분 일치, 로마자 표기법 공식 예시 94건 대조, [C 헤더·WASM·JS 래퍼](crates/hangulkit-ffi) |
| [dutyroster](crates/dutyroster) | **근무표 짜기**: 병동 3교대·2교대·당직 근무표를 조건(필요 인원, 경력자, 금지 순서, 연속 제한, 휴무 수, 요청, 공정성)을 [rostermodel](crates/rostermodel) 규칙으로 바꿔 MaxSAT([satkit](crates/satkit))으로 짜고, 사람이 모자라면 부족한 자리를 알려 주며, 손으로 고친 칸을 다시 점검하는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/dutyroster/dist/dutyroster.html)) + CLI |
| [icskit](crates/icskit) | **달력 파일(.ics)** 엔진: 구글·애플·삼성·아웃룩·네이버 달력이 똑같이 가져가는 .ics 작성(한글 글자를 자르지 않는 75바이트 줄 접기, 서울 시간대 정의, 하루 종일 일정의 끝 날짜, 다시 가져와도 겹치지 않는 UID, 알림), 아무 .ics 판독, 앱이 거부하거나 일정이 빠지고 겹치고 시각이 밀리고 한글이 깨질 곳 28가지를 한국어로 알림. `no_std`, 의존성 0. 파이썬 icalendar 7.3.3과 같은 판독(기록 일정 130개, 두 작성기의 새 달력 600개) |
| [gongmunapp](crates/gongmunapp) | **공문서 점검기**: 공문 본문을 붙여 넣으면 편람 표기 위반마다 밑줄과 이유·근거 쪽수를 보여 주고, 하나씩·종류별·전부 고쳐 처음 글과 비교한 뒤 복사하는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/gongmun/dist/gongmun.html)) + CLI. 금액 한글 변환, 날짜·시각 변환, 민원 문서 모드 |
| [neiscount](crates/neiscount) | 학교생활기록부 글자수 엔진: 나이스 바이트(기재요령 각주대로 한글 3·영문·숫자 1·엔터 1), 학교급·학년도별 영역 한도(2024 고, 2025·2026 초·중·고), 한도에 맞춰 문장 끝에서 자르기, 기재요령이 금지한 표현 16개 범주(공인어학시험·교외대회·대학명·부모 직업 등)를 근거 쪽수와 함께 찾음. 규칙은 학년도별 데이터 파일 |
| [saenggibu](crates/saenggibu) | **생기부 점검기**: 학교생활기록부 문장의 나이스 바이트를 영역 한도와 비교하고 기재요령이 금지한 표현에 밑줄과 근거 쪽수를 다는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/saenggibu/dist/saenggibu.html)) + CLI. 한도에 맞춰 문장 끝에서 자르기, 반 전체 엑셀·CSV를 점검해 문제 칸을 칠하고 메모를 단 결과 엑셀. 규칙은 학년도마다 바뀌므로 화면의 학년도를 확인 |
| [vcardkit](crates/vcardkit) | 연락처 파일(.vcf) 엔진: 엑셀 표(이름·휴대폰·이메일·소속·생일·그룹 칸, 한글·영어 제목)에서 아이폰·안드로이드·구글·네이버가 똑같이 가져가는 vCard 3.0(옛 휴대폰·아웃룩용 2.1, 4.0도)을 쓰고(75바이트 줄 접기와 2.1 QUOTED-PRINTABLE이 한글 글자를 자르지 않음: 11,172자 × 75자리 전수, 남궁·제갈 같은 두 글자 성, 전화번호 한 형식, 같은 입력은 같은 바이트·같은 UID), 애플·구글·삼성·아웃룩이 내보낸 .vcf와 UTF-16 파일을 읽고, 휴대폰이 거부하거나 연락처가 빠지거나 겹치거나 한글이 깨질 곳 30가지를 한국어로 알려 줌. Python vobject 0.9.12와 연락처 119개 일치. `no_std`·wasm |
| [fname](crates/fname) | 파일 이름 규칙 엔진: 윈도우·맥·리눅스·OneDrive가 받지 않는 이름(예약어 `CON.txt`, 끝의 `.`, 금지 문자, 길이)을 출처 단 표로 검사, 찾아 바꾸기(`*`·`?`)·번호·날짜·복사 흔적 지우기·명단 틀 `{학번}_{이름}` 규칙 줄, 한국어 이름 명단 짝짓기(가장 긴 일치, 경계, 동명이인은 "확인 필요"), 겹치지 않고 순환(a→b, b→a)도 임시 이름으로 푸는 바꾸기 계획과 정확한 되돌리기. 이름을 직접 바꾸지는 않음 |
| [renamer](crates/renamer) | **파일 이름 일괄 정리**: 걷은 과제·사진·스캔 서류의 이름을 규칙 줄(복사본 표시 지우기, 찾아 바꾸기, 번호, 찍은 날짜, 공백 정리), 엑셀 대응표(옛 이름 → 새 이름), 명단 틀(`{학번}_{이름}_{과제}`, 엑셀 명렬표에서)대로 한꺼번에 바꾸고, 미리 보기에서 겹침·명단에 없음·확인 필요·과제를 안 낸 사람을 짚는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/renamer/dist/renamer.html)) + CLI. 크롬·엣지는 고른 폴더에서 바로 바꾸고(맞바꾸기는 임시 이름을 거침) 되돌리기 목록(.csv)으로 되돌림, 다른 브라우저는 이름 바꾼 사본 zip. 엔진 fname·xlsxread·jpegmeta·zipkit·hanenc, 앱 경로 계획이 fname과 같음을 확인 |
| [sheetmap](crates/sheetmap) | **양식 변환 규칙** 엔진: 주문서를 택배·마켓 업로드 양식으로 바꾸는 레시피(버전 있는 JSON: 출력 열마다 단계, 취소 줄 빼기·한 칸 여러 상품 펼치기·중복 빼기·정렬). 전화(+82·빠진 0·전각)·우편번호 5자리·날짜(오전/오후·엑셀 일련번호)·숫자 정리, 못 고친 값은 그대로 두고 알림, 레시피를 한국어로 설명. 파이썬 2차 구현과 400만 입력 일치 |
| [sheetform](crates/sheetform) | **양식 변환기**: 쇼핑몰 주문서를 택배사 업로드 양식으로, 직원 명단을 다른 시스템 양식으로 바꾸는 규칙을 한 번 만들어 두고 다시 쓰는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/sheetform/dist/sheetform.html)) + CLI. [sheetmap](crates/sheetmap) 엔진 |
| [treeflat](crates/treeflat) | **JSON·XML을 표로 펼치기** 엔진: 공공데이터포털(data.go.kr)·서울 열린데이터광장·odcloud API 응답에서 기록 목록을 찾아 한 기록 = 한 줄, 아래 경로 = 열로 펼침. 숫자·글자를 쓰인 그대로 두고(`00123`, `"    82,500"`) 열마다 숫자/글자(이유: 코드처럼 보임·섞임 등)를 판정, 배열은 번호·한 칸에 합치기·줄로 펼치기, 여러 페이지 합치기, API 오류 코드를 한국어로 설명. 자체 JSON·XML 판독기(의존성 0). 파이썬 2차 구현과 같은 표, 배열 없는 JSON은 pandas `json_normalize`와도 같은 칸 |
| [stampcut](crates/stampcut) | **도장·서명 배경 제거**: 스캔·휴대폰 사진의 도장·서명에서 종이와 그림자를 지우고 잉크만 남겨, 정한 mm·DPI(PNG `pHYs` 기록)의 투명 PNG로 만드는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/stampcut/dist/stampcut.html)) + CLI. 잉크 색 고르기·통일, 회전·자르기, 여러 장 ZIP. 받은 파일이 엔진 결과와 바이트 단위로 같음 |
| [inkmask](crates/inkmask) | 도장·서명의 **잉크만 남기는** 엔진: 그림자와 조명 기울기를 걷어 내고 잉크 색을 찾아 종이를 투명하게. 정수 연산만 써서 네이티브와 wasm의 결과가 바이트 단위로 같음. `no_std`·wasm |
| [wdiff](crates/wdiff) | 한국어 문서 비교 엔진: 계약서·규정 두 판에서 바뀐 곳을 어절·글자 단위로 짚고(`30일 → 60일`, `9,400,000원 → 9,900,000원`) 금액·날짜·기간·비율·조항 번호 변경을 따로 표시. 문단 patience 정렬 → 어절 Myers → 글자 차이, 옮긴 문단(번호 바뀐 조항 포함), 띄어쓰기·숫자 표기만 바뀐 곳 거르기. 100쪽 25 ms |
| [simdoc](crates/simdoc) | 여러 글 사이 **같은 구간 찾기** 엔진: 모든 글 쌍에서 겹치는 구간을 원문 위치로 돌려줌(위노잉, MOSS 방식). 띄어쓰기·문장 부호·대소문자가 달라도 19자 이상 겹치면 반드시 찾고, 과제 안내문처럼 모두에게 있는 글은 뺌. `no_std`·wasm |
| [copycheck](crates/copycheck) | **과제 서로 베낀 곳 찾기**: 학생 과제 수십 편(한글 .hwp·.hwpx, 워드 .docx, ODT, PDF, TXT를 섞어도 되고, 폴더나 학습 플랫폼에서 받은 압축파일 그대로)에서 학생 글끼리 같은 구간을 찾아 많이 겹친 짝부터 보여 주고, 두 글을 나란히 놓아 같은 곳을 칠하는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/copycheck/dist/copycheck.html)) + CLI. 띄어쓰기·문장 부호를 바꿔도 19자 이상 같으면 반드시 찾고, 과제 안내문처럼 모두가 받은 글은 빼며, 세 사람이 나눠 가진 글은 누구를 거쳤을 수 있는지 알려 줌. 베꼈는지 판정하지 않고 같은 곳과 위치만 보여 줌, 엑셀로 받기. `simdoc`·`doctext`·`hwp5read`·`pdfpages`·`pdftext`·`zipkit`·`hanenc`·`ooxml` 묶음 |
| [sheetdiff](crates/sheetdiff) | **엑셀 비교**: 명단·재고·정산 파일의 옛 판과 새 판에서 추가된 줄, 삭제된 줄, 바뀐 칸을 찾아 색칠한 .xlsx 보고서로 주는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/sheetdiff/dist/sheetdiff.html)) + CLI. 키 열 추천, 머리글 행·열 순서 맞추기, CSV(CP949)와 엑셀 섞어 비교 |
| [pseudocheck](crates/pseudocheck) | **가명처리 적정성 검사**: 엑셀·CSV 자료에서 나이·성별·지역·날짜 조합으로 혼자 드러나는 사람과 k명 미만 무리를 세고, 어디까지 뭉개면 k-익명성(과 l-다양성)을 맞추는지 최소 통과 조합을 모두 표로 보여 주는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/pseudocheck/dist/pseudocheck.html)) + CLI. 식별자 열 지우기, 생년월일→나이, 주소 표기 흔들림, 읽지 못한 값 보고, 처리 내역 시트가 든 엑셀과 검토 보고서(.hwpx/.docx). 적정 여부는 판정하지 않음 |
| [doccompare](crates/doccompare) | **문서 비교**: 계약서·규정·보도자료의 옛 판과 새 판(워드 .docx, 한글 .hwp·.hwpx, ODT, PDF, TXT, 붙여넣은 글을 섞어도 됨)에서 바뀐 곳을 낱말·글자 단위로 짚고, 금액·날짜·기간·비율·조항 번호 변경을 맨 위에 모아 "제5조(대금 지급) · 표 1 · 2행 3열"처럼 위치와 함께 보여 주는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/doccompare/dist/doccompare.html)) + CLI. 나란히·한 줄 보기, 옮긴 문단, 변경 추적 수락·거부, PDF는 줄을 문단으로 잇고 머리말·쪽 번호를 빼고 읽음(스캔 PDF는 안내), 인쇄용 보고서·CSV. `wdiff`·`doctext`·`hwp5read`·`pdfpages`·`pdftext`·`zipkit`·`hanenc` 묶음 |
| [piscan](crates/piscan) | **내 PC 개인정보 파일 찾기**: 폴더를 고르면 안의 엑셀(.xlsx·.xls)·한글(.hwp·.hwpx)·워드(.docx)·ODT·파워포인트(.pptx)·PDF·CSV·TXT와 ZIP 속 문서까지 열어 주민등록번호·외국인등록번호(여권·운전면허·카드·계좌번호도)가 든 파일을 찾고, '-'가 있거나 열 제목이 주민등록번호인 값은 **확실**, 13자리 숫자만 있는 값은 **확인 필요**로 나눠 가린 예시와 위치("명단 B3", "2쪽", "표 1 (3행 2열)")와 함께 보여 주는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/piscan/dist/piscan.html)) + CLI. 스캔 PDF·암호 문서·손상 파일·옛 .doc·.ppt는 '읽지 못함'과 이유로 따로 알리고, 암호를 알면 넣어 다시 살펴보며(짐작하지 않음), 결과는 값을 가린 엑셀로, 고른 파일은 AES-256 암호 ZIP 사본으로 묶는다(지우지는 않음). `kpii`·`xlsxread`·`xlslegacy`·`doctext`·`hwp5read`·`pdfpages`·`pdftext`·`lockkit`·`zipkit`·`cfbkit`·`hanenc`·`ooxml` 묶음 |
| [hwp5read](crates/hwp5read) | 한글 **.hwp(HWP 5.0) 본문 읽기** 엔진: 문단(개요 번호 1.·가.·글머리표 재구성), 표(합친 칸·캡션·표 안의 표), 머리말·꼬리말, 각주·미주, 글상자, 그림 참조를 doctext와 같은 블록 모형으로, 굵게·기울임·크기·정렬까지. 암호·배포용·DRM 문서는 판별해 안내만. 옛한글 PUA는 그대로 두고 경고. pyhwp 샘플과 옛한글 자리 뺀 일치 1.0000, 보도자료 23건 pdftotext 대조 가중 평균 0.992 |
| [hwpconv](crates/hwpconv) | **한글(.hwp) 문서를 HWPX·워드·텍스트로**: 한컴오피스 없이 .hwp를 한글 HWPX(.hwpx), 워드(.docx), 마크다운, 텍스트로 바꾸고 문서 속 그림을 원래 파일 그대로 zip으로. 여러 파일은 zip 하나로. 표(합친 칸·표 안의 표·캡션), 굵게·기울임·밑줄·취소선·크기·글꼴, 정렬, 번호, 각주, 그림을 옮기고 빠지는 것(수식·도형·쪽 배치)은 파일마다 변환 보고서로. 암호·배포용·DRM 문서는 이유와 푸는 방법을 알리고 멈춤. 보도자료 23건을 앱 경로로 바꿔 LibreOffice·doctext로 다시 읽은 글자가 원문과 1.0000, 표 257개 행·열 일치. 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/hwpconv/dist/hwpconv.html)) + CLI. `hwp5read`·`docxwrite`·`hwpxwrite`·`zipkit` 묶음 |
| [cfbkit](crates/cfbkit) | MS **복합 문서(CFB) 그릇** 엔진: 옛 엑셀 .xls·옛 워드 .doc·.ppt·암호 걸린 오피스 파일·한글 .hwp가 쓰는 그릇을 스트림 경로 → 바이트 맵으로 읽고 쓴다. 버전 3·4, DIFAT, 미니 스트림, 저장소 중첩, 순환·범위 밖·겹친 사슬·거짓 크기는 오류(손상된 스트림만 표시), 레드-블랙 디렉터리, 같은 입력이면 같은 바이트. LibreOffice가 cfbkit이 쓴 .xls(CSV 값)·.doc·암호 .xlsx·8 MB DIFAT 파일을 열고, 공개 시험 파일 6개를 LibreOffice와 같게 읽음. `no_std`·wasm |
| [mp4kit](crates/mp4kit) | 동영상 그릇(MP4·MOV) 엔진: 프레임·소리 조각마다 위치·크기·시각·키프레임을 표에서 읽고(B 프레임, 회전, 편집 목록, 조각 MP4·크롬 녹화 파일, HEVC .mov), 재생 시각을 ffprobe와 패킷 단위로 똑같이 계산. 브라우저가 다시 부호화한 H.264와 원본 AAC를 목차(moov)가 앞에 오는 MP4로 담는다(4GB 넘으면 co64). 압축을 풀거나 부호화하지는 않음 |
| [vidshrink](crates/vidshrink) | **동영상 용량 줄이기**: 휴대폰 동영상을 과제·공모전·보험 청구·메신저의 "n MB 이하"에 맞게. 브라우저 WebCodecs로 다시 압축(H.264)하고 소리(AAC)는 다시 압축하지 않고 원본 그대로 복사, 세로 영상의 회전과 장면 시각(가변 프레임 포함)을 지키는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/vidshrink/dist/vidshrink.html)) + 계획·점검 CLI. 아이폰 HEVC는 브라우저가 풀 수 있을 때만, ffprobe·ffmpeg로 검증 |
| [chatlog](crates/chatlog) | **카톡 대화 정리**: 카카오톡 대화 내보내기 파일(PC·안드로이드·아이폰 .txt, .csv, 휴대폰 .zip)을 사람·기간·낱말·종류로 찾고 참여도를 보며, 원래 줄 번호와 원본 SHA-256·만든 시각이 붙은 증거용 문서(인쇄용 HTML, 엑셀)로 받는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/chatlog/dist/chatlog.html)) + CLI. 붙여 넣은 대화일 수 있는 메시지는 지우지 않고 "원본 N번째 줄 확인"으로 표시, 이름·전화번호 가리기 |
| [pdfpages](crates/pdfpages) | PDF 페이지 엔진: 페이지를 그리지 않고 객체 그대로 합치기·나누기·고르기·순서 바꾸기·돌리기(글자는 글자로, 글꼴·그림은 바이트 그대로, 400쪽 5 ms), 사진(JPEG 무손실 통과, Adobe CMYK, PNG)을 PDF로, 그림 목록·교체, 객체·내용 스트림 읽기(Flate·LZW·A85·AHx·RL), 증분 저장 판 목록, 암호 훅. 손상 파일 복구 스캔, 퍼징·메모리 상한, pypdf·poppler(pdfunite·pdfseparate·pdfimages)로 검증. `no_std`·wasm |
| [pdfmerge](crates/pdfmerge) | **PDF 합치기·나누기**: PDF를 합치고, 나누고, 쪽 순서를 바꾸고, 돌리는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/pdfmerge/dist/pdfmerge.html)) + CLI. 파일은 그 컴퓨터 밖으로 나가지 않음 |
| [pdftext](crates/pdftext) | PDF **글자·표 꺼내기** 엔진: 내용 스트림을 해석해 글자마다 유니코드·위치·크기·방향(ToUnicode, UniKS·CP949(UHC) 같은 미리 정의된 CMap, Differences, 표준 14 글꼴 폭), 줄·낱말, 테두리 선 격자와 정렬선으로 표 칸 되살리기(병합 칸은 span). 한컴 겹쳐 찍기 제거(목차 점선은 유지), 대응 없는 코드는 지어내지 않고 개수만. 가린 PDF 검사용 칠하기 기록(maskcheck 판정 P33 15/15). 정답 1,441/1,441, 표 칸 100%, 공개 한컴 PDF 234쪽 pdftotext와 글자 99.99% 이상, 네이티브 550만·wasm 520만 글자/초. `no_std`·wasm |
| [lockkit](crates/lockkit) | 암호를 **아는** 파일 열기·걸기 엔진: 엑셀·워드·파워포인트(MS-OFFCRYPTO Agile·Standard 열기, 엑셀 2010+ 방식 AES-256·SHA-512 10만 회·HMAC 걸기), 압축파일 WinZip AES(AE-1·AE-2 열기·걸기, 옛 ZipCrypto 열기), PDF 표준 보안 R2~R6(RC4·AES-128·AES-256 열기, AES-256·AES-128 걸기, pdfpages 암호 훅). AES·SHA-1/2·MD5·RC4·HMAC·PBKDF2 직접 구현(FIPS·RFC 시험값 307개). MS 오피스·LibreOffice·libarchive·Info-ZIP·pypdf가 만든 파일을 열고, 엔진이 건 파일을 LibreOffice·poppler·pypdf가 연다. 암호 추측·복구·권한 제한 벗기기는 하지 않음. wasm32에서 SHA-512 10만 회 36~47 ms. `no_std`·wasm |
| [photosort](crates/photosort) | **사진 정리**: 휴대폰·카메라·카톡·캡처에서 모인 사진과 동영상을 찍은 시각(EXIF·HEIC·아이폰 MOV·MP4·파일 이름·수정 시각, 근거 표시)으로 `2026-03-02_143015.jpg`처럼 이름 짓고 연/월 폴더로 나누고, 똑같은 파일(SHA-256)과 비슷한 사진(돌려도 찾는 dHash)을 골라 남길 것을 고른 뒤 정리된 사본을 ZIP으로(크롬은 폴더에 바로) 주는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/photosort/dist/photosort.html)) + CLI. 원본은 건드리지 않음, Pillow·ffprobe로 검증 |
| [jpegmeta](crates/jpegmeta) | 사진 정보 엔진: JPEG·PNG·WebP의 EXIF·위치·XMP를 다시 압축하지 않고 지우고(그림 바이트는 그대로), JPEG·PNG에 DPI를 적음. HEIC·AVIF는 사진 정보와 방향을 읽기만. `no_std`·wasm |
| [maskcheck](crates/maskcheck) | **가린 사진·PDF가 정말 가려졌나** 판정 엔진: 사진 상자가 불투명인지(JPEG 잡음 문턱 1.3), 아니면 반투명·모자이크(블록 크기)·흐림인지, 손대지 않은 상자 찾기, 가리기 전 EXIF 썸네일 대조. PDF 칠하기 기록에서 덮개 밑 글자·반투명 덮개·그림 위 덮개(픽셀 남음)·가린 스캔 위 OCR 글자층·적용 안 한 Redact, 증분 저장 이전 판(difflib와 같은 단계). 숨은 글자는 돌려주지 않고 자리와 개수만. P32·P33 고정 파일 17/17, 카드 100장 불투명 판정 1,100/1,100. `no_std`·wasm |
| [safecopy](crates/safecopy) | **신분증 사본 안전하게**: 신분증 사진을 네 모서리로 반듯하게 펴고, 종류(주민등록증·운전면허증·여권 MRZ까지·외국인등록증)에 맞는 칸을 **불투명하게** 칠하고, 받는 곳·용도·날짜 워터마크를 새겨 메타데이터 없이 JPEG·PNG·PDF·암호 PDF(AES-256)로 받는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/safecopy/dist/safecopy.html)) + CLI. 받기 직전에 결과 파일을 maskcheck·jpegmeta로 다시 검사해 통과해야만 저장. "검사만"은 남이 가린 사진·PDF에서 반투명·모자이크·흐림·가리기 전 썸네일·덮개 밑 글자·이전 판을 찾되 글자는 보여 주지 않음(P32 함정 5종, P33 함정 9개·정답 5개) |
| [surveystat](crates/surveystat) | 설문 응답 정리 엔진: 구글 설문지·네이버 폼 응답 표에서 문항 유형(객관식·체크박스·말 척도·숫자 척도·그리드·숫자·자유 응답·날짜·응답 시각)을 이유와 함께 추정하고, 보기 안 쉼표(`기타(학원, 과외 등)`) 때문에 쉼표로 자르면 60.6%가 틀리는 체크박스 응답을 보기를 배워 0개 틀리게 나눈다. 기타 직접 입력은 따로, 빈도·비율(분모는 답한 사람, 0.5 위로 반올림), 정확한 평균·표준편차·중앙값, 학년별 교차표, 그리드 표, '없음'을 뺀 자유 응답. 설문 30개 411문항 유형 411/411, 수치 32,117개가 pandas·정확한 분수와 일치, P30 380/380. `no_std`·wasm |
| [surveyreport](crates/surveyreport) | **설문 결과 보고서**: 구글 설문지·네이버 폼·엑셀 응답 파일(CSV 어느 한글 인코딩이든, .xlsx)을 넣으면 문항별 표와 ■ 막대, 학년(또는 아무 문항)별 교차표가 든 한글(.hwpx)·워드(.docx)·엑셀(.xlsx) 보고서를 만드는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/surveyreport/dist/surveyreport.html)) + CLI. 쉼표가 든 체크박스 보기(엑셀로 나누면 P30에서 46.0% 틀림)를 응답에서 배우거나 붙여 넣은 목록으로 세고, 이름·연락처 열은 빼고, 자유 응답 속 전화번호 등은 `010-****-5678`로 가리고, 5명 미만 집단은 `응답 적음` |
| [kanon](crates/kanon) | **k-익명성·l-다양성** 엔진: 표 자료(행 = 사람)에서 혼자인 사람·k명 미만 무리·l 미만 무리를 세고, 나이(5·10·20세)·날짜(월·분기·연)·지역(시군구→시도→권역, 법정동코드 2026-09-29 표: 일반구는 시로, 강원도·전라북도·광주·전남 옛 이름, 2026 인천 분구는 동으로)·우편번호·직업분류·사용자 대응표 계층의 격자에서 최소 통과 조합을 모두 찾아(가운데부터 반씩 방문, 아래 무리 표를 합치는 롤업) 지운 행·무리 수·손실과 함께 보여 주고 고른 조합으로 바꾼다(지움·`*`). 파이썬 전수 오라클과 58개 설정 일치, 10만 명·준식별자 8개 5.3초(wasm 7.8초). 적정 여부와 결합 위험은 재지 않음. `no_std`·wasm |
| [tplfill](crates/tplfill) | **명단으로 양식 채우기** 엔진: 워드(.docx)·한글(.hwpx) 양식의 `{{이름}}`·`{{금액:쉼표}}`를 맞춤법 표시·책갈피·서식 차이·하이퍼링크·변경 추적으로 여러 조각에 걸쳐 있어도 찾아 첫 조각의 서식 그대로 채우고, 워드 MERGEFIELD·내용 컨트롤, 한글 누름틀, 대체 글자로 지목한 사진도 채움. 사람마다 한 파일과 인쇄용 합본(사람마다 새 쪽, 쪽 번호 1부터), 한글 미리보기 글 다시 쓰기. 양식 19종 × 300명에서 조각별 바꾸기는 34%, tplfill은 전부; LibreOffice PDF 4,800쪽 = 사람 수 × 양식 쪽 수. wasm32에서 .docx 300개를 압축까지 0.25초 |
| [photofit](crates/photofit) | **사진 용량·규격 맞추기**: 원서·채용·여권 신청용 증명사진을 3.5×4.5cm·413×531·200KB 이하 같은 규격에 맞추는 오프라인 HTML 한 파일([내려받기](https://github.com/Perdume/proofworks/raw/main/apps/photofit/dist/photofit.html)) + CLI. 얼굴 안내선으로 자르고 상한 이하 최고 화질을 찾으며, 화질 그대로 위치정보만 지우기(jpegmeta), 여러 장은 ZIP |

#### 보내기 전 30초 점검

엑셀 파일을 메일·단톡방·홈페이지에 올리기 전에 [`apps/sendcheck/dist/sendcheck.html`](apps/sendcheck/dist/sendcheck.html)을 내려받아 더블클릭하고 파일을 끌어다 놓는다. 인터넷이 없어도 되고 파일은 그 컴퓨터 밖으로 나가지 않는다. 화면은 "보이는 곳 / 숨은 곳" 두 단으로, 숨긴·아주 숨긴 시트, 숨긴 행·열, 필터로 가린 행, `;;;` 서식, 흰 글씨, 메모와 작성자, 피벗 표에 남은 원본, 외부 링크 값, 문서 정보(작성자·회사), 사진 위치 같은 숨은 곳마다 무엇이 몇 개 있고 그중 개인정보(이름·주민번호·전화·주소 등)가 몇 건인지 가린 예시(`홍*동`, `010-****-5678`)와 함께 보여 준다. **보내도 되는 사본 만들기**를 누르면 보이는 값을 바꾸지 않는 숨은 곳은 지우고(수식이 쓰는 숨긴 시트는 남긴다), 남는 숨은 곳의 개인정보는 가린 뒤, 만든 사본을 다시 점검해 "숨은 곳의 개인정보 106건 → 0건"처럼 보여 준다. 명령줄에서는 `sendcheck check 명단.xlsx`, `sendcheck copy 명단.xlsx 명단-보내기용.xlsx`.

#### 이름 넣은 단체 문자 만들기

학부모·고객 명단으로 단체 문자나 메일을 보내기 전에 [`apps/mailmerge/dist/mailmerge.html`](apps/mailmerge/dist/mailmerge.html)을 내려받아 더블클릭하고 명단(.xlsx, .xls, .csv)을 끌어다 놓거나 엑셀에서 표를 복사해 붙여 넣는다. 인터넷이 없어도 되고 명단은 그 컴퓨터 밖으로 나가지 않는다. `{보호자}님, {학생}이/가 3월 현장학습에 가요.`처럼 쓰면(열 이름 단추를 누르면 `{열}`이 들어간다) 사람마다 `김영희님, 김민수가 …`, `박정우님, 이서연이 …`처럼 조사까지 맞춘 문구와 바이트(단문·장문)가 바로 보이고, 빈 칸, 받는 사람이 없거나 휴대폰 번호가 아닌 줄, 엑셀이 앞의 0을 지운 번호(`1034567890` → `010-3456-7890`), 두 번 받는 사람, 이모지처럼 문자로 가지 않는 글자가 몇 행에 있는지 나온다. **문구 고치기**는 이모지를 비슷한 기호로 바꾸거나 지우고 한 가지로 쓴 조사(`{이름}은`)를 `{이름}은/는`으로 바꾼다. **엑셀로 받기**는 받는 사람·문구·바이트·확인할 점이 한 줄씩 든 파일을 만든다. 명령줄에서는 `mailmerge check -t '{이름}님 …' 명단.xlsx`, `mailmerge make -t '…' 명단.xlsx`, `mailmerge count '문구'`.

#### 공문 보내기 전 표기 점검

기안하기 전에 [`apps/gongmun/dist/gongmun.html`](apps/gongmun/dist/gongmun.html)을 내려받아 더블클릭하고 한글 프로그램에서 복사한 본문을 붙여 넣는다. 인터넷이 없어도 되고 글은 그 컴퓨터 밖으로 나가지 않는다. `2026.12.9(목)`, `오후 3시`, `113,560원`, `일시 : `, 건너뛴 항목 기호, 빠진 `끝.`처럼 「행정업무운영 편람」에 어긋난 곳마다 밑줄과 이유, 근거 쪽수(2025 편람·경기도교육청 안내)를 보여 주고, **전부 고치기**를 누르면 `2026. 12. 9.(수) 15:00`, `금113,560원(금일십일만삼천오백육십원)`, `일시: `, `  끝.`으로 고친 뒤 처음 글과 비교해 보여 준다. 오전·오후 없는 `3시`처럼 사람이 판단할 것은 고치지 않고 알려 준다. 금액 한글 변환과 날짜·시각 변환 탭이 있고, 민원 문서는 존칭을 허용하는 설정이 있다. 명령줄에서는 `gongmunapp check 공문.txt`, `gongmunapp fix 공문.txt -o 고친공문.txt`.

#### CSV를 엑셀에서 깨지지 않게

받은 CSV를 엑셀에서 열기 전에 [`apps/csvfix/dist/csvfix.html`](apps/csvfix/dist/csvfix.html)을 내려받아 더블클릭하고 CSV 파일을 끌어다 놓는다(여러 개, 붙여넣기도 된다). 인터넷이 없어도 되고 파일은 그 컴퓨터 밖으로 나가지 않는다. 화면은 "엑셀에서 바로 열면 한글이 깨지고, 14칸의 값이 바뀌어요"처럼 무엇이 몇 칸 바뀌는지와 예(`01012345678 → 1012345678`, `1234567812345678 → 1.23457E+15`, `1-2 → 날짜`)를 보여 주고, 표 미리보기에서 바뀌는 칸을 빨갛게 표시한다. **바꿔서 받기**를 누르면 번호 열은 글자로 지키고 계산할 숫자는 숫자로 남긴 엑셀 파일이 저장된다. 관공서·은행에 올릴 옛 방식(CP949) CSV, 웹용 CSV로도 받을 수 있다. 명령줄에서는 `csvfix check 고객.csv`, `csvfix convert 고객.csv`.

#### 통장 입금을 명단과 맞추기

학원비·회비·모임비를 받은 뒤 [`apps/depositmatch/dist/depositmatch.html`](apps/depositmatch/dist/depositmatch.html)을 내려받아 더블클릭하고, 인터넷뱅킹에서 받은 거래내역(.xls·.xlsx·CSV)과 명단(엑셀, CSV, 엑셀에서 복사해 붙여 넣은 표, 이름만 적은 줄)을 끌어다 놓는다. 인터넷이 없어도 되고 파일은 그 컴퓨터 밖으로 나가지 않는다. 입금자명이 이름이나 보호자 이름과 같거나 `이영희3월`, `김철수 회비`처럼 이름 옆에 흔한 말만 붙어 있으면 입금마다 누구 몫인지 이유와 함께 맞추고, 형제가 한 번에 낸 돈은 나누고 두 번에 나눠 낸 돈은 합친다. 같은 이름이 둘이거나 `하은맘`처럼 성이 빠졌거나 한 글자가 다르거나 `외1`처럼 여러 명 몫이면 틀리게 맞추지 않고 **확인 필요**로 후보와 추천을 보여 주며, 버튼 하나로 정한다. 사람마다 냄·덜 냄·더 냄·안 냄, 결과 엑셀(요약, 명단별, 입금별), 정한 입금자명을 기억한 명단을 받고, 다음 달에 그 명단을 쓰면 같은 입금이 바로 맞춰진다. 명령줄에서는 `depositmatch 거래내역.xls 명단.xlsx`.

#### 다음 달 근무표 짜기

[`apps/dutyroster/dist/dutyroster.html`](apps/dutyroster/dist/dutyroster.html)을 내려받아 더블클릭한다. 인터넷이 없어도 되고 이름과 요청은 그 컴퓨터 밖으로 나가지 않는다. 사람(등급, 못 하는 근무, 지난달 마지막 사흘), 근무별 필요 인원(평일·주말), 규칙(꼭/가능하면), 요청 휴무 달력을 채우고 **근무표 짜기**를 누르면 더 나은 근무표가 나올 때마다 보여 주고, 사람이 모자라면 "5일 N: 1명 부족 (필요 3명, 배정 2명)"처럼 부족한 자리를 알려 준다. 칸을 고치면 바로 다시 점검하고(빨간 테두리와 이유), 고친 칸은 고정한 채 다시 짤 수 있다. 인쇄용 엑셀과 다음 달에 다시 쓸 설정 파일로 받는다. 명령줄에서는 `dutyroster solve 병동.json`, `dutyroster xlsx 병동.json 근무표.json`.

#### 공공데이터 API 응답을 엑셀로

공공데이터포털(data.go.kr) 같은 오픈API에서 받은 JSON·XML 응답을 표로 볼 때 [`apps/apidata/dist/apidata.html`](apps/apidata/dist/apidata.html)을 내려받아 더블클릭하고 응답 파일을 끌어다 놓는다(쪽별로 받은 여러 파일도 한 번에, 브라우저에 뜬 응답은 복사해 붙여넣어도 된다). 인터넷이 없어도 되고 파일은 그 컴퓨터 밖으로 나가지 않는다. 화면은 파일마다 결과 코드, 건수, 전체 건수와 쪽을 보여 주고, 인증키가 등록되지 않았거나 하루 호출 한도·1초 요청 수를 넘은 오류 응답이 섞여 있으면 어떤 파일인지와 할 일을, 전체 건수보다 적게 모였으면 빠진 쪽이 있다고 알려 준다. 응답 안의 목록을 찾아 한 건을 한 줄로 펴고, 묶인 값은 `place.addr.road` 같은 열로, 한 건 안의 여러 값은 열마다·한 칸에·줄마다 중 골라 담는다. **엑셀로 받기**를 누르면 우편번호·코드 앞의 0과 긴 번호는 글자로, 금액·인원은 숫자로 적힌 엑셀 파일이 저장되고, 둘째 시트에 읽은 파일과 알림이 남는다. 명령줄에서는 `apidata check 응답.xml`, `apidata convert 아파트매매_p*.xml`.

#### 사진 여러 장을 PDF 하나로

서류 사진이나 스캔을 제출할 때 [`apps/img2pdf/dist/img2pdf.html`](apps/img2pdf/dist/img2pdf.html)을 내려받아 더블클릭하고 사진을 끌어다 놓는다(여러 장, 붙여넣기도 된다). 인터넷이 없어도 되고 사진은 그 컴퓨터 밖으로 나가지 않는다. 카드를 끌어 순서를 바꾸고 ⟲⟳로 돌리고 ✂로 문서 부분만 자른다(비스듬히 찍은 문서는 네 귀퉁이를 따로 맞추면 반듯하게 펴진다). 용지(A4·레터·사진 크기 그대로)와 여백, 컬러·흑백, "2 MB 이하" 같은 용량 상한을 고르고 **PDF 만들기**를 누른다. 상한이 없으면 사진을 다시 저장하지 않아 화질이 그대로이고, 휴대폰 사진에 든 위치정보와 촬영 정보는 PDF에 들어가지 않는다. 명령줄에서는 `img2pdf 사진1.jpg 사진2.jpg -o 제출.pdf`.

#### AI 답변을 한글·워드 문서로

AI 답변을 보고서나 공문으로 옮길 때 [`apps/aidoc/dist/aidoc.html`](apps/aidoc/dist/aidoc.html)을 내려받아 더블클릭하고, 답변 아래 "복사" 단추로 복사한 글(또는 답변을 끌어 선택해 복사한 화면)을 위 칸에 붙여넣는다. 미리보기에서 기본·보고서·공문 양식을 고르고 **한글 문서 받기**(.hwpx)나 **워드 문서 받기**(.docx)를 누른다. 표는 표로, 목록은 목록으로, 코드는 고정폭 글꼴로 들어가고 `**`, `#`, `|---|` 같은 기호는 남지 않는다. 공문 양식은 제목을 1. 가. 1) 항목으로 바꾸고 끝에 "끝."을 붙이며 날짜·시각·금액 표기를 고친다. 메일이나 메신저에는 **깨끗한 글로 복사**. 명령줄에서는 `aidoc hwpx 답변.md --form gongmun`.

#### 주소 라벨·봉투 인쇄

가정통신문·초대장·연하장을 여러 곳에 보낼 때 [`apps/labelprint/dist/labelprint.html`](apps/labelprint/dist/labelprint.html)을 내려받아 더블클릭하고 엑셀 주소록(.xlsx·.xls·CSV, 엑셀에서 복사해 붙여넣기도 된다)을 끌어 놓는다. 우편번호·주소·상세주소·받는 분 열을 알아서 찾고(틀리면 고른다), 옛 6자리 우편번호, 엑셀이 지운 앞자리 0, 주소와 시·도가 다른 우편번호, 군위군(2023년 대구)·전남광주통합특별시·인천 영종구·검단구(2026년 7월) 같은 바뀐 지역, 같은 분 두 번을 행 번호와 함께 알려 준다. 라벨지(A4 8·10·14·16·18·21·24·65칸)나 봉투를 고르고 시작 칸, 귀하·님, 우편번호 순서를 정한 뒤 미리보기를 보고 **인쇄하기**(배율 100%, 여백 없음, 머리글·바닥글 끄기). 처음에는 칸 테두리 점선을 켜고 보통 종이에 찍어 라벨지와 겹쳐 보고, 밀리면 인쇄 위치를 mm 단위로 맞춘다. 주소록은 이 컴퓨터 밖으로 나가지 않는다. 명령줄에서는 `labelprint check 주소록.xlsx`, `labelprint print --template a4-24 -o 라벨.html 주소록.xlsx`.

#### 한글(.hwp) 파일을 HWPX·워드로

한컴오피스가 없는 맥·리눅스·휴대폰에서 받은 .hwp를 고치거나 붙여 넣어야 할 때 [`apps/hwpconv/dist/hwpconv.html`](apps/hwpconv/dist/hwpconv.html)을 내려받아 더블클릭하고 .hwp 파일을 끌어 놓는다(여러 개도 된다). 미리보기로 문단과 표를 확인하고 **한글 HWPX 받기**(.hwpx, 한글 2014 이후)나 **워드 받기**(.docx)를 누른다. 마크다운·텍스트·그림 모음(.zip)도 받을 수 있고, 여러 파일은 **모두 한 번에 받기**로 zip 하나에 담긴다. 변환 보고서가 옮긴 것과 빠진 것(수식·도형·쪽 배치)을 알려 주고, 암호·배포용 문서는 푸는 방법을 알려 준다. 파일은 이 컴퓨터 밖으로 나가지 않는다. 명령줄에서는 `hwpconv docx 보고서.hwp`, `hwpconv report --json *.hwp`.

#### 신분증 사본 보내기 전

은행·부동산·학원에 신분증 사진을 보낼 때 [`apps/safecopy/dist/safecopy.html`](apps/safecopy/dist/safecopy.html)을 내려받아 더블클릭하고 사진을 끌어다 놓는다. 노란 점 네 개를 신분증 귀퉁이에 맞추면 비스듬히 찍힌 사진이 반듯하게 펴지고, 신분증 종류를 고르면 뒷자리·주소 같은 가릴 칸이 깔린다(옮기고 늘릴 수 있다). 칸은 검정이나 흰색으로만 칠한다. 모자이크·흐림은 숫자가 되살아나기 때문이다. 받는 곳·용도·날짜를 적으면 워터마크가 비스듬히 반복해 새겨지고, **JPEG·PNG·PDF·암호 PDF로 받기**를 누르면 결과 파일을 다시 검사해 통과한 것만 저장한다. 남이 보낸 사본이나 다른 앱으로 가린 파일은 **검사만** 탭에 넣으면 정말 가려졌는지(자리·개수·종류만, 글자는 보여 주지 않음) 알려 준다. 명령줄에서는 `safecopy check 받은사본.pdf`.

#### 사진 정리

흩어진 사진 폴더를 정리할 때 [`apps/photosort/dist/photosort.html`](apps/photosort/dist/photosort.html)을 내려받아 더블클릭하고 사진 폴더를 끌어다 놓는다(파일 여러 개도 된다). 인터넷이 없어도 되고 사진은 그 컴퓨터 밖으로 나가지 않는다. 표에서 파일마다 새 이름(`2026/03/2026-03-02_143015.jpg`)과 찍은 시각의 근거(사진 정보, 동영상 정보, 파일 이름, 수정한 시각)를 확인하고, 폴더 나누기와 비슷한 사진 기준을 고른다. 똑같은 파일은 하나만 넣고, 비슷한 사진 묶음은 미리보기를 보며 남길 것을 고르거나 "추천만 넣기"를 누른다. **zip 받기**를 누르면 정리된 사본과 `정리 목록.csv`가 든 ZIP이 내려받아지고 원본은 그대로다(크롬·엣지는 폴더에 바로 쓸 수도 있다). 명령줄에서는 `photosort zip 사진폴더 -o 정리.zip`.

#### 과제 서로 베낀 곳 찾기

수행평가 보고서·독후감을 걷었을 때 [`apps/copycheck/dist/copycheck.html`](apps/copycheck/dist/copycheck.html)을 내려받아 더블클릭하고 학생 과제 파일을 한꺼번에 끌어다 놓는다(파일 여러 개, 폴더, 학습 플랫폼에서 받은 압축파일 모두 되고 한글·워드·PDF를 섞어도 된다). 과제 안내문처럼 모두가 받은 글은 오른쪽 칸에 놓으면 그 글과 같은 부분은 빼고 찾는다. 인터넷이 없어도 되고 학생 글은 그 컴퓨터 밖으로 나가지 않는다. 화면은 "같은 구간이 있는 짝 6쌍"처럼 결론부터 보여 주고, 짝을 누르면 두 글을 나란히 놓고 같은 구간을 칠해 **다음 구간**으로 차례로 짚는다. 띄어쓰기를 지우거나 문장 부호를 바꾼 문장도 19자 이상 같으면 찾고, 읽지 못한 파일(스캔한 PDF, 옛 .hwp 3.0 등)은 이유와 함께 따로 알린다. 베꼈는지는 판단하지 않고 같은 곳과 위치만 보여 준다. 엑셀 파일로 받는다. 명령줄에서는 `copycheck --exclude 안내문.hwp 과제/`, `copycheck --exclude 안내문.hwpx 3반.zip --xlsx 결과.xlsx`.

#### 파일 이름 한꺼번에 바꾸기

걷은 과제나 사진 이름을 맞출 때 [`apps/renamer/dist/renamer.html`](apps/renamer/dist/renamer.html)을 내려받아 더블클릭한다. 인터넷이 없어도 되고 파일은 그 컴퓨터 밖으로 나가지 않는다. 크롬·엣지에서는 **폴더 고르기**로 폴더를 고르고, 다른 브라우저는 파일을 끌어다 놓는다. "명단대로 과제 이름 맞추기"를 누르고 명렬표(.xlsx나 CSV)와 과제 이름을 넣으면 `10202_이민수_독후감.hwp`처럼 바뀔 이름이 표로 나오고, 겹치는 이름(`_2`), 명단에 없는 파일, 두 사람이 다 맞아 확인이 필요한 파일, **과제를 안 낸 사람**이 따로 보인다. 엑셀 대응표(옛 이름, 새 이름 두 열), 번호·찍은 날짜 붙이기, 복사본 표시 지우기도 규칙 줄로 쌓는다. **이름 바꾸기**를 누르면 되돌리기 목록(.csv)을 먼저 내려받고 그 폴더에서 이름을 바꾸며, "방금 바꾼 것 되돌리기"나 나중에 그 목록으로 원래 이름을 되찾는다. 다른 브라우저는 이름 바꾼 사본 zip을 받는다(원본은 그대로). 명령줄에서는 `renamer plan 요청.json 폴더`, `renamer apply 요청.json 폴더 -o 되돌리기.csv`, `renamer undo 되돌리기.csv 폴더 --apply`.

#### 내 PC 개인정보 파일 찾기

매달 PC 개인정보 점검을 할 때 [`apps/piscan/dist/piscan.html`](apps/piscan/dist/piscan.html)을 내려받아 더블클릭하고 **폴더 고르기**로 문서 폴더를 고른다(폴더를 끌어다 놓아도 된다). 인터넷이 없어도 되고 파일은 그 컴퓨터 밖으로 나가지 않는다. 화면은 "개인정보가 든 파일 17개를 찾았어요"처럼 결론부터 보여 주고, 파일마다 확실·확인 필요 건수와 `900101-1******` 같은 가린 예시, "명단 B3"·"2쪽" 같은 위치를 보여 준다. 스캔한 PDF·암호 문서·손상된 파일·옛 형식은 '읽지 못함'에 이유와 함께 모아 '0건'을 '안전'으로 읽지 않게 하고, 암호를 알면 넣어 다시 살펴본다. 결과는 값을 가린 엑셀로 저장하고, 고른 파일은 AES-256 암호 ZIP 사본으로 묶어 내려받는다(원본은 직접 지운다). 명령줄에서는 `piscan 문서폴더`, `piscan report 문서폴더 -o 결과.xlsx`, `piscan lock 명단.xlsx -o 보관.zip --password-file 암호.txt`.

#### 엑셀 여러 개를 한 표로

지점·반·월별 파일을 합칠 때 [`apps/sheetmerge/dist/sheetmerge.html`](apps/sheetmerge/dist/sheetmerge.html)을 내려받아 더블클릭하고 엑셀·CSV 파일(또는 압축파일)을 한꺼번에 끌어다 놓는다. 인터넷이 없어도 되고 파일은 그 컴퓨터 밖으로 나가지 않는다. 화면은 표마다 찾은 머리글 줄(제목 줄이 위에 있으면 그 아래)과 열 맞춤을 보여 주고, `연락처`와 `전화번호`처럼 뜻이 같아 보이는 열은 합칠지 묻는다. 열은 끌어서 겹치면 합쳐지고, 빼거나 이름을 바꿀 수 있다. **합쳐서 받기**를 누르면 출처 열이 붙은 엑셀 파일이 저장되고, 뺀 줄(빈 줄, 합계 줄, 중복)은 둘째 시트에 남는다. 명령줄에서는 `sheetmerge plan *.xlsx`, `sheetmerge merge --join 연락처=전화번호 *.xlsx *.csv`.

#### 엑셀 두 판 비교

명단·재고·정산 파일이 고쳐져 돌아왔을 때 [`apps/sheetdiff/dist/sheetdiff.html`](apps/sheetdiff/dist/sheetdiff.html)을 내려받아 더블클릭하고 옛 판과 새 판을 끌어다 놓는다. 인터넷이 없어도 되고 파일은 그 컴퓨터 밖으로 나가지 않는다. 사번·학번·주문번호처럼 줄마다 다른 열을 찾아 짝지을 열로 추천하고(없으면 줄 순서로 비교), 열 순서가 다르거나 `연락처`가 `전화번호`로 바뀌어도 같은 열로 맞춘다. 화면에는 추가(초록)·삭제(빨강)·바뀐 칸(노랑, 이전 값 함께)이 개수와 함께 나오고, **비교 보고서 받기**를 누르면 새 판에 바뀐 곳을 칠한 엑셀 파일이 저장된다. 한쪽이 옛 한글 CSV(CP949)여도 된다. 명령줄에서는 `sheetdiff 옛판.xlsx 새판.xlsx --xlsx 보고서.xlsx`.

#### 계약서 두 판 비교

수정된 계약서·규정을 받았을 때 [`apps/doccompare/dist/doccompare.html`](apps/doccompare/dist/doccompare.html)을 내려받아 더블클릭하고 옛 판과 새 판 파일을 끌어다 놓는다(워드·한글·PDF를 섞어도 된다. 종이를 스캔한 PDF는 글자가 없어 비교할 수 없다고 알려 준다). 인터넷이 없어도 되고 파일은 그 컴퓨터 밖으로 나가지 않는다. 화면은 "바뀐 곳 16곳, 그중 꼭 확인할 곳 12곳"처럼 결론부터 보여 주고, `9,400,000원 → 9,900,000원`, `30일 → 14일` 같은 금액·날짜·기간·비율·조항 번호 변경을 따로 모은다. 문서는 나란히 또는 한 줄로 보고 **다음**으로 바뀐 곳을 차례로 짚으며, 표 안의 변경은 "표 1 · 2행 3열"로, 옮긴 문단은 "이동"으로 나온다. 인쇄용 보고서(HTML)와 엑셀용 목록(CSV)으로 받는다. 명령줄에서는 `doccompare 계약서_1차.docx 계약서_수정.hwp`, `doccompare report 옛.hwpx 새.docx -o 보고서.html`.

#### 생기부 글자수와 기재 금지 사항 점검

[`apps/saenggibu/dist/saenggibu.html`](apps/saenggibu/dist/saenggibu.html)을 내려받아 더블클릭하고 학교급과 학년도를 고른 뒤 세특·행특 글을 붙여 넣는다. 인터넷이 없어도 되고 학생 기록은 그 컴퓨터 밖으로 나가지 않는다. 기재요령 각주대로 센 나이스 바이트가 영역 한도까지 얼마 남았는지, 넘으면 문장 끝 어디서 자르면 되는지 보여 주고, 공인어학시험·교외상·대학명·부모 직업처럼 적지 말라는 표현에 밑줄과 기재요령 쪽수를 단다. 반 전체 엑셀·CSV를 넣으면 학생마다 점검해 넘은 칸은 빨강, 금지 의심 칸은 노랑으로 칠하고 메모를 단 결과 엑셀을 준다. 규칙은 학년도마다 바뀌므로 화면의 학년도를 확인한다. 명령줄에서는 `saenggibu --batch 3반.xlsx -o 결과.xlsx`.

#### 비밀번호가 얼마나 쉬운지 보기

[`apps/pwko/dist/pwko.html`](apps/pwko/dist/pwko.html)을 내려받아 더블클릭하고 비밀번호를 친다. 인터넷이 없어도 되고 비밀번호는 저장하지도 보내지도 않는다. 치는 대로 0~4점 막대와 통과 여부, 맞히려면 몇 번 시도해야 하는지가 나오고, 찾은 조각(영문 자판으로 친 한글 `dkssud` = 안녕, 이름, 생일, 전화번호, 자판 따라 치기)마다 왜 쉬운지 한국어로 알려 준다. 처음에는 가린 채로 보여 주고 **보이기**를 눌러야 글자와 "한글 자판으로 치면: 안녕950315" 같은 풀이가 나온다. 통과 기준(기본 3점)과 "한국 패턴 끄기"(zxcvbn과 같은 검사)를 고를 수 있고, 아래에서 한/영 자판을 바꿔 볼 수 있다. 엔진은 [crates/pwko](crates/pwko).

#### 자리 바꾸기·모둠 나누기

[`apps/seatplan/dist/seatplan.html`](apps/seatplan/dist/seatplan.html)을 내려받아 더블클릭하고 명단(엑셀·CSV·붙여넣기)을 놓는다. 줄·칸·짝 단위(또는 모둠 수)를 정하고 "김민준·박지호 떨어뜨리기", "정도윤 앞쪽 2줄 안", "이서연·최유나 짝으로" 같은 조건을 더한 뒤 **자리 배치하기**를 누르면 조건을 모두 지킨 교실 그림이 나오고 조건마다 ✓가 붙는다. **다시 섞기**는 같은 조건에서 다른 배치를 찾는다. 조건끼리 부딪치면 "이 조건들은 함께 지킬 수 없어요"와 함께 부딪치는 조건만 보여 주고, 그중 어느 하나만 빼도 배치가 된다. **기록 파일로 받기**로 저장해 두었다가 다음에 넣으면 같은 명단·조건으로 시작하고 이번 짝(모둠원)과 다시 만나지 않게 한다. 명령줄에서는 `seatplan solve 2반.json`.

#### 시험 감독 배정

[`apps/proctor/dist/proctor.html`](apps/proctor/dist/proctor.html)을 내려받아 더블클릭하고 빈 양식(시험 시간표·교사 명단·고사실 시트)을 채워 놓거나 엑셀에서 표를 복사해 붙여넣는다. 규칙(자기 과목 시험 시간, 담임 반, 하루 최대, 연속 최대)을 고르고 "감독 배정하기"를 누르면 교사별·고사실별 감독표와 고르게 나눴는지 막대가 나온다. 칸을 눌러 바꾸면 그 자리에서 규칙을 다시 확인하고, 📌 고정한 칸은 다시 배정해도 그대로다. 인쇄, 감독표 엑셀(교사별·고사실별 두 시트), 선생님별 일정 파일(.ics), 이어서 고칠 작업 파일을 받는다. 명단은 인터넷으로 나가지 않는다.

#### 심사위원 배정·상담 시간 배정

[`apps/panelassign/dist/panelassign.html`](apps/panelassign/dist/panelassign.html)을 내려받아 더블클릭한다. 인터넷이 없어도 되고 명단은 그 컴퓨터 밖으로 나가지 않는다. **위원 배정** 탭에 지원자 명단(이름·소속·분야)과 위원 명단(이름·소속·1~3분야·정원)을 엑셀·CSV·붙여넣기로 놓고, 있으면 제척 표(지원자·위원 쌍)와 이웃 분야 표를 더한 뒤 한 사람당 위원 수를 정해 **배정하기**를 누른다. 같은 소속과 제척 표의 쌍은 절대 배정하지 않고 위원 정원(비우면 고르게)을 지키며, 위원 1분야 3점·2·3분야 2점·이웃 분야 1점으로 매긴 점수가 가장 높은 배정을 찾는다. 결과에는 점수 분포, 위원별 부담 막대, 흔한 방식(앞에서부터 점수 높은 위원 고르기)과 빈자리·점수 비교가 나오고, 다 못 채운 지원자는 "제척 3명, 정원 찬 위원 37명"처럼 이유가 붙는다. 엑셀(요약·지원자별·위원별·부담·제척 내역·증명서 시트)과 위원별 심사 명단 한글(.hwpx)로 받고, **증명서 확인**은 받은 결과가 정말 최적인지 다시 검사한다. **시간 배정** 탭은 학부모 상담·면접 신청(1~3지망 또는 구글 설문 체크박스)과 시간별 정원으로 배정 못 받는 사람을 가장 적게(또는 1지망을 가장 많이) 맞추고 사람마다 안내 문구를 만든다. 명령줄에서는 `panelassign panel 지원자.xlsx 위원.xlsx -r 3 --conflicts 제척.xlsx --xlsx 결과.xlsx`, `panelassign slots 신청.csv 시간.xlsx --xlsx 시간표.xlsx`.

#### 동아리·방과후 희망 배정

[`apps/clubassign/dist/clubassign.html`](apps/clubassign/dist/clubassign.html)을 내려받아 더블클릭한다. 인터넷이 없어도 되고 명단은 그 컴퓨터 밖으로 나가지 않는다. 희망 조사 파일(구글 설문지·네이버 폼에서 받은 CSV, 엑셀 명단, 복사한 범위)을 놓으면 학번·이름·지망 열을 알아서 찾고, "코딩 반"·"코딩반"처럼 철자만 다른 동아리는 한 곳으로 묶는다. 나온 동아리 표에 정원을 적거나 정원 표를 넣고, 필요하면 고정 배정(운동부 등)·작년 명단·학년 우선을 더한 뒤 정책(**미배정 최소**: 아무 데도 못 들어가는 학생을 최소로 / **1지망 최대**: 1지망에 들어가는 학생을 최대로)과 공개 시드를 정해 **배정하기**를 누른다. 배정되지 않은 학생이 맨 위에 빨간색으로 남은 자리와 함께 나오고, 네 방식(두 최적 정책, 1지망 추첨 후 남은 자리, 추첨 순서대로 고르기)의 1·2·3지망·미배정 막대와 동아리별 정원 대비 인원이 나온다. 엑셀(요약·학생별·동아리별·증명서·동아리마다 명단 시트), 동아리별 명단 한글(.hwpx), CSV로 받고, 받은 엑셀을 **이 배정이 최선인지 확인**에 다시 넣으면 "최선이에요" 또는 달라진 학생 이름과 함께 "바뀐 결과"가 나온다. 명령줄에서는 `clubassign solve 희망.csv --cap 정원.csv --seed '2026-03-05 담당 1234' --xlsx 결과.xlsx`, `clubassign verify 결과.xlsx`.

#### 조작 시비 없는 추첨

[`apps/fairdraw/dist/fairdraw.html`](apps/fairdraw/dist/fairdraw.html)을 내려받아 더블클릭하고 **추첨 준비**에서 추첨 이름, 명단(엑셀·CSV·붙여넣기), 방법(당첨자 몇 명, 등수별, 순서, 조 나누기, 자리·호수 배정)과 공개 값(추첨일 로또 당첨번호)을 정한 뒤 **약속 카드 만들기**를 누른다. 카드의 약속 번호(`b97d 2b00 1efd c899` 같은 16자리)와 공지문을 명단과 함께 미리 공지하고, **보관 파일**은 결과 공개 전까지 혼자 갖고 있는다. 추첨 날 **추첨하기**에 로또 번호를 넣으면 결과와 결과 공지문(끝에 검증 기록)이 나온다. 참가자는 같은 파일의 **결과 확인**에 결과 공지문을 붙이고 공지됐던 약속 번호를 넣으면, 명단 한 글자·결과 순서 하나만 바뀌어도 어디가 다른지 보여 준다. 명령줄에서는 `fairdraw verify 기록.txt --published b97d2b001efdc899`.

#### 가명처리 전 재식별 위험 재기

[`apps/pseudocheck/dist/pseudocheck.html`](apps/pseudocheck/dist/pseudocheck.html)을 내려받아 더블클릭하고 내보낼 엑셀·CSV를 끌어 놓는다. 원자료는 그 컴퓨터 밖으로 나가지 않는다. 이름·주민번호·전화 열은 **지움**, 나이·생년월일·성별·주소·날짜는 **준식별자**, 진단·소득은 **민감 정보**로 정해져 나오고, 지금 그대로 내보내면 몇 명이 혼자 드러나는지(흔한 "나이 10세·시도·월"로도 열에 하나), 읽지 못한 주소가 몇 개인지 보여 준다. k(기본 5)·l·지울 수 있는 행 비율을 정하면 목표를 맞추는 최소 통과 조합이 표로 나오고, 하나를 골라 **처리한 엑셀**(처리 내역 시트 포함)과 **검토 보고서**(한글·워드)를 받는다. 적정 여부 판단은 기관의 검토 절차 몫이다. 명령줄에서는 `pseudocheck 진료.xlsx --ref-date 2026-12-01 --k 5 --l 2 --apply 1 -o 결과.xlsx --report 검토.hwpx`.

#### 설문 결과를 한글 보고서로

[`apps/surveyreport/dist/surveyreport.html`](apps/surveyreport/dist/surveyreport.html)을 내려받아 더블클릭하고 구글 설문지에서 받은 CSV(또는 네이버 폼·엑셀의 .xlsx)를 끌어 놓는다. 응답 파일은 그 컴퓨터 밖으로 나가지 않는다. 문항마다 추정한 유형과 이유, 보기 목록이 나오고(쉼표가 든 체크박스 보기는 응답에서 배우고, 확실하지 않으면 노랗게 표시해 설문지의 보기 목록을 붙여 넣게 한다), 이름·연락처 열은 보고서에서 빠진다. 교차 기준(학년 등)과 제목·기관·조사 기간을 정하고 미리 본 뒤 `설문결과_제목_날짜.hwpx`·`.docx`·`.xlsx`를 받는다. 자유 응답 속 전화번호는 가리고 몇 건 가렸는지 알려 준다. 명령줄에서는 `surveyreport 응답.csv --by 학년 --title "만족도 조사" -o 보고서.hwpx`.

#### 동영상 용량 줄이기

제출·전송할 동영상이 용량 제한에 걸릴 때 [`apps/vidshrink/dist/vidshrink.html`](apps/vidshrink/dist/vidshrink.html)을 내려받아 더블클릭하고 동영상을 끌어다 놓는다(여러 개도 된다). 인터넷이 없어도 되고 영상은 그 컴퓨터 밖으로 나가지 않는다. "10 MB 이하" 같은 용량이나 화질 단계, 해상도(자동·원본·1080p·720p·480p), 소리 그대로·없애기를 고르고 **줄이기 시작**을 누르면 영상마다 진행 막대와 남은 시간이 나오고, 끝나면 **받기**로 `원래이름-줄임.mp4`를 받는다. 소리는 원본 그대로라 음질이 바뀌지 않고, 세로 영상은 세로로 남는다. 목표보다 크게 나오면 한 번 더 줄이고, 그래도 크면 해상도를 한 단계 낮추자고 알려 준다. 명령줄에서는 `vidshrink plan 영상.mp4 --size 10`(어떻게 줄일지), `vidshrink check 원본.mp4 결과.mp4 --size 10`(약속을 지켰는지).

#### 증명사진을 규격과 용량에 맞게

원서접수·채용·여권 온라인 신청 전에 [`apps/photofit/dist/photofit.html`](apps/photofit/dist/photofit.html)을 내려받아 더블클릭하고 사진을 끌어다 놓는다(여러 장도 된다). 인터넷이 없어도 되고 얼굴 사진은 그 컴퓨터 밖으로 나가지 않는다. 여권·주민등록증·운전면허증(3.5×4.5cm, 413×531), 반명함판, 명함판, 미국 비자, 직접 입력 중 규격을 고르고 "200KB 이하" 같은 상한을 적으면, 정수리·턱 안내선에 맞춰 끌고 키운 사진을 정확한 픽셀로 줄여 상한 이하에서 가장 높은 화질을 찾고(최대 8번 압축), DPI를 적고, 위치정보·촬영정보가 없는지 다시 읽어 확인한다. **화질 그대로 위치정보만 지우기**는 다시 압축하지 않고 GPS와 사진 뒤에 붙은 보조 이미지·영상만 지운 뒤 그림 데이터가 원본과 같은지 보여 준다. 명령줄에서는 `photofit specs`, `photofit clean IMG_0001.jpg`.

## 검증 게이트

```sh
make verify           # 모든 크레이트의 빠른 게이트 (크레이트당 4 vCPU 60초 이내)
make verify.<크레이트>  # 한 크레이트만, 예: make verify.tarsync
make verify-full      # 느린 게이트 (긴 탐색, 큰 코퍼스, 오라클 재실행)
make hygiene          # 외부 의존성 0 확인
make list             # 게이트에 참여하는 크레이트 목록
make cli              # 모든 바이너리의 명령줄 규칙 검사 (CLI.md)
```

필요한 도구: Rust stable(1.85 이상)과 `rustup target add wasm32-unknown-unknown`, Python 3.
일부 게이트는 Node가 있으면 WebAssembly 재생까지 돈다.

## 저장소 구조

- `Cargo.toml`: 루트 Cargo 워크스페이스(`members = ["crates/*"]`, 새 크레이트는 폴더만 만들면 합류)
- `Makefile`: 루트 게이트. `make verify`는 각 `crates/<이름>/Makefile`의 `verify`를 이름 순으로 실행하고, 그 전에 `scripts/hygiene.sh`로 외부 의존성 0을 확인한다. `Cargo.toml`에 `[package.metadata.proofworks] bundle = true`를 둔 번들 크레이트(proofkit, devfacts, 오프라인 앱 등)만 워크스페이스 안의 크레이트에 의존할 수 있다.
- `crates/<이름>/`: 크레이트별 라이브러리·바이너리. no_std, `forbid(unsafe_code)`, wasm32 빌드 같은 규칙은 각 크레이트의 `verify`가 검사한다.
- `apps/<이름>/`: 비개발자용 오프라인 앱. `dist/<이름>.html` 한 파일이 배포본이고 `build.py`가 `src/`와 크레이트의 WASM으로 만든다
- `skills/`: Claude Code skill 플러그인([skills/README.md](skills/README.md))
- `lean/`: Lean 4 증명([lean/README.md](lean/README.md))
- `research/<이름>/`, `research/round<N>/`: 프로브, 탐색기, 퍼저, 오라클 생성 스크립트. 난제 목록은 [research/open-problems](research/open-problems/README.md)
- `candidates/`: 발굴 라운드별 후보 보고서(`CANDIDATES*.md`). 새 후보 문서도 여기에 만든다([candidates/README.md](candidates/README.md)). 비개발자용 도구의 작업별 상태는 [CANDIDATES-NONDEV-INDEX.md](candidates/CANDIDATES-NONDEV-INDEX.md)
- `PROGRESS.md`: 진행 현황, `GAPS.md`: 남은 빈틈, `CLI.md`: 명령줄 규칙, `RELEASING.md`: 릴리스 절차

## 기여 규칙

작업 단위별 `claude/<크레이트>-<작업>` 브랜치에서 작업하고 `main`으로 PR을 연다. 새 크레이트는
`crates/<이름>/Makefile`에 `verify`(4 vCPU 60초 이내)와 `verify-full` 타깃을 둬야 게이트에 참여한다.

새 후보 보고서(`CANDIDATES-<N>.md`)는 루트가 아니라 `candidates/`에 만든다. `candidates/` 밖에
`CANDIDATES*.md`가 있으면 `make layout`(`make verify`에 포함)이 실패한다.

## 라이선스

MIT OR Apache-2.0.
