# devfacts

**An MCP server that tells an AI agent what git (its ignore rules and its own configuration), GitHub, EditorConfig, robots.txt readers, cron, npm, Kubernetes, Chrome's CORS and Content-Security-Policy checks, HTTP caches, date libraries, URL resolvers, pip's dependency specifiers and wheel tags, text-length limits, Docker Compose and glob matchers actually do**, instead of letting it guess. One binary, no third-party code.

Ask a model whether a file is ignored, who has to review a path, or what indentation a file uses, and it answers from a mental model of the tool. The model is wrong in exactly the cases that matter:

- a file that git already tracks is **not** affected by `.gitignore`;
- `!build/keep.txt` after `build/` re-includes nothing, because git never looks inside an excluded directory;
- in CODEOWNERS the **last** matching line wins, and on GitHub `/apps/*` owns only the direct children of `apps/`;
- an `.editorconfig` that sets `indent_style = tab` for `Makefile` still takes `indent_size` from `[*]`;
- a diff that `git apply` accepts with exit status 0 can still land on another copy of the same lines;
- in robots.txt `Disallow: /private` also blocks `/private-notes`, a `User-agent: GPTBot` group replaces the `*` group for GPTBot instead of adding to it, and Googlebot takes the longest matching rule while Python's `urllib.robotparser` before 3.13.14 takes the first;
- the cron line `0 0 1 * MON` runs on the 1st **and** on every Monday, and a 02:30 job on a DST night runs at 03:00 under cronie but not at all in a Kubernetes CronJob;
- npm's `^0.2.3` stops before 0.3.0 and never picks `0.2.4-beta.1`; `Apache 2.0` and `mit` are not SPDX ids; Kubernetes stores `0.5` as `500m`, and `1G` is less than `1Gi`;
- a hand-made pairwise table that puts every browser on two systems still misses pairs, a Safari-on-Linux row tests nothing when Safari runs only on macOS, and a constraint naming `"Mac OS"` instead of `"macOS"` silently does nothing;
- a pull request titled "Bump dotenv from 16.4.7 to 16.6.1" can also give `ms@2.1.3` a new integrity hash, and `https://registry.npmjs.org@evil.example/debug/-/debug-4.4.3.tgz` downloads from `evil.example`; nobody sees that in a 500-line `package-lock.json` diff, nor a `Cargo.lock` checksum swapped for the same version, nor an extra index a `requirements.txt` now consults;
- a `fetch()` with `credentials: 'include'` is refused `Access-Control-Allow-Origin: *`, `Content-Type: application/json` sends a preflight first, a preflight answered `401` fails however correct its headers are, and `fetch(url, {method: 'patch'})` goes out lower-case and does not match `Access-Control-Allow-Methods: PATCH`.
- in a `Content-Security-Policy`, `'unsafe-inline'` stops working once a nonce is listed (so every `onclick` handler breaks), `'strict-dynamic'` switches `https://cdn.example` off for scripts written in the HTML, `upgrade-insecure-requests` does not rescue a `fetch('http://...')` from `connect-src https:` (fetch checks the URL before the upgrade), `*` does not cover `data:` images, and an `<object>` that shows an SVG must pass `frame-src` too;
- `Cache-Control: no-cache` lets every cache store the response (only `no-store` keeps it out), a response with no `Cache-Control` at all is reused for days from its `Last-Modified`, `must-revalidate` lets a CDN store the answer to a request with `Authorization`, and `max-age=60` behind a CDN that adds `Age: 1200` is stale the moment the browser gets it.
- pip's `~=1.4.2` stops before 1.5, not 2.0; `==1.0` also matches `1.0+cu121`; `>1.0` refuses `1.0.post1` and `<2.0` refuses `2.0rc1`; `requests >=2 <3` (no comma) is not a requirement at all; and in a marker `python_version in "3.10 3.11"` is a substring test that Python 3.1 passes, while `sys_platform > "a"` is never true;
- a `manylinux_2_28` wheel does not install on CentOS 7 (glibc 2.17), an `abi3` wheel does not load on free-threaded `cp313t`, an arm64 Python on a Mac skips `macosx_*_x86_64` wheels, and `pip download --platform manylinux_2_28_x86_64` refuses the `manylinux_2_17` wheel that a real glibc 2.28 machine installs;
- a `compose.override.yaml` **adds** its `ports` to the base file's (`8080:80` and `8081:80` both publish) but **replaces** `command` as a whole, `environment` merges name by name, a shell variable beats the same name in `.env`, `${API_URL}` with `API_URL` unset quietly becomes an empty string, and a service with `profiles:` is not started at all unless its profile is enabled.
- Python's `urljoin("s3://bucket/a/b", "../c")` is just `../c`, `http:faq` on an https page is the host `faq` to a browser but a separate URI to Go, `x//y` loses a slash in `urljoin`, and an empty `href` keeps the page's `#fragment` in Go and Python but not in browsers.
- `[includeIf "gitdir:~/work"]` without the trailing slash never applies to `~/work/app`, an include placed above `[user]` is overridden by it, an `author.email` in `~/.gitconfig` beats the `user.email` a repository sets for itself, an empty `helper =` under `[credential "https://host"]` drops the global helpers for that host only, and `git lg` with `lg = --no-pager log` stops with `alias 'lg' changes environment variables`.
- `**/*.js` matches `a.js` in minimatch, picomatch, bash and git but not in Python's `fnmatch`, `PurePath.match` or Go's `path.Match`; picomatch reads `[!a]` as "`!` or `a`"; `.dockerignore` re-includes `build/keep.txt` after `build/` where git does not; and in a GitHub Actions `paths:` filter `**/README.md` also matches `xREADME.md`.

The same goes for date format strings: `YYYY-MM-dd` in Java prints **2026**-12-29 on 29 December 2025 (`YYYY` is the week-based year), `SSSSSS` in SimpleDateFormat pads milliseconds instead of printing microseconds, date-fns refuses `YYYY` outright, and `%Y-%m-%d` handed to an LDML library prints `%2026-%5-%29`.

And for text length, which models cannot count at all: `👨‍👩‍👧` is 1 character to a reader, 5 to Python's `len`, 8 to JavaScript's `.length` and HTML `maxlength`, and 18 bytes; three emoji fit MySQL `VARCHAR(3)` but fail SQL Server `nvarchar(3)` (`Msg 2628`) and MySQL `utf8mb3` (`ERROR 1366`); one curly apostrophe turns an SMS into UCS-2 and cuts it from 160 characters to 70; a `<textarea maxlength=100>` lets through 100 units that reach the server as more, because each line break is submitted as CRLF; and a post cut to 280 for X by counting characters can end inside a URL that weighed 23.

Each devfacts tool answers from an engine of this workspace that is checked against the real program, and names the rule that decided.

> 한국어 요약: AI 에이전트가 git·GitHub·EditorConfig·robots.txt·cron·npm·Kubernetes·브라우저 CORS·CSP·날짜 형식 문자열·URL 해석의 동작을 추측하지 않고 정답을 받도록 하는 MCP 서버입니다. 경로가 무시되는지와 그 이유(추적 중인 파일, 제외된 디렉터리 안의 `!`), `.gitignore` 수정의 영향 미리보기, CODEOWNERS 소유자(마지막 일치 규칙, GitHub와 gitignore 방언 차이), 파일의 실효 EditorConfig 속성, robots.txt가 크롤러(Googlebot, GPTBot 등)의 URL 접근을 막는지와 Google·Python 파서가 엇갈리는지, cron 식이 스케줄러(cronie·Kubernetes·Quartz·GitHub Actions·AWS)별로 실제 언제 도는지(시간대·서머타임 포함), npm 버전 범위가 받는 버전, SPDX 라이선스 식의 유효성과 승인 목록 충족 여부, Kubernetes 수량이 저장되는 값, lockfile 변경이 실제로 추가·제거·업그레이드하는 패키지(semver 단계, 직접 의존성 여부)와 diff 화면에 안 보이는 변조 신호(같은 버전의 integrity 변경, 새 호스트, 새 설치 스크립트, 중복 JSON 키)를 알려 주고, 조합 테스트(pairwise·t-wise) 표를 만들거나 기존 테스트 표가 빠뜨린 값 조합과 제약을 어긴 행을 찾아 줍니다(돌려주는 표는 매번 전수 재검). 브라우저(Chrome)가 교차 출처 `fetch()`를 CORS로 막는지와 막는 단계·콘솔 메시지·고칠 응답 헤더, 페이지의 Content-Security-Policy(헤더, report-only, `<meta>`)가 스크립트·스타일·이미지·fetch·프레임·object·인라인 코드·이벤트 핸들러·eval·WebAssembly·다른 사이트의 프레임 삽입을 허용하는지와 결정한 지시어(폴백 포함), Chromium이 찍는 콘솔 메시지와 JavaScript 오류 그대로, 허용하게 만드는 가장 작은 수정(추가할 소스, nonce, 해시, `'strict-dynamic'` 아래 삽입, https 주소로 요청, 다시 검사해 확인)(`csp_check`), 날짜 형식 문자열이 각 라이브러리(Java·SimpleDateFormat·ICU·date-fns·C·Python·Ruby·PHP)에서 실제로 찍는 값과 함정(주 기준 연도 `YYYY`, 연중 일 `DD`, 분 `mm`, 다른 계열 문법)·번역, 응답을 CDN(공유 캐시)과 브라우저(개인 캐시)가 저장하는지, 얼마 동안 신선한지, 몇 초 뒤 같은 요청이 캐시에서 나가는지 재검증되는지(보낼 `If-None-Match`·`If-Modified-Since`)와 시간에 따른 변화, 304가 저장된 응답을 어떻게 바꾸는지, npm http-cache-semantics와 Chromium이 다르게 판단하는 곳(`http_cache_check`), 상대 URL(링크, 리디렉션 Location)이 브라우저(WHATWG)·RFC 3986·Python urljoin·Go에서 각각 어디로 풀리는지와 서로 다른 이유, Python 의존성 줄(requirements.txt·pyproject.toml·Requires-Dist의 PEP 508)과 버전 지정자(`~=`, `==1.*`, 로컬 버전 `+cu121`, 프리릴리스)가 pip에서 받는 버전과 pip가 고를 버전, 마커가 주어진 Python·플랫폼에서 참인지와 그 비교 하나하나(`python_version in` 부분 문자열 함정 포함)도 알려 줍니다(`python_requirement_check`). wheel 파일이 주어진 Python·머신(glibc·musl 버전, macOS 버전과 아키텍처, Windows) 또는 `pip --platform` 옵션에서 설치되는지, 안 되면 이유(glibc가 낮음, abi3와 free-threaded, 아키텍처, pip의 `--platform` 문자 그대로 해석)와 여러 wheel 중 pip가 고르는 것도 알려 줍니다(`wheel_compat`). 글자 수는 단위마다 정확히 셉니다: UTF-8 바이트, UTF-16(JavaScript `.length`, HTML `maxlength`), 코드 포인트(Python `len`), 자소 클러스터(사람이 보는 글자), 터미널 폭, X 가중 길이, SMS 메시지 수(GSM-7/UCS-2), CP949·EUC-KR 바이트, MySQL·PostgreSQL·SQL Server·Oracle `VARCHAR(n)`에 넣었을 때의 결과(오류 코드, 저장 못 하는 문자, 끝 공백 버림)와 한도 안으로 자를 위치(자소 경계, 바이트·JavaScript·Python 인덱스), 보이지 않는 문자와 방향 제어 문자까지 알려 줍니다(`text_measure`). git 설정은 git이 실제로 읽는 파일(시스템·`~/.gitconfig`·저장소·worktree와 그 include)을 그대로 따라가서, 키마다 git이 쓰는 값과 그 값을 정한 파일·줄, 덮어쓴 앞선 값, `includeIf`(gitdir·onbranch·hasconfig)가 적용되지 않은 이유(끝의 `/` 누락 등), `insteadOf`·`pushInsteadOf`로 바뀐 URL, URL에 대해 git이 차례로 부르는 credential helper와 적용되지 않는 `credential.<url>` 항목과 그 이유, 커밋에 찍힐 작성자·커미터, git이 거부하는 별칭과 그 메시지를 알려 줍니다(`gitconfig_explain`, 비밀번호·토큰은 가림). Docker 없이 `docker compose config`와 같은 실효 설정을 계산하고, 서비스의 각 키를 어느 파일 몇째 줄이 정했는지와 여러 파일이 합쳐지는 규칙(ports는 이어붙이기, command는 통째 교체, environment는 이름별 병합), 보간된 변수의 값과 출처(셸·.env·미설정), 빈 문자열이 된 변수, 프로필 때문에 빠진 서비스, docker compose가 낼 오류 문구까지 알려 줍니다(`compose_config`). glob 패턴 목록이 경로를 고르는지는 도구별로(minimatch 9/10/11, picomatch 2/4, bash, git, EditorConfig, Python fnmatch·pathlib·glob, Go, BuildKit `.dockerignore`, GitHub Actions 필터, CODEOWNERS) 각자의 목록 규칙(마지막 일치 줄이 결정, `!` 부정)으로 판정하고 결정한 패턴과 도구 간 불일치를 묶어 보여 주며, `.gitignore`·`.dockerignore`·`CODEOWNERS`·`.editorconfig` 파일 이름으로 방언을 고르고 GitHub 워크플로가 push에 대해 실행되는지도 알려 줍니다(`glob_match`). 패치는 모든 hunk가 파일에서 딱 한 곳에만 맞을 때만 적용합니다(`patch_apply`, 아니면 후보 줄과 git이 골랐을 줄을 보고하고 아무것도 쓰지 않음). 한 곳에만 맞는 diff도 만들어 줍니다(`diff_unique`). 각 도구의 엔진은 실제 프로그램과 대조 검증됐고, 외부 의존성은 없습니다.

## Install and register

The same tools are part of the [proofkit](../proofkit) MCP server, next to proofkit's parser checks, so one server and one binary carry both. That is the way to install them:

```sh
cargo install --git https://github.com/Perdume/proofworks proofkit
claude mcp add proofkit -- proofkit mcp          # Claude Code
```

proofkit's server is read-only by promise, so it carries every devfacts tool except `patch_apply`, the one that writes files. To let an agent apply patches, register `devfacts` (alone or next to proofkit). The `devfacts` binary serves only these tools, all of them:

```sh
cargo install --git https://github.com/Perdume/proofworks devfacts
claude mcp add devfacts -- devfacts mcp          # Claude Code
```

Any other MCP client (stdio transport):

```json
{
  "mcpServers": {
    "devfacts": { "command": "devfacts", "args": ["mcp"] }
  }
}
```

Paths are relative to the project root: the tool's `root` argument, else `$CLAUDE_PROJECT_DIR` (Claude Code sets it), else the server's working directory. A path may not leave the root: `..`, absolute paths elsewhere and symbolic links that lead out are refused.

## Tools

| Tool | Answers | What a model usually gets wrong |
|---|---|---|
| `gitignore_check` | git's verdict for each path, the deciding `.gitignore` / `.git/info/exclude` / `core.excludesFile` line, whether git tracks it, rules that match but are never applied, a fix | "it's in .gitignore, so git ignores it" for a tracked file; "`!build/keep.txt` re-includes it" |
| `gitignore_whatif` | the files a proposed `.gitignore` edit would ignore or un-ignore, tracked files it cannot affect, added rules that match nothing; nothing is written | adding `*.log` to stop committing a log that is already tracked |
| `codeowners_lookup` | GitHub's owners of each path (search order `.github/`, root, `docs/`), the deciding line, earlier lines it overrides, lines GitHub skips, where gitignore-style readers disagree | "the first match wins"; "`/apps/*` covers `apps/web/index.ts`" |
| `editorconfig_resolve` | the effective properties of each file and the file and `[section]` that set each one, up to `root = true` | taking indentation from a neighbouring file, or assuming `[Makefile]` tabs are 8 wide |
| `patch_apply` | applies a unified diff only if every hunk matches exactly one place (git apply's matching rules), all files or none; otherwise every candidate line and the one `git apply` would have used, or the closest partial match with the expected and found line | "git apply succeeded, so it changed the right code" when the hunk's context occurs more than once |
| `diff_unique` | a unified diff whose hunks each match exactly one place in the original (context widened only where needed), checked by applying it back | handing out `git diff` output whose 3 lines of context also match another copy |
| `robots_check` | whether each crawler may fetch each URL under the project's robots.txt (or given text), as Googlebot and each CPython `urllib.robotparser` release decide it: the deciding line, whether the readers disagree, lines they read differently | "`Disallow: /private` only blocks the directory"; "a `GPTBot` group adds to the `*` rules"; "the first matching rule wins" (it does only in Python before 3.13.14) |
| `cron_schedule` | the next (or previous) runs of a cron line in cronie, Kubernetes, Quartz, GitHub Actions or AWS, in UTC and local time, each field in words, the day-of-month/day-of-week rule, what happens at DST changes, and where the other schedulers would run it differently (with dates) | "`0 0 1 * MON` is the first Monday"; GitHub schedules in local time; a 02:30 job runs every night |
| `semver_check` | for each version whether npm's range accepts it and why not (outside the range, or only npm's prerelease rule), the range desugared as node-semver prints it, the version npm would pick | `^0.2.3` allows 0.3.0; `>=1.0.0` matches `2.0.0-rc.1`; Cargo's reading of a bare `1.2` |
| `license_check` | whether a package.json `license` is valid for npm, each problem with a suggested fix, the parsed tree, deprecated ids, and whether it satisfies an approved list exactly as npm spdx-satisfies decides, through which alternative | `Apache 2.0`, `mit`, `GPL-2.0 +`; treating `GPL-2.0` as a current id; "MIT OR GPL-3.0 needs GPL approved" |
| `k8s_quantity` | whether the Kubernetes API server accepts each quantity, what it stores (`String()`), the exact value, `Value()`/`MilliValue()`, and the order of the quantities | `0.5` CPU is kept as written; `1G` equals `1Gi`; `1e3` and `1k` differ |
| `test_matrix` | `generate`: a small table in which every combination of values of every 2 (or 3, 4) parameters appears, every row satisfies the PICT constraints and given rows are kept; `check`: the combinations an existing table misses, the rows that break a constraint, the fewest rows any complete table needs, constraints that remove a value or do nothing. Every table is recounted before it is returned | "this table covers every pair"; counting a row that cannot run; a misspelled value in a constraint that silently removes or keeps combinations |
| `lockfile_diff` | what a lockfile change (npm `package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`, `Cargo.lock`, `uv.lock`, `poetry.lock`, `pdm.lock`, hash-pinned `requirements.txt`, `go.mod`, `go.sum`) adds, removes, upgrades and downgrades as the package manager reads the files (level, outside the old caret range, direct or transitive, duplicates), and the supply-chain signals a line diff hides; the lockfile at a git revision against the working tree or another revision (finds the changed lockfile by itself), or two files, or two texts | judging a Dependabot PR by its title; reading 5,000 lockfile lines and missing the one `integrity` that changed for an unchanged version, or a `resolved` URL whose host is after the `@` |
| `cors_check` | what Chrome does with a cross-origin `fetch()`, from the request and the response headers (as an object, pairs, or pasted `curl -i`/DevTools text): whether and why it sends a preflight, each CORS step, the failing one with Chromium's exact console message and the headers to change, which response headers JavaScript can read; without responses, what the server must send, with `curl` commands to get the live answers | `*` with credentials; "`Allow-Headers: *` covers everything" (not with credentials, and not `Authorization` in Firefox); OPTIONS behind an auth check; `https://app.example/` with a trailing slash; the `null` origin after a cross-origin redirect |
| `csp_check` | whether Chromium lets a page load or run each thing under its policies (headers, report-only headers, `<meta>`; script, style, img, font, fetch/WebSocket, media, object, frame, worker, form, `<base>`, inline code, event handlers, `javascript:` URLs, eval, WebAssembly, this page in another site's frame): every check (the URL as written, after `upgrade-insecure-requests`, after a redirect, an object's nested frame) with the directive that decided after fallback, Chromium's exact console message and the JavaScript error; for each violation the smallest change that allows it (sources to add, the nonce, the hash with `'unsafe-hashes'`, insertion under `'strict-dynamic'`, the https URL, a TrustedScript), checked again; lint of the policies | "`'unsafe-inline'` allows it" next to a nonce; host-sources under `'strict-dynamic'`; `*` covering `data:`; "`upgrade-insecure-requests` fixes my http fetch"; `frame-ancestors` in `<meta>`; "`default-src` covers `form-action`" |
| `http_cache_check` | what a shared cache (CDN, proxy) and the browser's cache do with a response, from the headers (as an object, pairs, or pasted `curl -sI`/`curl -v` text): whether it is stored and which rule decided, its freshness lifetime and where it came from (`s-maxage`, `max-age`, `Expires`, the 10 % `Last-Modified` heuristic), its age (`Date`, `Age`, transit), what a repeat request gets after N seconds (served fresh, stale-while-revalidate, revalidated with which `If-None-Match` / `If-Modified-Since`, forwarded) and the second at which that changes, what a 304 does to the stored response; header findings; where npm `http-cache-semantics` 4.3.0 and Chromium 158 decide differently | "`no-cache` means don't cache"; "no `Cache-Control`, so it isn't cached"; `must-revalidate` added to an authenticated API "to be safe"; ignoring the `Age` a CDN adds; `private` with `Set-Cookie` forgotten on a page behind a CDN |
| `date_format` | what a date pattern prints in a given library at trap instants (or yours, in any zone), each token's meaning, the traps, what the other libraries of the family print for the same pattern, and translations checked at 110 instants | `YYYY` for the year, `DD` for the day, `mm` for the month, SimpleDateFormat `SSSSSS`, a strftime pattern given to Java (or the reverse), Python's `%s` |
| `url_resolve` | what each relative reference resolves to against a base in the WHATWG URL Standard (browsers, `new URL()`), RFC 3986 §5.2, Python's `urljoin` and Go's `ResolveReference`; where they disagree, the components that differ and the mechanism behind it | "`urljoin` works like a browser"; "`http:faq` is a relative link"; "an empty `href` is the same page without the fragment everywhere" |
| `python_requirement_check` | whether a PEP 508 requirement (requirements.txt, pyproject.toml, Requires-Dist) or a bare specifier set parses as pip reads it, and why not; the canonical name, extras, URL, the specifiers in packaging's normal form and as version ranges; for given versions which match, the specifier or pre-release rule that refuses each other one, and the one pip picks; whether the marker applies on a given Python, interpreter and platform, with every comparison and how it was compared | `~=1.4.2` allows 1.9; `==1.0` refuses `1.0+cu121`; `<2.0` allows `2.0rc1`; `>=2 <3` without a comma; `python_version in "3.10 3.11"`; `platform_system == "windows"` |
| `wheel_compat` | whether each wheel (file name, path or URL) installs with pip on a given Python and machine (glibc or musl version, macOS version and architecture, Windows, iOS, Android) or under `pip download --platform ... --python-version ...`; the matching tag and its rank in pip's preference list, or every reason it is skipped; for several wheels of a project the one pip picks and why each other one loses; the accepted tags in pip's order | "manylinux wheels work on any Linux"; abi3 on `cp313t`; an x86_64 wheel on an Apple-silicon Python; `--platform manylinux_2_28_x86_64` taking a `manylinux_2_17` wheel |
| `text_measure` | a text's length in UTF-8 bytes, UTF-16 units, code points, grapheme clusters and terminal cells; for each target (a unit, X, SMS, CP949/EUC-KR, a MySQL/PostgreSQL/SQL Server/Oracle column type) the length, whether it fits the limit and what the platform does when not (the database's error, the character it refuses, trailing blanks it drops), and where to cut it between grapheme clusters, as a byte, JavaScript and Python index; invisible and bidi characters | counting characters at all; `len()` for a JavaScript `maxlength`; an emoji as 1 in `nvarchar(n)`; one curly quote in an SMS; cutting inside an emoji or a URL |
| `gitconfig_explain` | the value git uses for each key and every file and line that sets it, in git's order (system, global, repository, worktree, includes), with the values it overrides and those git ignores where they are; whether each `includeIf` holds and why not; what `insteadOf` / `pushInsteadOf` make of a URL; the credential helpers git runs for it, in order, and the `credential.<url>` sections that do not apply and why; the `http.<url>.*` settings for it; a remote's fetch and push URLs; the author and committer `git commit` writes; why git refuses an alias. Passwords and tokens are masked | `gitdir:~/work` covers repositories below it; an include works wherever it is placed; the repository's `user.email` is the author's; `helper =` clears every helper; `!git --no-pager log` and `--no-pager log` are the same alias |
| `compose_config` | the effective configuration `docker compose config` prints (docker compose v5.8.1 with compose-go v2.17.0), computed without Docker from the project's compose files, `.env` and the shell environment you give: each service as JSON, the file and line of every key and how compose combined the files that set it (override files, `extends`, `!reset`), every interpolated variable with its value and source, unset variables that became empty strings, services left out by profiles, or the exact error docker compose stops with | "the override replaces `ports`" (it appends); "`.env` wins over the shell"; "an unset `${VAR}` is an error" (it is an empty string, and only `${VAR:?}` fails); forgetting `profiles:` when a service is missing |
| `glob_match` | whether an ordered list of glob patterns (or a `.gitignore`, `.dockerignore`, `CODEOWNERS` or `.editorconfig` read from the project; the file name picks the reader) selects each path in minimatch 9/10/11, picomatch 2/4, bash, git, EditorConfig, Python `fnmatch`/`pathlib`/`glob`, Go, BuildKit, GitHub Actions filters and CODEOWNERS, each with its own list rule; the deciding pattern, the paths the tools disagree on grouped by how they split, and whether a workflow runs for a push or ref | `**/*.js` for `a.js` in Python or Go; `!` after an excluded directory in git versus `.dockerignore`; `docs/*` owning subdirectories in CODEOWNERS; `**/README.md` in a GitHub `paths:` filter; picomatch's `[!a]` |

Every result carries a one-sentence `summary` and a structured result that matches the tool's `outputSchema`; clients that do not read structured content get the same JSON as a second text block.

## See it

The examples below run in an empty directory; the README test replays them, so the output is real. `devfacts call` runs one tool from the command line, the same code path as `tools/call`; `--summary` prints the sentence the model sees first.

```console
$ git init -q
$ printf 'build/\n!build/keep.txt\n*.log\n' > .gitignore
$ mkdir build && touch build/keep.txt build/app.o debug.log && git add -f debug.log
$ devfacts call --summary gitignore_check '{"paths":["build/keep.txt"]}'
build/keep.txt is ignored because its directory build/ is excluded by .gitignore:1 `build/`, and git never looks inside an excluded directory; these matching rules are never applied: .gitignore:2 `!build/keep.txt`.
$ devfacts call --summary gitignore_check '{"paths":["debug.log"]}'
debug.log is tracked by git, so ignore rules do not apply to it; .gitignore:3 `*.log` would ignore it if it were not tracked.
```

The structured result of the first call also carries the fix: change `build/` to `build/*`. Before writing it, preview it:

```console
$ devfacts call --summary gitignore_whatif '{"edits":[{"file":".gitignore","replace":"build/*\n!build/keep.txt\n*.log\n"}]}'
With the edit, 0 files would become ignored and 1 file would stop being ignored.
$ devfacts call --summary gitignore_whatif '{"edits":[{"file":".gitignore","append":"!debug.log\n"}]}'
With the edit, 0 files would become ignored and 0 files would stop being ignored; the verdict of 1 tracked file changes too, which has no effect while git tracks it.
```

CODEOWNERS: the last matching line wins, and `/apps/*` does not reach into `apps/api/`:

```console
$ mkdir -p .github && printf '*  @acme/everyone\n/apps/*  @acme/apps\n/apps/web/  @acme/web\n' > .github/CODEOWNERS
$ devfacts call --summary codeowners_lookup '{"paths":["apps/web/index.ts"]}'
apps/web/index.ts is owned by @acme/web (line 3 `/apps/web/`, the last matching line). It overrides 1 earlier matching line.
$ devfacts call codeowners_lookup '{"paths":["apps/api/main.go"]}' | python3 -m json.tool
{
    "file": ".github/CODEOWNERS",
    "ignored_files": [],
    "rules": 3,
    "errors": [],
    "warnings": [],
    "results": [
        {
            "path": "apps/api/main.go",
            "owners": [
                "@acme/everyone"
            ],
            "rule": {
                "line": 1,
                "pattern": "*",
                "owners": [
                    "@acme/everyone"
                ]
            },
            "overridden": [],
            "divergence": {
                "kind": "different_owner",
                "gitignore_owners": [
                    "@acme/apps"
                ],
                "gitignore_rule": {
                    "line": 2,
                    "pattern": "/apps/*",
                    "owners": [
                        "@acme/apps"
                    ]
                },
                "note": "GitHub and gitignore-style readers pick different lines, so they name different owners. On GitHub `/apps/*` covers only the direct children of /apps/; use `/apps/` to own everything below it."
            },
            "explanation": "apps/api/main.go is owned by @acme/everyone (line 1 `*`, the last matching line)."
        }
    ]
}
```

EditorConfig: `[Makefile]` switches to tabs, and the indent size still comes from `[*]`:

```console
$ printf 'root = true\n\n[*]\nindent_style = space\nindent_size = 2\n\n[Makefile]\nindent_style = tab\n' > .editorconfig
$ devfacts call --summary editorconfig_resolve '{"paths":["Makefile","src/app.py"]}'
Makefile: indent_style=tab indent_size=2 tab_width=2; src/app.py: indent_style=space indent_size=2 tab_width=2
```

robots.txt: `Disallow: /private` is a prefix, so it also blocks `/private-notes`; for `/private/a.html` Google takes the longest rule while Python 3.13.14+ ranks `/*.html` by how much of the URL it matched, and older Pythons take the first rule. The tool finds `public/robots.txt` by itself:

```console
$ mkdir -p public && printf 'User-agent: *\nDisallow: /private\nAllow: /*.html\n\nUser-agent: GPTBot\nDisallow: /blog/\n' > public/robots.txt
$ devfacts call --summary robots_check '{"urls":["/private-notes"],"lint":false}'
public/robots.txt: Every reader disallows /private-notes for Googlebot: line 2 `Disallow: /private`.
$ devfacts call robots_check '{"urls":["/private/a.html"]}' | python3 -c 'import json,sys; [print(a["dialect"], a["allowed"], a["rule"]) for a in json.load(sys.stdin)["results"][0]["answers"]]'
google False Disallow: /private
python3.12 False Disallow: /private
python3.13.8 False Disallow: /private
python3.14.1 False Disallow: /private
python3.13.15 True Allow: /*.html
python3.14.5 True Allow: /*.html
```

A group that names a crawler replaces the `*` group for it, so GPTBot may fetch `/private/x`:

```console
$ devfacts call --summary robots_check '{"urls":["/private/x","/blog/a"],"user_agents":["GPTBot"],"lint":false}'
public/robots.txt: Every reader allows /private/x for GPTBot (google: a group names GPTBot (line 5), so `*` groups do not apply to it, and none of its rules matches; python3.12, python3.13.8, python3.14.1, python3.13.15, python3.14.5: no rule of the group at line 5 matches). Every reader disallows /blog/a for GPTBot: line 6 `Disallow: /blog/`.
```

Schedules, versions, licenses and quantities need no files:

```console
$ devfacts call --summary cron_schedule '{"expression":"0 0 1 * MON","dialect":"cronie","from":"2026-12-26T00:00:00Z","count":3}'
`0 0 1 * MON` as cronie in UTC: next runs 2026-12-28T00:00:00+00:00, 2027-01-01T00:00:00+00:00, 2027-01-04T00:00:00+00:00. Day rule: a day runs when EITHER its day of the month OR its weekday matches, not only days that match both. Warnings: github-undocumented (github: both day fields are restricted; GitHub does not document whether they combine with OR (crontab) or AND).
$ devfacts call --summary cron_schedule '{"expression":"30 2 * * *","dialect":"k8s","timezone":"America/New_York","from":"2027-03-13T00:00:00Z","count":3}'
`30 2 * * *` as k8s in America/New_York: next runs 2027-03-13T02:30:00-05:00, 2027-03-15T02:30:00-04:00, 2027-03-16T02:30:00-04:00. Warnings: dst-differs (America/New_York 2027-03-14: wall-clock 02:00-03:00 is skipped; cronie: 1 match runs once when the gap ends (fixed-time job) -> 2027-03-14T03:00:00-04:00; k8s: 1 match skipped; github: 1 match runs when the gap ends -> 2027-03-14T03:00:00-04:00); dst-differs (America/New_York 2028-03-12: wall-clock 02:00-03:00 is skipped; cronie: 1 match runs once when the gap ends (fixed-time job) -> 2028-03-12T03:00:00-04:00; k8s: 1 match skipped; github: 1 match runs when the gap ends -> 2028-03-12T03:00:00-04:00).
$ devfacts call --summary semver_check '{"range":"^0.2.3","versions":["0.2.9","0.3.0","0.2.4-beta.1"]}'
`^0.2.3` means `>=0.2.3 <0.3.0-0` in npm. 1 of 3 versions satisfies it; max satisfying: 0.2.9. 0.2.4-beta.1 excluded only by npm's prerelease rule.
$ devfacts call --summary license_check '{"expression":"Apache 2.0 OR mit"}'
`Apache 2.0 OR mit` is not a valid SPDX expression for npm: `Apache 2.0`: not a license id: SPDX ids contain no spaces (did you mean Apache-2.0?); `mit`: unknown license id (ids are case-sensitive) (did you mean MIT?).
$ devfacts call --summary license_check '{"expression":"(MIT OR GPL-3.0-or-later) AND Apache-2.0","approved":["MIT","Apache-2.0"]}'
`(MIT OR GPL-3.0-or-later) AND Apache-2.0` is valid; it parses as (and (or MIT GPL-3.0-or-later) Apache-2.0). It satisfies the approved list through MIT AND Apache-2.0.
$ devfacts call --summary k8s_quantity '{"quantities":["500m","0.5","1Gi","1G","1e3","0.1m"],"compare":true}'
500m = 0.5; 0.5 is stored as 500m (= 0.5); 1Gi = 1073741824; 1G = 1000000000; 1e3 = 1000; 0.1m is stored as 100u (= 0.0001). Order: 0.1m < 500m = 0.5 < 1e3 < 1G < 1Gi.
```

Lockfiles: a one-package update that also swaps the tarball of another package. Without arguments the tool asks git which lockfile changed since `HEAD`; for a pull request pass `base_ref` (`origin/main`) and `merge_base: true`, as the PR diff compares:

```console
$ printf '{"lockfileVersion": 3, "packages": {\n "": {"dependencies": {"debug": "^4.3.0"}},\n "node_modules/debug": {"version": "4.3.4", "resolved": "https://registry.npmjs.org/debug/-/debug-4.3.4.tgz", "integrity": "sha512-AAAA", "dependencies": {"ms": "^2.1.1"}},\n "node_modules/ms": {"version": "2.1.2", "resolved": "https://registry.npmjs.org/ms/-/ms-2.1.2.tgz", "integrity": "sha512-BBBB"}}}\n' > package-lock.json
$ git add package-lock.json && git -c user.name=dev -c user.email=dev@example.com -c commit.gpgsign=false commit -qm 'add lockfile'
$ sed -e 's/4\.3\.4/4.4.3/g' -e 's/AAAA/CCCC/' -e 's/BBBB/DDDD/' package-lock.json > new.json && mv new.json package-lock.json
$ devfacts call --summary lockfile_diff '{}'
package-lock.json, HEAD -> the working tree: npm lockfile v3, 2 -> 2 packages; 0 added, 0 removed, 1 upgraded (1 minor), 0 downgraded; names with several versions 0 -> 0. Direct: debug 4.3.4 -> 4.4.3 (minor). Signals: 1 high, 0 medium, 0 low (integrity-changed ms@2.1.2); do not merge until each high signal is explained.
$ devfacts call lockfile_diff '{}' | python3 -c 'import json,sys; s=json.load(sys.stdin)["signals"][0]; print(s["severity"], s["kind"], s["id"]); print(s["meaning"])'
high integrity-changed node_modules/ms
same name and version, different hash (npm integrity, Cargo checksum, wheel or sdist hash, go.sum line): the registry served other bytes or the lockfile was edited; compare with the registry (`npm view <name>@<version> dist.integrity`, PyPI's JSON API, sum.golang.org)
```

The structured result says more than the sentence. For the DST case it names what each scheduler does on that night: cronie and GitHub run the 02:30 job at 03:00, Kubernetes skips it, so a CronJob that must run daily should avoid 02:00-03:00 in zones with DST.

Combinatorial tests: a hand-made table that runs every browser on two systems and both locales, with Safari only on macOS. `check` finds the pairs it misses and the row that cannot run (it counts for nothing); `generate` keeps the good rows and adds the fewest it finds:

```console
$ printf '%s\n' '{"mode": "check", "parameters": {"Browser": ["Chrome", "Firefox", "Safari"], "OS": ["Linux", "macOS", "Windows"], "Locale": ["en", "ko"]}, "constraints": ["IF [Browser] = \"Safari\" THEN [OS] = \"macOS\""], "existing_rows": [{"Browser": "Chrome", "OS": "Linux", "Locale": "en"}, {"Browser": "Chrome", "OS": "Windows", "Locale": "ko"}, {"Browser": "Firefox", "OS": "macOS", "Locale": "ko"}, {"Browser": "Firefox", "OS": "Windows", "Locale": "en"}, {"Browser": "Safari", "OS": "macOS", "Locale": "en"}, {"Browser": "Safari", "OS": "Linux", "Locale": "ko"}]}' > table.json
$ devfacts call --summary test_matrix - < table.json
The 6 rows do not pass: 4 of 19 required 2-way value combinations are missing; 1 row breaks a constraint and is not counted. Fix or drop the rows in invalid_rows, then call mode=generate with the rest to add the fewest rows that close the gaps.
$ devfacts call test_matrix - < table.json | python3 -c 'import json,sys; r=json.load(sys.stdin); print(*r["missing"], r["invalid_rows"], sep="\n")'
{'Browser': 'Chrome', 'OS': 'macOS'}
{'Browser': 'Firefox', 'OS': 'Linux'}
{'Browser': 'Safari', 'Locale': 'ko'}
{'OS': 'Linux', 'Locale': 'ko'}
[{'index': 5, 'violates': ['constraints[0]: IF [Browser] = "Safari" THEN [OS] = "macOS"']}]
$ python3 -c 'import json; r=json.load(open("table.json")); r["mode"]="generate"; del r["existing_rows"][5]; json.dump(r, open("fixed.json","w"))'
$ devfacts call --summary test_matrix - < fixed.json
Kept the 5 existing rows and added 3 rows; the 8 rows cover all 19 required 2-way value combinations of 3 parameters (recounted: 0 missing, every row satisfies the constraints; no table can have fewer than 7 rows).
$ devfacts call test_matrix - < fixed.json | python3 -c 'import json,sys; r=json.load(sys.stdin); [print(*row, sep="\t") for row in [r["columns"]] + r["rows"][5:]]'
Browser	OS	Locale
Firefox	Linux	ko
Safari	macOS	ko
Chrome	macOS	ko
```

Each missing combination is a partial row: pass the `missing` list back as `existing_rows` to force exactly those cases in. PICT model text works as well as `parameters` (sub-models such as `{A, B, C} @ 3`, `~invalid` values, `IN`, `LIKE`, parameter-to-parameter comparisons). Constraint mistakes do not fail silently: a contradiction names the constraints involved, and a constraint value the parameter does not have, a value no row can hold, or a constraint that excludes nothing is a warning:

```console
$ devfacts call --summary test_matrix '{"mode":"generate","parameters":{"Retries":[0,1,3],"Timeout":["1s","30s"],"Cache":["on","off"]},"constraints":["IF [Retries] > 0 THEN [Timeout] = \"30s\"","[Cache] = \"on\"","[Retries] >= 1","[Timeout] = \"1s\""]}'
devfacts: no row satisfies the constraints: these 3 contradict each other (removing any one of them makes a row possible): constraints[0]: IF [Retries] > 0 THEN [Timeout] = "30s" | constraints[2]: [Retries] >= 1 | constraints[3]: [Timeout] = "1s"
$ devfacts call test_matrix '{"mode":"generate","parameters":{"OS":["Linux","macOS","Windows"],"Browser":["Chrome","Edge","Safari"]},"constraints":["IF [OS] <> \"macOS\" THEN [Browser] <> \"Safari\"","IF [OS] = \"Mac OS\" THEN [Browser] <> \"Edge\""]}' | python3 -c 'import json,sys; print(*json.load(sys.stdin)["warnings"], sep="\n")'
constraints[1]: "Mac OS" is not a value of [OS]
constraints[1]: IF [OS] = "Mac OS" THEN [Browser] <> "Edge" excludes no row: it holds for every combination (is a value or parameter in its condition misspelled?)
```

CORS: what Chrome does with a cross-origin `fetch()`, from the headers alone. With `credentials: 'include'` the preflight's `Access-Control-Allow-Origin: *` is refused; the tool names the step, prints the console message Chromium shows and the headers to send instead (here pasted as `curl -i` text):

```console
$ devfacts call --summary cors_check '{"origin":"https://app.example","url":"https://api.example/v1/cart","method":"PUT","request_headers":{"Content-Type":"application/json"},"credentials":"include","preflight_response_headers":"HTTP/1.1 204 No Content\nAccess-Control-Allow-Origin: *\nAccess-Control-Allow-Methods: PUT, POST"}'
Blocked at the preflight (OPTIONS https://api.example/v1/cart): Access-Control-Allow-Origin is `*`, which is refused when the request includes credentials (credentials: 'include'). (The preflight is sent because the method PUT is not GET, HEAD or POST; Content-Type `application/json` is not application/x-www-form-urlencoded, multipart/form-data or text/plain.) Fix the preflight response: `Access-Control-Allow-Origin: https://app.example`, `Access-Control-Allow-Credentials: true`, `Vary: Origin`, `Access-Control-Allow-Headers: content-type`. Note: credentials 'include': cookies are sent only if the cookie's SameSite and third-party cookie rules allow it.
$ devfacts call cors_check '{"origin":"https://app.example","url":"https://api.example/v1/cart","method":"PUT","request_headers":{"Content-Type":"application/json"},"credentials":"include","preflight_response_headers":"HTTP/1.1 204 No Content\nAccess-Control-Allow-Origin: *\nAccess-Control-Allow-Methods: PUT, POST"}' | python3 -c 'import json,sys; print(json.load(sys.stdin)["console"])'
Access to fetch at 'https://api.example/v1/cart' from origin 'https://app.example' has been blocked by CORS policy: Response to preflight request doesn't pass access control check: The value of the 'Access-Control-Allow-Origin' header in the response must not be the wildcard '*' when the request's credentials mode is 'include'.
```

Without any response the tool says what the browser will send and what the server must answer, with `curl` commands that send the same requests, so the live server's headers can be checked next:

```console
$ devfacts call --summary cors_check '{"origin":"http://localhost:5173","url":"https://api.example/v1/orders","method":"POST","request_headers":{"Content-Type":"application/json","Authorization":"Bearer t"}}'
Chromium sends a preflight first (Content-Type `application/json` is not application/x-www-form-urlencoded, multipart/form-data or text/plain; authorization is not a CORS-safelisted header): OPTIONS https://api.example/v1/orders with Origin: http://localhost:5173, Access-Control-Request-Method: POST, Access-Control-Request-Headers: authorization,content-type. For JavaScript to read the response, the server must answer the preflight with a 2xx status such as 204 (no redirect), `Access-Control-Allow-Origin: http://localhost:5173`, `Access-Control-Allow-Headers: authorization, content-type`; and the response with `Access-Control-Allow-Origin: http://localhost:5173`.
$ devfacts call cors_check '{"origin":"http://localhost:5173","url":"https://api.example/v1/orders","method":"POST","request_headers":{"Content-Type":"application/json","Authorization":"Bearer t"}}' | python3 -c 'import json,sys; [print(r["curl"]) for r in json.load(sys.stdin)["network"]]'
curl -sS -o /dev/null -D - -X OPTIONS https://api.example/v1/orders -H 'Origin: http://localhost:5173' -H 'Access-Control-Request-Method: POST' -H 'Access-Control-Request-Headers: authorization,content-type'
curl -sS -o /dev/null -D - -X POST https://api.example/v1/orders -H 'Origin: http://localhost:5173' -H 'Content-Type: application/json' -H 'Authorization: Bearer t'
```

A response header that JavaScript reads must be listed in `Access-Control-Expose-Headers`:

```console
$ devfacts call --summary cors_check '{"origin":"https://app.example","url":"https://api.example/v1/items","read":["X-Total-Count"],"response_headers":"HTTP/2 200\naccess-control-allow-origin: *\ncontent-type: application/json\nx-total-count: 42"}'
Readable, but x-total-count is hidden: Chromium sends it without a preflight, and JavaScript gets the 200 response; response.headers shows content-type and hides access-control-allow-origin, x-total-count. JavaScript cannot read x-total-count (headers.get() returns null); fix the response: `Access-Control-Expose-Headers: x-total-count`.
```

Content-Security-Policy: which of a page's loads its policies allow, and the change that allows the rest. A nonce switches `'unsafe-inline'` off, so the `onclick` handler is blocked while the nonced script runs, and a CDN script needs its origin listed; each check carries the console message Chromium prints:

```console
$ devfacts call --summary csp_check "{\"page_url\": \"https://shop.example/cart\", \"policy\": \"script-src 'self' 'nonce-r4nd0m' 'unsafe-inline'\", \"loads\": [{\"type\": \"script-attr\", \"content\": \"buy()\"}, {\"type\": \"inline-script\", \"content\": \"init()\", \"nonce\": \"r4nd0m\"}, {\"type\": \"script\", \"url\": \"https://cdn.example/lib.js\"}]}"
2 of 3 blocked: script-attr buy() by script-src; fix: add 'sha256-ZUkDx5zQn1d2Aa5kWlZMZ2frL4k4v9cD4oOrsrBejPE=' 'unsafe-hashes' to script-src; script https://cdn.example/lib.js by script-src; fix: add https://cdn.example to script-src. Lint: 1 warning.
$ devfacts call csp_check "{\"page_url\": \"https://shop.example/cart\", \"policy\": \"script-src 'self' 'nonce-r4nd0m' 'unsafe-inline'\", \"loads\": [{\"type\": \"script-attr\", \"content\": \"buy()\"}]}" | python3 -c 'import json,sys; r=json.load(sys.stdin)["results"][0]; print(r["checks"][0]["console"]); print(r["fixes"][0]["why"])'
Executing inline event handler violates the following Content Security Policy directive 'script-src 'self' 'nonce-r4nd0m' 'unsafe-inline''. Note that 'unsafe-inline' is ignored if either a hash or nonce value is present in the source list. The action has been blocked.
script-src allows event handler attributes only with 'unsafe-hashes' and its hash: add 'sha256-ZUkDx5zQn1d2Aa5kWlZMZ2frL4k4v9cD4oOrsrBejPE=' and 'unsafe-hashes'. Better: move the code to a script file (addEventListener instead of the attribute). Its 'unsafe-inline' does nothing here (a nonce or hash is listed, or 'strict-dynamic').
```

`upgrade-insecure-requests` rewrites an `http:` image or script URL before the policy sees it, but `fetch()` (and `sendBeacon()`, `<audio>` and `<video>`; a load's `via` says whether it is `fetch()`, `XMLHttpRequest`, `EventSource` or `sendBeacon()`) checks the URL as written first, so the upgrade does not rescue it; the fix is the https URL in the code:

```console
$ devfacts call --summary csp_check "{\"page_url\": \"http://shop.example/cart\", \"policy\": \"default-src 'self'; connect-src https:; upgrade-insecure-requests\", \"loads\": [{\"type\": \"connect\", \"url\": \"http://api.example/v1/cart\"}, {\"type\": \"img\", \"url\": \"http://img.example/a.png\"}]}"
2 of 2 blocked: connect http://api.example/v1/cart by connect-src; fix: request https://api.example/v1/cart instead; img http://img.example/a.png by default-src; fix: add https://img.example to img-src.
$ devfacts call csp_check "{\"page_url\": \"http://shop.example/cart\", \"policy\": \"default-src 'self'; connect-src https:; upgrade-insecure-requests\", \"loads\": [{\"type\": \"connect\", \"url\": \"http://api.example/v1/cart\"}]}" | python3 -c 'import json,sys; r=json.load(sys.stdin)["results"][0]; print(r["error"])'
Fetch API cannot load http://api.example/v1/cart. Refused to connect because it violates the document's Content Security Policy.
```

An `<object>` that shows a document (an SVG here) loads it in a nested frame, which `frame-src`, or the `default-src` it falls back to, must allow as well as `object-src`. A `<meta>` policy cannot set `frame-ancestors` or `report-uri`, which the lint says:

```console
$ devfacts call --summary csp_check "{\"page_url\": \"https://shop.example/\", \"policy\": \"default-src 'none'; object-src 'self'\", \"loads\": [{\"type\": \"object\", \"url\": \"/logo.svg\"}]}"
Blocked: object https://shop.example/logo.svg by default-src; fix: add 'self' to frame-src.
$ devfacts call csp_check "{\"page_url\": \"https://shop.example/\", \"meta\": \"<meta http-equiv=\\\"Content-Security-Policy\\\" content=\\\"default-src *; frame-ancestors 'none'; report-uri /csp\\\">\"}" | python3 -c 'import json,sys; [print(f["rule"] + ": " + f["message"]) for f in json.load(sys.stdin)["lint"]]'
ignored-in-meta: 'frame-ancestors' is ignored when delivered in a <meta> element
ignored-in-meta: 'report-uri' is ignored when delivered in a <meta> element
default-src-does-not-cover: default-src does not apply to base-uri, form-action; they allow everything unless set
```

Each check names its `step` (`main`, `as-written`, `redirect`, `nested-frame`, `nested-frame-redirect`), the policy, the directive that decided and whether it was a fallback, cspguard's reason code and the console message (null where Chromium prints none). A fix carries the directives to change (`edits`), the whole policy after the change (`policy_after`), or the element (`markup`) or code change (`load_after`), and is checked against the engine before it is offered.

HTTP caching: paste the response head as `curl -sI` prints it and say when the repeat request comes. Each cache gets its verdict with the clause that decided, and the second at which the answer changes:

```console
$ devfacts call --summary http_cache_check '{"response":"HTTP/2 200\ndate: Thu, 01 Jan 2026 00:00:00 GMT\ncache-control: public, max-age=300, s-maxage=3600, must-revalidate\netag: \"v7\"\nset-cookie: sid=1","response_age_seconds":600}'
Shared cache (CDN, proxy): stores it (storable because of public [RFC 9111 §3]); lifetime 3600 s: s-maxage=3600 (a shared cache uses it over max-age and Expires); a repeat at +600 s is served from the cache (served from the cache until +3600 s, then revalidated). Private cache (browser): stores it (storable because of public [RFC 9111 §3]); lifetime 300 s: max-age=300; a repeat at +600 s is revalidated with the origin before use, sending If-None-Match: "v7" because must-revalidate forbids serving it stale [RFC 9111 §4.2.4] (served from the cache until +300 s, then revalidated). http-cache-semantics 4.3.0 (got, cacheable-request, npm) differs: in the shared cache repeat request: validate (must-revalidate-while-fresh). Findings: high httpcache/set-cookie-shared: a shared cache may store this response with its Set-Cookie and hand that cookie to other users (RFC 9111 §7.3); add private or no-store, or drop Set-Cookie.
$ devfacts call http_cache_check '{"response":"HTTP/2 200\ndate: Thu, 01 Jan 2026 00:00:00 GMT\ncache-control: max-age=600, stale-while-revalidate=60\netag: \"v7\""}' | python3 -c 'import json,sys; [print(c["cache"], ", ".join("%s from +%d s" % (t["outcome"], t["from_seconds"]) for t in c["timeline"])) for c in json.load(sys.stdin)["caches"]]'
shared fresh from +0 s, stale-while-revalidate from +600 s, validate from +660 s
private fresh from +0 s, stale-while-revalidate from +600 s, validate from +660 s
```

A response without `Cache-Control` is still cached, from its `Last-Modified`; and `no-cache` stores:

```console
$ devfacts call --summary http_cache_check '{"response":{"headers":{"Date":"Thu, 01 Jan 2026 00:00:00 GMT","Last-Modified":"Mon, 01 Dec 2025 00:00:00 GMT"}},"cache":"private","response_age_seconds":86400}'
Private cache (browser): stores it (storable because of a heuristically cacheable status [RFC 9111 §3]); lifetime 267840 s: no explicit freshness: 10% of Date - Last-Modified = 267840 s; a repeat at +86400 s is served from the cache (served from the cache until +267840 s, then revalidated). Findings: medium httpcache/heuristic-freshness: no max-age or Expires: caches may reuse this for 267840 s without asking (10% of the time since Last-Modified, RFC 9111 §4.2.2). Set max-age or no-cache explicitly.
$ devfacts call --summary http_cache_check '{"response":{"headers":{"Cache-Control":"no-cache","ETag":"\"a\""}},"cache":"shared"}'
Shared cache (CDN, proxy): stores it (storable because of a heuristically cacheable status [RFC 9111 §3]); lifetime 0 s: no explicit freshness and no usable Last-Modified: lifetime 0 (stale at once); a repeat at +0 s is revalidated with the origin before use, sending If-None-Match: "a" because the response says no-cache: every reuse needs validation [RFC 9111 §5.2.2.4].
```

Date format strings: without `instants`, `date_format` renders four trap instants as wall-clock times in `timezone` (default UTC): the last Monday of 2025 (already in week 1 of 2026), New Year 2027 at midnight (ISO week 53 of 2026), a leap day at noon, and single-digit fields with half a second.

```console
$ devfacts call --summary date_format '{"pattern":"YYYY-MM-dd","dialect":"java"}'
java prints "YYYY-MM-dd" as "2026-12-29" at 2025-12-29T13:05:09.123456789Z, "2027-01-01" at 2027-01-01T00:00:00Z, "2024-02-29" at 2024-02-29T12:00:00Z and "2025-07-04" at 2025-07-04T09:08:07.5Z. High: YYYY is the week-based year, not the calendar year: it prints 2026 on 2025-12-29 (en); use yyyy. 1 low-severity note in findings. Other LDML libraries: date-fns rejects it (use `yyyy` instead of `YYYY` (week-numbering year); date-fns throws unless useAdditionalWeekYearTokens is set); java-sdf and icu print the same.
$ devfacts call --summary date_format '{"pattern":"yyyy-MM-dd HH:mm:ss.SSSSSS","dialect":"sdf","instants":["2025-12-29T13:05:09.123456Z"]}'
java-sdf prints "yyyy-MM-dd HH:mm:ss.SSSSSS" as "2025-12-29 13:05:09.000123" at 2025-12-29T13:05:09.123456Z. High: SimpleDateFormat SSSSSS is the millisecond count zero-padded to 6 digits, not a fraction: .123 prints 000123 (java.time prints 123456). Other LDML libraries: java prints "2025-12-29 13:05:09.123456" at 2025-12-29T13:05:09.123456Z (not "2025-12-29 13:05:09.000123"); icu and date-fns print "2025-12-29 13:05:09.123000" at 2025-12-29T13:05:09.123456Z (not "2025-12-29 13:05:09.000123").
```

A pattern written for the other family is caught, with the pattern to write instead, and `translate_to` rewrites a pattern for other libraries; a translation is `verified` only when both libraries print the same text at 110 sample instants:

```console
$ devfacts call --summary date_format '{"pattern":"%Y-%m-%d %H:%M","dialect":"kotlin","instants":["2025-07-04T09:08:07Z"],"compare":false}'
java prints "%Y-%m-%d %H:%M" as "%2025-%8-%4 %9:%7" at 2025-07-04T09:08:07Z. High: % is literal text in java, not a conversion: %Y reads as '%' then the field Y, so the pattern prints "%2026-%5-%29 %13:%12" on 2025-12-29; it is a strftime pattern: in java write yyyy-MM-dd HH:mm. High: Y is the week-based year, not the calendar year: it prints 2026 on 2025-12-29 (en); use y. 1 low-severity note in findings.
$ devfacts call --summary date_format '{"pattern":"%Y-%m-%dT%H:%M:%S.%f%z","dialect":"python","instants":["2025-12-29T13:05:09.123456Z"],"translate_to":["java","ruby","date-fns"],"compare":false}'
python prints "%Y-%m-%dT%H:%M:%S.%f%z" as "2025-12-29T13:05:09.123456+0000" at 2025-12-29T13:05:09.123456Z. No traps found. Translation: for java write yyyy-MM-dd'T'HH:mm:ss.SSSSSSxxxx (verified at 110 sample instants). Translation: for ruby write %Y-%m-%dT%H:%M:%S.%6N%z (verified at 110 sample instants). Translation: date-fns has no exact translation: no date-fns token prints the fraction of second, 6 digits.
```

Instants without an offset are wall-clock times in `timezone`; one in a daylight-saving gap is moved later by the gap, as java.time and Python do, and the note says so. The structured result carries each token's meaning, each render with its local time and calendar facts, and the findings:

```console
$ devfacts call date_format '{"pattern":"hh:mm","dialect":"java","instants":["2025-03-09T02:30:00"],"timezone":"America/New_York","compare":false}' | python3 -m json.tool
{
    "dialect": "java",
    "library": "java.time.format.DateTimeFormatter (Java 21)",
    "family": "ldml",
    "pattern": "hh:mm",
    "timezone": "America/New_York",
    "locale": "en",
    "accepted": true,
    "error": null,
    "tokens": [
        {
            "start": 0,
            "end": 2,
            "text": "hh",
            "kind": "field",
            "meaning": "hour 1-12, at least 2 digits"
        },
        {
            "start": 2,
            "end": 3,
            "text": ":",
            "kind": "literal",
            "meaning": "literal \":\""
        },
        {
            "start": 3,
            "end": 5,
            "text": "mm",
            "kind": "field",
            "meaning": "minute, at least 2 digits"
        }
    ],
    "renders": [
        {
            "at": "2025-03-09T07:30:00Z",
            "local": "2025-03-09T03:30:00-04:00",
            "note": "2025-03-09T02:30:00 does not exist in America/New_York (a DST gap); java.time and Python move it later by the gap, to 2025-03-09T03:30:00-04:00; Sunday, day 68 of 2025, ISO week 2025-W10, en week 11 of 2025 (weeks start on Sunday), EDT -04:00",
            "output": "03:30",
            "error": null
        }
    ],
    "findings": [
        {
            "rule": "hour12-without-marker",
            "severity": "medium",
            "message": "hh is a 12-hour clock and the pattern has no AM/PM marker (a): 01:00 and 13:00 print the same",
            "start": 0,
            "end": 2,
            "text": "hh"
        }
    ],
    "other_dialects": [],
    "translations": []
}
```

Dialects: `java` (java.time `DateTimeFormatter`, also Kotlin), `java-sdf` (`SimpleDateFormat`), `icu` (ICU4C/ICU4J, Swift and Objective-C `DateFormatter`, Android), `date-fns`, `c` (glibc `strftime`), `python`, `ruby`, `php` (`strftime`); locales `en`, `en-US`, `en-GB`. moment, Day.js, Luxon, Go layouts, PHP `date()`, .NET and SQL templates are not covered yet: the tool refuses them and says how they differ instead of letting a model pass `date-fns` or `java` for them.

Relative URLs need no files either. Python's `urljoin` resolves only for the schemes it lists, so against an `s3://` base it hands the reference back:

```console
$ devfacts call --summary url_resolve '{"base":"s3://bucket/reports/2026/q4.csv","references":["../summary.csv"]}'
The readers disagree on `../summary.csv`: whatwg, rfc3986 and go give `s3://bucket/reports/summary.csv`; python gives `../summary.csv`. Python's urljoin resolves only against the schemes in urllib.parse.uses_relative (http, https, ftp, file, ws, wss, sftp, svn and a few more); the base's scheme `s3:` is not one of them, so urljoin returns the reference unchanged.
$ devfacts call url_resolve '{"base":"https://example.com/docs/guide/intro.html#setup","references":["","http:faq","..\\api/"," next.html","%2e%2e/faq","x//y"]}' | python3 -c 'import json,sys; [print(repr(r["reference"]), *[a["reader"] + "=" + str(a["result"]) for a in r["answers"]]) for r in json.load(sys.stdin)["results"]]'
'' whatwg=https://example.com/docs/guide/intro.html rfc3986=https://example.com/docs/guide/intro.html python=https://example.com/docs/guide/intro.html#setup go=https://example.com/docs/guide/intro.html#setup
'http:faq' whatwg=http://faq/ rfc3986=http:faq python=http:faq go=http:faq
'..\\api/' whatwg=https://example.com/docs/api/ rfc3986=https://example.com/docs/guide/..\api/ python=https://example.com/docs/guide/..\api/ go=https://example.com/docs/guide/..%5Capi/
' next.html' whatwg=https://example.com/docs/guide/next.html rfc3986=https://example.com/docs/guide/ next.html python=https://example.com/docs/guide/next.html go=https://example.com/docs/guide/%20next.html
'%2e%2e/faq' whatwg=https://example.com/docs/faq rfc3986=https://example.com/docs/guide/%2e%2e/faq python=https://example.com/docs/guide/%2e%2e/faq go=https://example.com/docs/guide/%2e%2e/faq
'x//y' whatwg=https://example.com/docs/guide/x//y rfc3986=https://example.com/docs/guide/x//y python=https://example.com/docs/guide/x/y go=https://example.com/docs/guide/x//y
$ devfacts call --summary url_resolve '{"base":"http://example.com/files/","references":["100%.html"]}'
The readers disagree on `100%.html`: whatwg, rfc3986 and python give `http://example.com/files/100%.html`; go fails (url.Parse (reference): invalid URL escape). Go's url.Parse rejects a `%` that is not followed by two hex digits (and, in a host, any escape of an ASCII byte other than %25); the other readers keep the `%` as written.
```

Each result also lists the components that differ (`scheme`, `authority`, `path`, `query`, `fragment`, with `same_after` when the values only differ in percent-encoding, letter case or a default port) and every cause that applies, such as `backslash`, `whitespace` and `encoded-dot-segment` for the browser's readings above.

Text length: the tool counts in every unit at once, and for each target says whether the text fits and where to cut it. One apostrophe outside GSM-7 makes the SMS UCS-2 (70 per message instead of 160), and a 16-unit `maxlength` is cut between clusters:

```console
$ devfacts call --summary text_measure '{"text":"Don’t forget: 3pm 😀","targets":["sms",{"target":"utf16","limit":16}]}'
"Don’t forget: 3pm 😀" is 24 UTF-8 bytes (Rust/Go len), 20 UTF-16 units (JavaScript .length, HTML maxlength), 19 code points (Python len), 19 grapheme clusters (what a reader sees) and 20 terminal cells. sms: UCS-2 20 UTF-16 units: 1 message of up to 70; UCS-2 because U+2019 ’ and U+1F600 😀 are not in GSM-7 (GSM-7 fits 160 per message, 153 when split); fits the limit of 1 message. utf16: 20 UTF-16 units; over 16 by 4; cut at JavaScript index 16, Python index 16, byte 18 (keeps 16 grapheme clusters, ends "rget: 3p").
```

A database column counts in its own unit, and some refuse characters outright:

```console
$ devfacts call --summary text_measure '{"text":"😀😀😀","targets":["mysql_utf8mb4","mysql_utf8mb3","sqlserver_nvarchar","oracle_byte"],"limit":3}'
"😀😀😀" is 12 UTF-8 bytes (Rust/Go len), 6 UTF-16 units (JavaScript .length, HTML maxlength), 3 code points (Python len), 3 grapheme clusters (what a reader sees) and 6 terminal cells. mysql_utf8mb4: 3 characters: fits MySQL VARCHAR(3) CHARACTER SET utf8mb4 (0 left). mysql_utf8mb3: MySQL VARCHAR(3) CHARACTER SET utf8mb3 cannot store U+1F600 😀: fails with ERROR 1366 (HY000): Incorrect string value; utf8mb4 stores it; nothing fits before U+1F600 😀. sqlserver_nvarchar: 6 UTF-16 units is over 3 by 3: SQL Server nvarchar(3) fails with Msg 2628: String or binary data would be truncated; cut at JavaScript index 2, Python index 1, byte 4 (keeps 1 grapheme cluster, ends "😀"). oracle_byte: 12 bytes is over 3 by 9: Oracle VARCHAR2(3 BYTE) fails with ORA-12899: value too large for column; nothing fits: the first grapheme cluster is already over.
```

The cut never splits a cluster: 5 UTF-16 units of `가나다👍🏽라` keep `가나다`, because the thumbs-up with its skin tone is 4 units and cannot be halved. `index` is the Python slice, `utf16` the JavaScript one, `byte` the Rust and Go one:

```console
$ devfacts call text_measure '{"text":"가나다👍🏽라","targets":[{"target":"utf16","limit":5}]}' | python3 -m json.tool --no-ensure-ascii
{
    "unicode": "17.0.0",
    "ambiguous_wide": false,
    "lengths": {
        "utf8": 20,
        "utf16": 8,
        "code_points": 6,
        "graphemes": 5,
        "width": 10,
        "width_ignoring_controls": 10,
        "line_breaks": 0
    },
    "targets": [
        {
            "target": "utf16",
            "counts": "UTF-16 code units",
            "length": 8,
            "limit": 5,
            "fits": false,
            "outcome": "over",
            "message": "8 UTF-16 units; over 5 by 3",
            "error": null,
            "refused": [],
            "cut": {
                "byte": 9,
                "utf16": 3,
                "index": 3,
                "graphemes": 3,
                "length": 3,
                "dropped_graphemes": 2,
                "stopped_before": null,
                "before": "가나다",
                "after": "👍🏽라"
            }
        }
    ],
    "hidden": [],
    "hidden_total": 0,
    "hidden_tag_text": null
}
```

Targets: the units `utf8`, `utf16`, `code_points`, `graphemes`, `width`; `x` (limit 280 unless given), `sms` (the limit counts messages, 1 unless given), `cp949`, `euc_kr`; and the column types `mysql_utf8mb4`, `mysql_utf8mb3`, `postgres`, `sqlserver_nvarchar`, `sqlserver_varchar_utf8`, `oracle_byte`, `oracle_char`, `oracle_nvarchar2`, whose limit is the `n` of the declaration. Without targets every platform and column is measured; a `limit` without targets is refused, and so are names such as `characters` or `varchar` that do not say which unit counts: the error lists the units they could mean.

Python dependency lines need no files either. `~=1.4.2` is `>=1.4.2` and `==1.4.*`, a local version such as `+cu121` matches a specifier without one, and a pre-release is refused while a final release matches:

```console
$ devfacts call --summary python_requirement_check '{"requirement":"~=1.4.2","versions":["1.4.9","1.5.0","1.4.2+cu121","1.4.10rc1"]}'
`~=1.4.2` is ~=1.4.2 in packaging's normal form, versions [1.4.2, 1.5.dev0). Allowed: 2 of 4 versions (1.4.10rc1 also matches but is a pre-release, which pip skips while a final release matches); pip picks 1.4.9.
$ devfacts call python_requirement_check '{"requirement":"~=1.4.2","versions":["1.4.9","1.5.0","1.4.2+cu121","1.4.10rc1"]}' | python3 -c 'import json,sys; [print(r["version"], r["reason"], *[r["excluded_by"]] * bool(r["excluded_by"])) for r in json.load(sys.stdin)["results"]]'
1.4.9 matches
1.5.0 excluded ~=1.4.2
1.4.2+cu121 matches
1.4.10rc1 matches_prerelease
```

A marker is decided for the Python and platform given, comparison by comparison, and the comparisons that do not do what they seem are named:

```console
$ devfacts call --summary python_requirement_check '{"requirement":"torch==2.3.*; python_version in \"3.10 3.11\"","python":"3.1"}'
`torch==2.3.*; python_version in "3.10 3.11"` is valid: torch ==2.3.*, versions [2.3.dev0, 2.4.dev0). The marker `python_version in "3.10 3.11"` is true here, so pip installs it. `python_version in "3.10 3.11"` is a substring test, not a version test: "3.1" is in "3.10". Use comparisons (python_version >= "3.10" and python_version < "3.12") or ==.
$ devfacts call --summary python_requirement_check '{"requirement":"pywin32>=306; platform_system == \"windows\"","platform":"windows","python":"3.12"}'
`pywin32>=306; platform_system == "windows"` is valid: pywin32 >=306, versions [306, +inf). The marker `platform_system == "windows"` is false here, so pip skips this requirement. `platform_system == "windows"`: marker strings are case-sensitive; platform_system is "Windows", never "windows".
$ devfacts call --summary python_requirement_check '{"requirement":"requests >=2 <3"}'
`requests >=2 <3` is not a valid PEP 508 requirement: Expected comma (within version specifier), semicolon (after version specifier) or end. Specifiers are joined with commas, not spaces: >=2,<3.
```

Each comparison in `marker.comparisons` says how packaging compared it: `version` (PEP 440, for `python_version`, `python_full_version`, `implementation_version` and `platform_release` when both sides are versions), `string_equality`, `string_order_false` (`<` and `>` on strings are always false), `substring` (`in`, `not in`), `undefined` (pip raises) or `missing`. With `extras` (the extras the parent was installed with), an `extra == "..."` marker is evaluated once per extra, as pip does.

Wheels: the machine is the newest platform tag it accepts, so CentOS 7 is `manylinux2014_x86_64` (glibc 2.17). A `manylinux_2_28` wheel needs glibc 2.28, and of the wheels that install pip takes the best-ranked tag:

```console
$ devfacts call --summary wheel_compat '{"wheels":["numpy-2.3.0-cp312-cp312-manylinux_2_28_x86_64.whl","numpy-2.3.0-cp312-cp312-manylinux_2_17_x86_64.manylinux2014_x86_64.whl","numpy-2.3.0-cp312-cp312-musllinux_1_2_x86_64.whl"],"python":"3.12","platform":"manylinux2014_x86_64"}'
CPython 3.12 on Linux x86_64, glibc 2.17: 1 of 3 wheels install; 2 do not, the first (numpy-2.3.0-cp312-cp312-manylinux_2_28_x86_64.whl): manylinux_2_28_x86_64 needs glibc 2.28 or newer; this system has glibc 2.17. pip picks numpy-2.3.0-cp312-cp312-manylinux_2_17_x86_64.manylinux2014_x86_64.whl for numpy.
```

`pip download --platform` is another matter: pip takes the platform literally, so the same `manylinux_2_17` wheel that a glibc 2.28 machine installs is refused for `--platform manylinux_2_28_x86_64`. Free-threaded CPython does not load the stable ABI:

```console
$ devfacts call --summary wheel_compat '{"wheels":["numpy-2.3.0-cp312-cp312-manylinux_2_17_x86_64.manylinux2014_x86_64.whl"],"python":"3.12","platform":"manylinux_2_28_x86_64"}'
CPython 3.12 on Linux x86_64, glibc 2.28: numpy-2.3.0-cp312-cp312-manylinux_2_17_x86_64.manylinux2014_x86_64.whl installs, as cp312-cp312-manylinux_2_17_x86_64 (#13 of 771 accepted tags).
$ devfacts call --summary wheel_compat '{"wheels":["numpy-2.3.0-cp312-cp312-manylinux_2_17_x86_64.manylinux2014_x86_64.whl"],"python":"3.12","platform":"manylinux_2_28_x86_64","pip":true}'
pip --python-version 3.12 --platform manylinux_2_28_x86_64: numpy-2.3.0-cp312-cp312-manylinux_2_17_x86_64.manylinux2014_x86_64.whl does not install: pip takes --platform manylinux_2_28_x86_64 literally and does not accept manylinux_2_17_x86_64, which a real Linux x86_64, glibc 2.28 machine accepts (pip widens only manylinux2014/2010, macosx, ios and android tags); add --platform manylinux_2_17_x86_64. No numpy wheel here installs: pip falls back to the source distribution if there is one (and needs a compiler for compiled code), or reports `No matching distribution found` with --only-binary :all:.
$ devfacts call --summary wheel_compat '{"wheels":["cryptography-44.0.0-cp39-abi3-macosx_10_9_universal2.whl"],"python":"3.13t","platform":"macosx_14_0_arm64"}'
CPython 3.13 free-threaded on macOS 14.0 arm64: cryptography-44.0.0-cp39-abi3-macosx_10_9_universal2.whl does not install: cp39-abi3: the stable ABI (abi3) does not load on free-threaded CPython 3.13t; it needs a cp313t, abi3t or pure-Python wheel. No cryptography wheel here installs: pip falls back to the source distribution if there is one (and needs a compiler for compiled code), or reports `No matching distribution found` with --only-binary :all:.
```

A wheel may be given as a path or a download URL (the query and `#sha256=` fragment are dropped, `%2B` is decoded). Each result carries the reasons with stable codes (`glibc_too_old`, `musl_too_old`, `manylinux_floor`, `libc`, `arch`, `macos_arch`, `macos_too_old`, `abi`, `abi3_free_threaded`, `python_version`, `python_too_old`, `implementation`, `pip_literal`, `host_platforms`, ...), and `environment.top_tags` lists the accepted tags in pip's order (`top_tags` sets how many).

git configuration: the tool reads the files git reads (here `HOME` points at a scratch home, and `GIT_CONFIG_NOSYSTEM=1` leaves `/etc/gitconfig` out). An `author.email` in `~/.gitconfig` beats the `user.email` the repository sets, for the author only:

```console
$ mkdir -p home && printf '[user]\n\tname = Ann\n\temail = ann@personal.example\n[author]\n\temail = ann@corp.example\n' > home/.gitconfig
$ git config user.email ann@oss.example
$ HOME=$PWD/home GIT_CONFIG_NOSYSTEM=1 devfacts call --summary gitconfig_explain '{"keys":["user.email"]}'
user.email = ann@oss.example, from .git/config:7 (local config); git reads files in the order system, global, local, worktree, an included file at the line that includes it, and the last value wins, so it overrides 1 earlier value: ~/.gitconfig:3 (ann@personal.example). git commit writes author Ann <ann@corp.example> and committer Ann <ann@oss.example>. Note: author.email at ~/.gitconfig:5 beats user.email at .git/config:7 for the author, whatever file each is in.
```

Credential helpers: an empty `helper =` clears the helpers before it, for that host only, and a section with another port does not apply:

```console
$ printf '[credential]\n\thelper = cache\n[credential "https://git.corp.example"]\n\thelper =\n\thelper = store\n[credential "git.corp.example:8443"]\n\thelper = manager\n[alias]\n\tlg = --no-pager log --oneline\n' >> home/.gitconfig
$ HOME=$PWD/home GIT_CONFIG_NOSYSTEM=1 devfacts call --summary gitconfig_explain '{"url":"https://git.corp.example/team/app.git","aliases":["lg"]}'
https://git.corp.example/team/app.git is fetched as written; git asks 1 credential helper for https://git.corp.example/team/app.git, in this order: store (~/.gitconfig:10), after an empty helper = cleared 1 earlier one; 1 credential entry for the same host does not apply. git lg fails with "fatal: alias 'lg' changes environment variables.": an alias may not start with --no-pager, an option that changes git's environment; run git through a shell instead: !git --no-pager log --oneline (alias.lg at ~/.gitconfig:14); exit status 128.
```

Without `keys`, `url`, `remote` or `aliases` the result is an overview: the files git reads, every include with whether it applied and why not, what breaks git or is silently ignored, and every alias git cannot run. A `[includeIf "gitdir:~/work"]` without the trailing slash shows up there with the fix (`write gitdir:~/work/ to cover every repository below it`).

Docker Compose: a base file, an override file and a `.env`, run from `shop/` with `NGINX_TAG` set in the shell. The override's port is added to the base's, its `command` replaces the base's, the shell beats `.env`, and the service with a profile is left out:

```console
$ mkdir -p shop && printf 'name: shop\nservices:\n  web:\n    image: "nginx:${NGINX_TAG:-latest}"\n    command: ["nginx", "-g", "daemon off;"]\n    ports: ["8080:80"]\n    environment:\n      API_URL: ${API_URL}\n      MODE: prod\n  debug:\n    image: busybox\n    profiles: [dev]\n' > shop/compose.yaml
$ printf 'services:\n  web:\n    command: ["nginx-debug", "-g", "daemon off;"]\n    ports: ["8081:80"]\n    environment:\n      MODE: dev\n' > shop/compose.override.yaml && printf 'NGINX_TAG=1.27\n' > shop/.env
$ devfacts call --summary compose_config '{"dir":"shop","env":{"NGINX_TAG":"1.29"}}'
docker compose config: project shop, 1 service (web); left out by profiles: debug; 1 variable not set and became an empty string: API_URL.
$ devfacts call compose_config '{"dir":"shop","env":{"NGINX_TAG":"1.29"}}' | python3 -c 'import json,re,sys; r=json.load(sys.stdin); web=r["services"][0]; [print(k["key"], json.dumps(web["config"][k["key"]]), "<-", ", ".join("%s:%d" % (p["file"], p["line"]) for p in k["set_in"]) or "compose", "|", re.split("[:;]", k["merge"])[0]) for k in web["keys"]]; [print("$" + v["name"], "=", repr(v["value"]), "from", v["file"] or v["source"]) for v in r["variables"]]'
command ["nginx-debug", "-g", "daemon off;"] <- shop/compose.yaml:5, shop/compose.override.yaml:3 | replaced as a whole
environment {"API_URL": "", "MODE": "dev"} <- shop/compose.yaml:7, shop/compose.override.yaml:5 | merged by name
image "nginx:1.29" <- shop/compose.yaml:4 | replaced
networks {"default": null} <- compose | merged by name (list and mapping forms mix)
ports [{"mode": "ingress", "protocol": "tcp", "published": "8080", "target": 80}, {"mode": "ingress", "protocol": "tcp", "published": "8081", "target": 80}] <- shop/compose.yaml:6, shop/compose.override.yaml:4 | appended
$API_URL = None from unset
$NGINX_TAG = '1.29' from shell
```

A `${VAR:?message}` that is missing is the one interpolation docker compose refuses; the tool returns its error and where the variable is used:

```console
$ printf 'services:\n  db:\n    image: postgres\n    environment:\n      POSTGRES_PASSWORD: ${DB_PASSWORD:?set DB_PASSWORD in .env}\n' > shop/compose.yaml && rm shop/compose.override.yaml
$ devfacts call --summary compose_config '{"dir":"shop"}'
docker compose config fails: error while interpolating services.db.environment.POSTGRES_PASSWORD: required variable DB_PASSWORD is missing a value: set DB_PASSWORD in .env
```

`glob_match` asks every tool that reads globs, or the one a file name names. The same pattern, nine readers:

```console
$ devfacts call --summary glob_match '{"patterns":["**/*.js"],"paths":["a.js","src/a.js"],"dialects":["minimatch10","picomatch4","bash","gitignore","fnmatch","pathlib313","gopath","dockerignore","gha"]}'
2 paths × 9 dialects: 1 path gets the same answer from every dialect, 1 does not: `a.js` yes in 6 (minimatch10, picomatch4, bash, gitignore, dockerignore and gha), no in 3 (fnmatch, pathlib313 and gopath).
```

The `.gitignore` written above, read by git and, for comparison, by BuildKit as if it were a `.dockerignore`:

```console
$ devfacts call --summary glob_match '{"file":".gitignore","paths":["build/keep.txt","build/app.o","debug.log"],"dialects":["gitignore","dockerignore"]}'
3 paths × 2 dialects: 2 paths get the same answer from every dialect, 1 does not: `build/keep.txt` yes in gitignore, no in dockerignore.
```

A GitHub Actions `paths:` filter, and whether the workflow runs for a push that changed only the docs:

```console
$ devfacts call --summary glob_match '{"patterns":["sub-project/**","!sub-project/docs/**"],"paths":["sub-project/docs/a.md"],"github_filter":"paths"}'
GitHub Actions filter: `sub-project/docs/a.md` is not included by the filter (line 2 `!sub-project/docs/**`). GitHub Actions paths: the workflow does not run for this push.
```

Patches: `m.py` has the same block in `a()`, `b()` and `c()`, and a plain `diff -u` fixes `b()`:

```console
$ mkdir patch && printf 'def %s():\n    x = load()\n    if x is None:\n        return 0\n    y = x + 1\n    z = y * 2\n    w = z - 1\n    return w\n\n' a b c > patch/m.py
$ sed '14s/x + 1/x + 2/' patch/m.py > patch/m.new && diff -u --label a/m.py --label b/m.py patch/m.py patch/m.new > patch/fix-b.patch; cat patch/fix-b.patch
--- a/m.py
+++ b/m.py
@@ -11,7 +11,7 @@
     x = load()
     if x is None:
         return 0
-    y = x + 1
+    y = x + 2
     z = y * 2
     w = z - 1
     return w
```

Before it is applied, eight imports are added at the top of the file. `git apply` exits 0 and changes `a()`:

```console
$ cp patch/m.py patch/m.orig && { printf 'import mod%s\n' 1 2 3 4 5 6 7 8; echo; cat patch/m.orig; } > patch/m.py && cp patch/m.py patch/m.drifted
$ cd patch && git apply fix-b.patch && grep -n 'def \|x + 2' m.py
10:def a():
14:    y = x + 2
19:def b():
28:def c():
```

`patch_apply` on the same file writes nothing and lists the candidates:

```console
$ cp patch/m.drifted patch/m.py && python3 -c 'import json; print(json.dumps({"root": "patch", "patch": open("patch/fix-b.patch").read()}))' > patch/args.json
$ devfacts call --summary patch_apply - < patch/args.json
Refused, nothing was written: m.py hunk 1 matches 3 places (lines 11, 20, 29); git apply would silently use line 11.
$ devfacts call patch_apply - < patch/args.json | python3 -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["files"][0]["hunks"][0], indent=2))'
{
  "index": 1,
  "header": "@@ -11,7 +11,7 @@",
  "patch_line": 3,
  "status": "ambiguous",
  "candidates": [
    11,
    20,
    29
  ],
  "git_would_pick": 11,
  "hint": "The context of this hunk occurs 3 times in m.py (lines 11, 20, 29); git apply would have silently used line 11. Add unchanged lines from around the intended spot until the context occurs once, or call diff_unique with path and the intended new content."
}
$ cmp patch/m.py patch/m.drifted && echo unchanged
unchanged
```

`diff_unique` makes the patch from the original and the intended new text; it widens the context only as far as `def b():`, and that patch lands in `b()`:

```console
$ python3 -c 'import json; print(json.dumps({"old_content": open("patch/m.orig").read(), "new_content": open("patch/m.new").read(), "label": "m.py"}))' | devfacts call diff_unique - | python3 -c 'import json, sys; print(json.load(sys.stdin)["diff"], end="")' > patch/fix-b-unique.patch; cat patch/fix-b-unique.patch
--- a/m.py
+++ b/m.py
@@ -10,10 +10,10 @@
 def b():
     x = load()
     if x is None:
         return 0
-    y = x + 1
+    y = x + 2
     z = y * 2
     w = z - 1
     return w
 
 def c():
$ python3 -c 'import json; print(json.dumps({"root": "patch", "patch": open("patch/fix-b-unique.patch").read()}))' | devfacts call --summary patch_apply -
Applied 1 hunk to 1 file (m.py line 19); every hunk matched exactly one place.
$ grep -n 'def \|x + 2' patch/m.py
10:def a():
19:def b():
23:    y = x + 2
28:def c():
```

## Command line

```console
$ devfacts tools
gitignore_check           Is this path ignored by git, and why
gitignore_whatif          Preview what a .gitignore edit changes
codeowners_lookup         Who owns this path under CODEOWNERS
editorconfig_resolve      Effective EditorConfig settings for a file
patch_apply               Apply a patch only where it matches exactly one place
diff_unique               Make a diff whose hunks match exactly one place
robots_check              May this crawler fetch this URL under robots.txt
cron_schedule             When a cron line really runs, per scheduler
semver_check              Which versions an npm range accepts
license_check             Is this license expression valid and approved
k8s_quantity              What Kubernetes stores for a quantity
test_matrix               Pairwise / t-wise test table (generate or check)
lockfile_diff             What a lockfile change adds, upgrades and hides
cors_check                Why a cross-origin fetch() is blocked by CORS, and the fix
csp_check                 Whether a Content-Security-Policy lets the page load or run something, and the fix
http_cache_check          Is this response cached, for how long, and when is it revalidated
date_format               What a date format pattern prints, and its traps
url_resolve               What a relative URL resolves to in browsers, RFC 3986, Python and Go
text_measure              How long a text is in each unit, and whether it fits a limit
python_requirement_check  What a Python dependency line or version specifier means to pip
wheel_compat              Does this Python wheel install here with pip, and why not
gitconfig_explain         Where a git setting comes from, and what git does with it
compose_config            What docker compose config resolves this project to
glob_match                Does this glob pattern list match these paths, per tool
```

- `devfacts mcp`: serve MCP over stdin/stdout, one JSON-RPC message per line (protocol layer: [mcpserve](../mcpserve), the 2026-07-28 stateless protocol and the `initialize` handshake of 2024-11-05 to 2025-11-25).
- `devfacts tools [--json]`: the tools, or their full definitions as `tools/list` returns them.
- `devfacts call [--summary] <tool> [JSON|-]`: call one tool; prints the structured result as one JSON line. Exit status 0, 1 when the tool reports an error (printed as `{"error": ...}`), 2 for a usage error.

## How it is verified

`make verify` (from the repository root: `make verify.devfacts`) runs, with the git installed on the machine as the oracle:

- **gitignore_check against git**: 60 random working trees (nested `.gitignore` files, `.git/info/exclude`, tracked files, names such as `#h`, `!b`, `d e`): for 1,342 files, directories and missing paths the deciding rule equals `git check-ignore -v -n --no-index`, and the tracked state equals `git ls-files`.
- **gitignore_whatif against git**: 200 random edits (append or replace; root, nested and new `.gitignore`, `.git/info/exclude`): the predicted changes equal the difference of `git ls-files -o -i --exclude-standard` before and after the edit is written to a copy, and the tracked files whose verdict changes equal `git check-ignore --no-index` before and after.
- **Recorded engine cases through the tools**: ignorespec's 2,629 conformance cases (answers recorded from git 2.56.1, and 2.43.0 for `legacy/`) laid out on disk, 48,125 paths; ecfg's 1,092 EditorConfig Python core cases (the 5 whose recorded answer depends on the names of the directories above the case are left out) written to disk and found by walking up from the target; codeowners' 5,352 recorded cases (hmarr/codeowners for GitHub, codeowners-utils for the gitignore reading) in 461 files.
- **robots_check against the real readers**: every file and query of robotsguard's oracle corpus (4,101 files, 27,576 queries, answers recorded from google/robotstxt at its pinned commit and from CPython 3.12.13, 3.13.13, 3.13.18, 3.14.4 and 3.14.6) goes through the tool, half of the files as text and the rest (every non-UTF-8 one among them) read from disk; each reader's verdict, Google's deciding line and named-group flag, and Python's errors, `crawl_delay()` and `request_rate()` equal the record. Then 400 fresh random files and 4,800 queries go through the tool and through the `urllib.robotparser` of the `python3` on PATH, on the dialect that stands for that release.
- **cron_schedule against the schedulers**: cronspec's 11,052 runs recorded from cronie (3,824), robfig/cron v3.0.1 as Kubernetes CronJob uses it (3,824) and Quartz 2.5.2 (3,404), with DST changes in New York, Berlin, Sydney, Santiago and Lord Howe, replayed through the tool. The 12 Quartz cases that hit its `W` defect (cronspec FINDINGS F5) are answered correctly and must carry a `quartz-w` warning. GitHub Actions and AWS readings follow their documentation.
- **semver_check against node-semver 7.8.6**: 9,274 satisfies cases (7,577 ranges), 3,088 desugared ranges and 2,983 maxSatisfying pools recorded from node-semver.
- **license_check against npm**: 11,471 expressions (validity and tree) recorded from spdx-expression-parse 5.0.0 and 8,047 policy cases from spdx-satisfies 6.0.1, including where spdx-satisfies throws (it parses with spdx-expression-parse 3.0.1, so lower-case `or` and `LicenseRef-x WITH y` throw there): the tool then gives no verdict and says why.
- **k8s_quantity against apimachinery v0.37.3**: 40,713 strings (accepted or not, `String()`, `Value()`, `MilliValue()`, exact value) and 7,183 `Cmp` pairs recorded from `k8s.io/apimachinery/pkg/api/resource`.
- **test_matrix against brute force and covarr**: on 147 random constrained models with random tables (some rows partial, some breaking a constraint), `check` equals a brute-force count that enumerates every valid row: required and missing combinations (the full list), excluded combinations, invalid and incomplete rows, the lower bound; `generate` with those rows keeps them and covers everything, or names the first row no valid row extends. Every generated table in the tests is recounted with covarr's `verify_space` outside the tool. `generate` equals `covarr gen` byte for byte on 10 models (the PICT user guide's disk model, covarr's documented model with aliases, a negative value, a sub-model and `LIKE`, uniform models, covarr's constrained benchmark models) and with seed rows; `check` equals `covarr check` on 17 tables; uniform tables for t = 2 to 4 pass `covarr verify` and covarr's independent Python `verify_ca.py` as certificates.
- **lockfile_diff against node-semver, npm, cargo, uv, Poetry, PDM, pip and go**: the 18 npm lockfile pairs of lockdiff's oracle (lockfiles written by npm 6, 8 and 12; 172 changes whose levels were computed with npm's own node-semver) go through the tool three ways, as two texts, as a commit against the working tree and as two commits, and give the same change lists; each of lockdiff's 33 tampered npm, yarn and pnpm lockfiles (under the name each package manager writes) and 21 tampered Cargo, uv, Poetry, PDM, requirements, go.mod and go.sum files, committed as a pull request on top of its base under its real file name, raises exactly its signals (all 11 kinds); the 7 honest Cargo, Python and Go upgrades are found by name and read the same through git and as texts; every report equals the engine's, counts, order and signals. The engine itself reads each format as its package manager does ([lockdiff](../lockdiff): 262 real npm lockfiles against `npm ls`, the other formats against `cargo metadata`, `uv export`, Poetry's `Locker`, PDM, pip's `parse_requirements` and `go mod edit -json` / `readGoSum`).
- **cors_check against Chromium**: corsguard's oracle corpus (3,441 `fetch()` calls with the servers' answers: request headers and bodies, preflight answers, final responses, redirect chains, the opaque `null` origin, Local Network Access, the preflight cache) was run through Chromium 158 by Playwright, recording every request the servers saw, the header values they received, the `fetch()` result with the header names JavaScript could read, and the console message. Every case goes through the tool as JSON arguments and must give the same requests (preflight or not, method, `Origin`, `Access-Control-Request-*`), the same sent header values, the same outcome and readable header names, and the console message byte for byte (1,283 readable, 2,136 blocked, 20 TypeError, 2 network errors). The tool's own advice is checked too: a server that sends exactly the headers it lists without responses makes all 3,062 valid cross-origin requests readable, and writing its `fixes` into the failing response, round after round, makes 2,098 of the 2,136 blocked cases readable (the other 38 are a plain-http public page reaching a private address, which no header fixes). corsguard's own gate re-runs the corpus and 20,000 fresh random cases in Chromium.
- **csp_check against Chromium**: cspguard's oracle corpus (6,750 pages with their header, report-only and `<meta>` policies, each doing one thing: source expressions against URLs for every fetch directive and its fallback, `'self'` across schemes and ports, inline code with nonces and hashes, external scripts with `integrity` and `'strict-dynamic'`, eval, WebAssembly and Trusted Types, several policies, parser quirks, `upgrade-insecure-requests`, redirects, workers, `base-uri`, `form-action`, `frame-ancestors`, and the steps of a request: `fetch()` and `sendBeacon()` checked before the upgrade, `XMLHttpRequest` and `EventSource` after it, report-only policies on the URL as written, `<object>` and `<embed>` documents in a nested frame, `<audio>` and `<video>` checked before and after the upgrade) was run in Chromium 158 by Playwright (`research/devfacts/csp/console.js`), recording every console message of a violation, the error the page's JavaScript got, whether the code ran and which URLs were requested. Every case goes through the tool as JSON arguments and must give the same console messages byte for byte (5,133 distinct ones, in Chromium's two wordings, with its fallback and wildcard notes and the URL trimming of frame messages), the same JavaScript error (328: `Fetch API cannot load`, the `EvalError`, the WebAssembly `CompileError`) and the same outcome where the page shows it (6,519 cases, 4,152 blocked). 42 more cases recorded the same way add frame messages with the note on `*` and `data:` URLs, and more `fetch()`, media, request API and `<object>` document cases. The fixes are checked twice: for every one of the 4,658 blocked or reported cases, the tool's fixes written back into the arguments leave no violation (and so does each of 308 alternatives), and the 4,652 fixed pages (all but the TrustedScript fixes, which the recorder cannot make) run in Chromium without one violation message; 4,451 of them visibly load or run.
- **http_cache_check against http-cache-semantics and Chromium**: all 6,036 scenarios of httpcache's oracle corpus (36 hand-written witnesses of the library's quirks and 6,000 generated exchanges: shared and private caches, `Date`, `Age`, transit delays, `Expires`, `Last-Modified`, every request and response directive, `Vary`, `Authorization`, `Set-Cookie`, unsafe methods, 2,077 with the origin's answer to the revalidation) go through the tool as a client writes them (`request`, `response`, `cache`, `received_at`, `response_delay_seconds`, `response_age_seconds`, `next_request`, `validation_response`), and its `http_cache_semantics` answers equal what npm http-cache-semantics 4.3.0 itself returned for every one: `storable()`, `maxAge()`, `age()`, `stale()`, `timeToLive()`, `evaluateRequest()` with its `If-None-Match` / `If-Modified-Since` on 3,561 repeat requests, and `revalidatedPolicy()` on 1,326 revalidations. Its RFC 9111 answers and findings are the engine's for the same exchange, and 3,144 of the 3,188 exchanges where the library departs from the RFC name the library behaviours that cause it. httpcache's 59 exchanges replayed in Chromium 158's HTTP cache go through the tool as a private cache: the 43 where Chromium follows RFC 9111 come out as Chromium answered (served or not, the validators it sent, a `no-cache="field"` withheld), and each of the 16 where it departs carries a `chromium` note, while the 43 carry none. Every timeline is re-evaluated by the engine: for each of the 4,161 stored responses at every second up to 400 s, around each change and at 60 random later moments (1,942,581 moments), the outcome is the timeline's.
- **date_format against the libraries**: datefmt's recorded runs of java.time (Java 21), SimpleDateFormat, ICU4J 78.3, date-fns 4.4.0, glibc 2.39, CPython 3.13, Ruby 3.3 and PHP 8.3 (1,186 patterns at 28 trap instants, 32 everyday patterns at 1,552 instants in 52 zones) replayed through the tool as a client calls it, the instants as RFC 3339 text and the zones loaded by name: all 267,932 outputs equal the libraries, 66,943 as the library asked for and 200,989 as `other_dialects` of the same call, and every rejection agrees. `make verify-full` records the eight libraries again on 500 fresh patterns (corpus patterns joined two or three at a time) at 60 fresh instants (New Year weeks from 1584 to 9998, DST transitions, random times, random zones and locales) plus the everyday patterns at 150 fresh instants, and replays that too: on 23 seeds (about 92,000 outputs each), every output equals the library except zone names that the tool flags itself (`zone-history`, `zone-name-fold`, see Limits).
- **url_resolve against CPython and Go**: all 10,480 (base, reference) pairs of uriref's join corpus (hand-picked bases and references, the RFC 3986 §5.4 table and random pairs built from trap pieces) go through the tool grouped by base; the python answers equal CPython 3.13.18 `urllib.parse.urljoin` and the go answers go1.24.13 `url.Parse` + `ResolveReference` + `String()` on every pair, errors included. The whatwg answers come from urlguard (all 979 WPT `urltestdata` entries) and the rfc3986 answers from `uriref::resolve` (the RFC 3986 §5.4 table). Every cause the tool gives is checked against the readers' own answers on every pair it is given for, often by resolving the input again with the cause undone (the reference with `\` turned into `/` must give the browser the same URL), there and on 60,000 random pairs; 8,371 of the 8,385 disagreeing corpus pairs carry a named cause, an error message or an equivalence. The uriref models are also compared with the real CPython and Go on fresh random pairs in uriref's `make verify-full`.
- **text_measure against the real programs**: textmeasure's recorded oracles go through the tool as JSON arguments. Grapheme clusters: the 15,000 strings recorded from Node 22 `Intl.Segmenter` (ICU 78.3) give the same cluster count, and 1,198 cuts halfway land exactly on ICU's cluster boundaries. X: the 24 version-3 weighted-length cases of twitter-text's conformance suite and `parseTweet` of twitter-text 3.1.0 on 8,000 strings give the same weighted length, and `fits` equals `valid`; every cut post measured again fits. SMS: Twilio's sms-segments-calculator 1.3.1 on the same 8,000 strings gives the same encoding, units and number of messages. CP949 bytes equal CPython 3.13's `cp949` codec on all 8,000 (and refuse exactly where it fails), `euc_kr` refuses exactly the texts strict KS X 1001 cannot hold (CPython writes those syllables as 8-byte make-up sequences, textmeasure FINDINGS 6), and `form_bytes` equals what Chromium submitted from an EUC-KR page for 400 of them. Database columns: all 6,592 inserts recorded from MySQL 8.4.13, PostgreSQL 17.12, SQL Server 2022 CU28 and Oracle 26ai (824 texts in 8 column types) give the same result through the tool: stored, stored without trailing blanks (and the length kept), `NULL`, or a failure whose server error code is in the tool's `error`, too long or refused as the server said. Every cut is checked too: on texts with emoji, combining marks, conjuncts, flags, Hangul, NUL and trailing blanks, for every target and limits 0 to 21, the cut is a cluster boundary, the kept text measured again fits, and one more cluster does not (for the units whose lengths add up).
- **python_requirement_check against Python packaging 26.3** (the version pip 26.3 vendors): verdiff's PEP 508 corpus goes through the tool as JSON arguments. 7,977 strings (hand-picked traps, 4,836 real `Requires-Dist` lines of the 2,000 most-downloaded PyPI projects, random and mutated requirements) give the same verdict as `Requirement()`, and for the 5,414 valid ones the same name, extras, URL, `str(specifier)` and `str(marker)`; 3,441 markers in 16 environments (CPython, PyPy and GraalPy on Linux, macOS and Windows, Python 2.7 to 3.14, odd platform strings) give the same `Marker.evaluate()` result or the same error, with the extras pip passes, in all 55,056 calls; and 3,609 specifier sets with candidate versions give the same `SpecifierSet.filter()` under all three pre-release policies (10,827 calls). The engine itself also passed 160,000 fresh random and mutated strings against packaging while it was written (`VERDIFF_PEP508_FUZZ`).
- **wheel_compat against packaging 26.3 and pip 26.3**: wheeltags' recorded corpus goes through the tool as JSON arguments: 5,483 wheel file names (4,437 valid, real PyPI names and broken ones) parse as `packaging.utils.parse_wheel_filename` does (name, version, build tag, tags, and the kind of error); 2,336 real PyPI tag strings in each of 34 environments (CPython, PyPy and free-threaded builds on glibc and musl Linux, macOS, Windows, iOS and Android machines, and `pip --platform` option sets) get the same verdict and the same rank as pip's tag priority, 79,424 verdicts, every refusal with a reason; and in all 38 recorded `pip install --dry-run --only-binary=:all:` scenarios the tool picks the wheel pip picked. The engine's own gate ([wheeltags](../wheeltags)) checks the tag lists themselves (525 machines, 322 `--platform` option sets) against packaging and pip.
- **compose_config against docker compose**: composespec's recorded corpus (4,627 cases from research/composespec/gen.py: every interpolation form, `.env` and `env_file` precedence, every service field in valid and invalid forms, scalars, multi-file merge with `!reset`/`!override`, `extends`, profiles, schema errors, project naming and top-level resources; answers recorded from docker compose v5.8.1's own `config` command) is written to disk case by case and asked through the tool with the same `-f`, `--env-file`, `--profile`, `-p`, `--project-directory` and shell environment. On every case the tool says exactly what the engine says for the same files from memory (YAML text or error message, and the warnings), so reading through the root adds and loses nothing; and the tool gives docker compose's answer, YAML byte for byte or the same error and warnings, on all 4,596 cases the engine supports that can be asked inside a root (the 24 others hold a raw U+2028/U+2029, which the engine reports as unsupported; 7 more set `--project-directory` above the case directory). Each `merge` description is checked against the engine by merging a base and an override that both set the key.
- **glob_match against the real programs**: globdiff's recorded corpora go through the tool as JSON arguments, one call per pattern: 889,610 answers recorded from minimatch 9.0.9/10.2.6/11.0.12, picomatch 4.0.7/4.0.3/2.3.2, bash 5.3, git 2.56.1, EditorConfig core-py 0.17.1, CPython 3.11/3.12/3.13 (`fnmatch`, `PurePath.match`, `full_match`, `glob`), Go `path.Match`/`filepath.Match` and BuildKit's `.dockerignore` walk (random patterns, the libraries' own test files, globdiff's findings), and 34,788 answers of the Go-regexp model of GitHub's filter matcher; every answer is the recorded one (3,370 EditorConfig answers globdiff declines and 4,255 on which core-py raises are counted apart). On github.com itself: all 413 workflows GitHub loaded or refused and all 8,195 recorded pushes and refs (did the workflow run?) through `github_filter`, and 62 CODEOWNERS lines through GitHub's syntax check. Files read from disk: 80 random `.gitignore` files (comments, blank lines, `!`, anchors, escapes, trailing spaces) give, for 1,538 files and directories, the verdict and the deciding line of `git check-ignore -v -n --no-index`; 800 random multi-line `.dockerignore` files (research/devfacts/glob/gen_dockerignore.py) give, for 12,883 paths, what BuildKit's moby/patternmatcher + fsutil walk leaves out of the build context (a directory the tool leaves out is sent only to hold a file re-included below it, 10 times).
- **patch_apply against patchguard and git**: patchguard's drift benchmark (2,300 drifted files with repeated blocks x 3 patch kinds) through the tool, writing to disk: 6,900 verdicts, hunk lines and refusal details equal the engine's, every applied file equals the recorded `git apply` 2.43 output, and the tallies equal patchguard's `bench/BENCH.md`. Live: 2,850 runs give the same per-hunk verdict as `patchguard apply --check --json`, the 1,383 the tool applied give the same bytes as `git apply`, 950 `diff_unique` outputs equal `patchguard diff`, and a `git diff -M -C` patch (modify, create, delete, rename of an executable, copy, mode change) leaves the same tree, modes included, as `git apply`. All or nothing across files, `..`, absolute paths, `.git` and symbolic links refused, 3,000 mutated patches without an internal error, a write outside the root or a partial write.
- **Live, beyond the recordings** (`make verify-full`, needs node, npm and Go): random ranges, versions, SPDX expressions and policies sent to `devfacts mcp` over stdio and compared with the real semver 7.8.6, spdx-expression-parse 5.0.0 and spdx-satisfies 6.0.1 (13,000 ranges and 13,000 expressions with policies over six seeds while building this, all equal), and fresh quantities and pairs labelled by the pinned apimachinery oracle (60,000 strings and 8,467 `Cmp` pairs over three seeds, all equal).
- **gitconfig_explain against git**: 120 random homes and repositories (global and XDG config, the repository's config, `include.path` and `includeIf` with `gitdir:`, `gitdir/i:`, `onbranch:`, `hasconfig:remote.*.url:` and misspelt conditions, relative, `~/` and missing includes, nested includes): for every key git lists, the tool's values with their files, scopes and order equal `git config --list --show-origin --show-scope`, the value equals `git config --get`, and every include is read exactly when git lists the settings of its file (about 2,000 values and 400 includes); 60 sets of `insteadOf` / `pushInsteadOf` rules and remotes give the URLs of `git ls-remote --get-url` and `git remote get-url [--push] --all`; 60 sets of `credential.*` sections give, for five URLs each, the helper commands `git credential fill` runs, in order; 150 aliases give git's verdict, message and exit status when run; 80 identity settings give `git var GIT_AUTHOR_IDENT` / `GIT_COMMITTER_IDENT`, or git's death. The engine underneath ([gitconfig](../gitconfig)) is checked against git 2.43 and 2.52.0 on its own corpora (225,660 parser cases, 34,061 include trees, 20,000 `insteadOf` cases, 4,176 credential configs, alias and identity probes), and the include record the tool reports agrees with the files the load read on all 34,061 trees.
- **Contract**: every structured result in every test matches the tool's `outputSchema`; every schema stays inside the subset `mcpserve::schema::validate` checks; arguments outside the schema are tool errors; `..`, outside absolute paths and escaping symbolic links are refused by every tool; `gitignore_whatif` writes nothing; `lockfile_diff` leaves every file of the work tree and `.git` as it was (git runs with `GIT_OPTIONAL_LOCKS=0` and no fsmonitor hook) and refuses revisions that start with `-`; the binary answers `initialize`, `tools/list` and `tools/call` over stdio; every console example in this README reproduces.

## Limits


- `gitignore_whatif` stops after 200,000 directory entries (`complete: false`); directories excluded before and after the edit are not entered, since nothing inside them can change.
- At most 1,000 paths per call; files over 4 MiB are not read (CODEOWNERS: 3 MB, GitHub's own limit).
- git's `includeIf` config sections are not evaluated when looking for `core.excludesFile` and `core.ignoreCase`.
- `codeowners_lookup` checks owner syntax, not whether an owner exists or has write access (that needs the GitHub API).
- `patch_apply` takes patches up to 4 MiB and files up to 16 MiB, applies text hunks only (binary patches are refused), never follows a symbolic link, and does not touch anything under `.git`. A refused patch is a normal result (`ok: false`), so the model reads the candidates; a malformed one is a tool error that says what to send instead.
- The EditorConfig search continues above the root up to a `root = true` file, as editors do; files read there are marked `outside_root`.
- `robots_check` reads robots.txt from the project or from the text given; it does not fetch a live site, and it does not model what Googlebot does around the file (HTTP status codes, redirects, caching). Googlebot's 500 KiB read limit is applied (`googlebot_size_limit: false` turns it off). URLs are compared as given: pass them percent-encoded, as crawlers request them (the tool notes URLs that are not). At most 1,000 URL × crawler pairs per call.
- `cron_schedule` lists at most 50 runs and compares the schedulers over the year after `from`; cronie's random `~` fields, `@reboot`, robfig's `@every` and Quartz's `0W` are refused with the reason rather than guessed. Without `timezone`, a `CRON_TZ=`/`TZ=` prefix or UTC is used; zone rules come from the system tzdata (or a POSIX TZ string).
- `semver_check` follows npm only (node-semver with default options, no `includePrerelease` or `loose`); Cargo, pip and Go ranges read differently and the tool says where.
- `license_check` uses the license list bundled with npm's packages (spdx-license-ids 3.0.24, spdx-exceptions 2.5.0); it does not read license files or decide compatibility between licenses.
- `k8s_quantity` takes at most 100 quantities per call.
- `url_resolve` resolves at most 500 references per call, each and the base at most 8,192 characters; it computes and fetches nothing. The WHATWG reading is the current URL Standard; shipping engines (a given Chrome, Safari or Node release) can lag it in rare corners. The Python reading is CPython 3.13 (3.12 and earlier differ in how `urlunsplit` writes an empty host); the Go reading is Go 1.24.
- `test_matrix` takes strengths 2 to 4 (sub-models `{A, B} @ n` for more on some parameters) and models of at most 20,000,000 required combinations. The search stops at its move budget (default 1,000,000, `budget.moves`) or after 10 s (`budget.seconds`, at most 60); a table the clock stopped is still recounted but may differ between runs (`search.deterministic: false`). Tables are small, not proven minimal: `lower_bound` is the proven floor. Parameter and value names from `parameters` may not contain `,`, `|`, `:` (names) or tabs, since PICT models cannot express them.
- `lockfile_diff` reads the formats its engine reads: npm `package-lock.json` (lockfileVersion 1 to 4), `npm-shrinkwrap.json`, `node_modules/.package-lock.json`, `Cargo.lock`, `uv.lock`, `poetry.lock`, `pdm.lock`, `requirements*.txt` / `constraints*.txt`, `go.mod`, `go.sum`, `go.work.sum`, `yarn.lock` (v1 and Berry) and `pnpm-lock.yaml` today; formats lockdiff learns later are read with no change here. Another lockfile that changed (`bun.lock`, `Gemfile.lock`, ...) is named in the notes, not read. A Go update changes `go.mod` and `go.sum` together: the tool names both and takes one per call. It reads git's object database and never fetches: fetch the base first. Finding the changed lockfile uses `git diff`, which does not see an untracked new lockfile (give `path`). One lockfile per call, at most 32 MiB; at most 20 signals per kind are listed (the rest are counted).
- `cors_check` follows Chromium (Chrome, Edge); Firefox and Safari differ in the places its notes name (`Access-Control-Allow-Headers: *` and `Authorization`, client-hint headers, `Max-Age` caps), which it does not model. It covers `fetch()` from a document: not `XMLHttpRequest`, `<img crossorigin>`, service workers or `mode: 'no-cors'`. It says when cookies are sent, not whether a given cookie is (SameSite, third-party cookie settings). It checks one request with an empty preflight cache, and does not fetch anything: the `curl` commands in `network` get the live answers. Header arguments take at most 200 lines (64 KiB as text), redirect chains at most 25 URLs.
- `csp_check` follows Chromium 158 (Chrome, Edge); Firefox and Safari differ in places it does not model. It checks the loads as described, not a live page: it does not fetch the page, read its HTML or run its scripts. Trusted Types are checked for `eval` only (`require-trusted-types-for 'script'`), not for DOM sinks or `trusted-types` policy names. An `<object>` is an image or a document by `mime`, a `data:` URL's type or the file extension; a plugin type such as `application/pdf` is checked against `object-src` only, and a redirect inside an object's document against `frame-src` only. The console wording of `manifest`, `fencedframe` and `speculationrules` violations was not recorded, so their `console` is null (the decision is still given). A fix is the first change found per policy that the engine accepts; a source it adds allows every load of that type from that origin, not only this one. At most 100 loads, 50 policy strings of 64 KiB and 20 frame ancestors per call.
- `http_cache_check` answers RFC 9111 and the two implementations it was checked against; it does not model a particular CDN (Cloudflare, CloudFront, Fastly and the rest store more or less than the standard: the `http-caching` skill's reference lists how), nor service workers, `fetch()` cache modes or the browser's back/forward cache. The `chromium` notes cover the 16 departures recorded in Chromium 158, not a full model of its cache. It answers for one stored response and one repeat request (with an optional revalidation answer); it fetches nothing. Without `received_at` a response is taken as received at its `Date` (just fetched), or at the current time when it has none. Header arguments take at most 200 lines (64 KiB as text).
- `date_format`: zone names (`z`, `zzzz`, `v`, `vvvv`, `VVVV`) and Python/PHP `%s` were checked in named zones for 2024 to 2037. Before or after, in a zone whose rules changed (Mexico City kept daylight saving until 2022, Perth tried it in 1991-92 and 2006-09), the real library can print another name (`Central Daylight Time` where the tool says `Central Standard Time`), and the tool adds a low `zone-history` finding. Offsets and every other field are exact in any year from 1583 to 9999. ICU also prints generic names (`v`, `vvvv`) in a partial-location form (`AKT (Anchorage)`) during the first pass of an hour that repeats when the clocks go back; the tool shows the plain name there and adds a low `zone-name-fold` finding. At most 100 instants per call.
- `python_requirement_check` reads one requirement or specifier set per call (at most 4,096 characters) and at most 1,000 versions. It follows packaging 26.3 and pip 26.3; pip releases before 24.1 vendor packaging 21.3, which still accepted legacy versions and specifiers such as `<=2.0.*`, and older releases differ in some marker corners too. It reads one line, not a requirements file: `-r`, `-c`, `--hash`, `--index-url` and environment variables in `requirements.txt` belong to pip's file reader and are refused as not PEP 508. It does not look up PyPI: `versions` are the candidates you pass, and the pick is the highest one allowed, not pip's resolver, which also weighs the other requirements and the wheels that fit the platform. Three corners of packaging are not reproduced: `\N{NAME}` escapes in marker strings, lone surrogates, and non-ASCII letters that Python's case folding maps to ASCII inside `~=` versions; there the tool answers `valid: null` and says so instead of guessing.
- `wheel_compat` takes at most 1,000 wheels per call and judges file names, not file contents: it does not open a wheel, read its `Requires-Python` or `METADATA`, or look up PyPI. It follows pip 26.3; the machine is described by its newest platform tag (`manylinux_X_Y_ARCH` from `ldd --version`, `macosx_X_Y_ARCH` from the Python's architecture), not detected. pip's choice among wheels is made per project among the wheels given; the resolver's other constraints (dependencies, `Requires-Python`, yanked releases, an sdist next to them) are not modelled.
- `gitconfig_explain` reads the files git reads with the server's environment (`HOME`, `XDG_CONFIG_HOME`, `GIT_CONFIG_GLOBAL`, `GIT_CONFIG_SYSTEM`, `GIT_CONFIG_NOSYSTEM`, `GIT_COMMON_DIR`, `GIT_AUTHOR_*`, `GIT_COMMITTER_*`, `EMAIL`); settings given on git's command line (`git -c`, `GIT_CONFIG_PARAMETERS`, `GIT_CONFIG_COUNT`) are not seen. `gitdir:` conditions are matched against the root's physical path, as when git runs there with `$PWD` unset (a shell inside a symbolic link sets `$PWD`, and git also tries that path). It does not run credential helpers or check that they are installed, does not apply `safe.directory` ownership checks, and leaves a name or email git would guess from the account as `null`. At most 50 keys and 50 aliases per call; files over 4 MiB are not linted.
- `compose_config` reads files only inside the root: a compose file, `env_file`, `extends` file or `.env` outside it (or behind a symbolic link that leads out) is treated as missing and named in the notes, and discovery stops at the root instead of continuing to `/`. It never reads its own process environment: pass the shell variables docker compose would see as `env`. It does not run Docker, so it cannot tell what an image, a registry or the daemon would do (`build` is resolved, not built), and what the engine does not model is reported as `unsupported` rather than guessed: `include` entries, `jobs`, stdin (`-f -`), remote compose files. The line numbers in `set_in` point at the key in each file that sets it; a key that compose fills in itself (the `default` network, a normalized form) has none. Paths are Unix paths.
- `text_measure`: at most 100,000 code points of text and 24 targets per call. Terminal width is textmeasure's model (Python `wcwidth` 0.8.3 per code point, emoji sequences one 2-cell cluster), not what any one terminal draws. X follows twitter-text 3.1.0 (`configs.version3`; the limit is 280 unless given, longer posts for paid accounts are not modelled). SMS is GSM 03.38 / 3GPP segmentation as phone carriers send it; services that state limits of their own (Korean SMS/LMS byte limits, KakaoTalk) are refused with a hint rather than guessed. Columns are each database's default configuration (MySQL strict `sql_mode`, an AL32UTF8 Oracle with `MAX_STRING_SIZE = STANDARD`); MySQL's non-strict mode and an explicit `CAST` in PostgreSQL cut instead of failing and are not modelled, nor the declared-length maximum of each type (`VARCHAR(n)` up to 65,535 bytes per row in MySQL, `nvarchar(4000)`, ...).
- `glob_match`: at most 1,000 patterns (or pattern-file lines) and 1,000 paths per call, and 50,000 pattern × path pairs per dialect; paths are strings, nothing is listed from disk (only the pattern file is read). Some engines backtrack over the ways of splitting a path among the wildcards (EditorConfig, Python `pathlib` 3.13 and `full_match`, CODEOWNERS over `*` runs; git and Python `glob` over `**` components): a pattern whose estimated work is too large for the path is not run and answers `not_modelled` with the reason, and a call stops with an error after 20 seconds. `.prettierignore`, `.eslintignore` (node-ignore), `.npmignore` (npm-packlist), `.containerignore` and `tsconfig.json` are not modelled readers: the error names the nearest dialect to ask instead. A workflow file's YAML is not read; give the filter's patterns.
