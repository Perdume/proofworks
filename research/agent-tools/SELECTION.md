# AI 에이전트용 MCP 서버·skill 선정 (2026-12-09)

요청: "AI에게 도움될 MCP와 skill을 만들되, 이미 있는 skill 기능은 제외하고 더 좋은 기능이면 만든다."
이 문서는 조사·선정 결과와, 항목마다 별도 스레드가 바로 착수할 수 있는 자기완결 브리프다.
구현은 이 문서의 브리프 단위로 각자 스레드에서 한다.

## 1. 판단 기준

1. **AI가 추측으로 자주 틀리는 질문인가.** 답이 특정 프로그램(git, GitHub, npm, cron 데몬, Kubernetes
   API 서버)의 구체 규칙으로 정해지는데, 모델이 일반 상식으로 답해서 틀리는 경우를 노린다.
2. **이 저장소의 검증된 엔진이 정답을 줄 수 있는가.** 레퍼런스 구현과 대조된 엔진이 있으면 MCP 도구는
   "추측 대신 정답"이 되고, skill은 "읽을거리"가 아니라 "실행해서 확인하는 절차"가 된다.
3. **기존 MCP·skill이 이미 같은 수준으로 하는가.** 하면 뺀다. 하더라도 방언·DST·검증 같은 핵심이
   빠져 있으면 "더 좋은 기능"으로 만든다.
4. **무의존 단일 바이너리로 배포되는가.** Node·Python 런타임 없이 `cargo install` 하나로 끝나야 한다.

## 2. 기존 MCP 서버·skill 조사

| 영역 | 기존 것 | 확인한 한계 | 판단 |
|---|---|---|---|
| cron 다음 실행 | [cron-mcp-server](https://socket.dev/npm/package/cron-mcp-server), [cron-check](https://claudemarketplaces.com/mcp/ai.opencurrent/cron-check), [mcp-crontab-server](https://glama.ai/mcp/servers/jasona7/mcp-crontab-server), [devkit-mcp cron_explain](https://glama.ai/mcp/servers/lllNuggetslll/devkit-mcp/tools/cron_explain), [mcp-server-devutils cron_next](https://glama.ai/mcp/servers/ofershap/mcp-server-devutils/tools/cron_next) | 5필드 하나의 문법만 다룬다. Kubernetes·Quartz·GitHub Actions·EventBridge 방언 차이, 일/요일 OR·AND 규칙, 스케줄러별 DST 처리는 어느 것도 명시하지 않는다 | **더 좋게 만든다** (cronspec: 5개 방언, 방언별 DST 정책, 불일치 증거 날짜) |
| pairwise 테스트 생성 | [PictMCP](https://github.com/takeyaqa/pictmcp) (2026-03-22 보관·중단, Node 22 필요), [pairwise-test-generator](https://hackernoon.com/skills/pramoddutta-pairwise-test-generator), [pairwise-test-case-generator](https://tessl.io/registry/testland/pairwise-test-case-generator), [pairwise-test-coverage](https://skills.sh/apankov1/quality-engineering/pairwise-test-coverage), [pypict skill](https://www.skills.sh/smithery/ai/sickn33-pypict-skill) | 생성 결과의 전 쌍 커버리지를 검증하지 않는다(PictMCP 고지문: "완전한 커버리지를 보장하지 않음"). 기존 테스트 표의 빈틈 찾기·기존 표를 유지한 채 최소 행 추가는 없다. pypict는 pip 설치가 필요하다 | **더 좋게 만든다** (covarr: PICT 호환 모델, 인증서 재검, `check`로 기존 표의 빠진 조합, `--seeds`로 기존 표 확장) |
| EditorConfig | [editorconfig_mcp](https://archestra.ai/mcp-catalog/neilberkman__editorconfig_mcp) | 파일을 포맷할 뿐, 경로의 실효 속성(들여쓰기·줄끝·charset)을 알려 주지 않는다. AI가 처음부터 맞게 쓰려면 속성이 필요하다 | **다른 기능으로 만든다** (ecfg: 실효 속성 해석) |
| gitignore | [mcp-gitignore](https://glama.ai/mcp/servers/@hsiangjenli/mcp-gitignore/tree/4ad0467da5ef619f1ded34a4a8fcc63f84842693) (템플릿), [filesystem-mcp-ignore](https://lobehub.com/ja/mcp/a13-team-filesystem-mcp-ignore) (파일 목록 필터) | "왜 무시되나/왜 안 되나", 이미 추적 중인 파일 함정, 제외된 디렉터리 안의 `!` 무효, `.gitignore` 수정 전 영향 미리보기가 없다 | **만든다** (ignorespec: git과 같은 판정 + 이유 + 적용 안 되는 규칙) |
| npm 버전 범위 | [pipeworx mcp-semver](https://raw.githubusercontent.com/pipeworx-io/mcp-semver/HEAD/README.md) (도구 3개, 라이브러리 미공개), [bmobot parse_semver](https://glama.ai/mcp/servers/RockaRhymeLLC/bmobot-mcp/tools/parse_semver) | 프리릴리스 제외 규칙, `^0.x` 같은 범위의 실제 비교식 풀이(desugar)가 문서에 없다. node-semver와 일치 여부 불명 | **더 좋게 만든다** (semverreq: node-semver와 같은 판정 + 비교식 풀이) |
| 패치 적용 | [apply-patch skill](https://www.skillsdirectory.com/skills/tashfeenahmed-apply-patch), [agentscope apply-patch](https://tessl.io/registry/skills/github/agentscope-ai/agentscope-java/apply-patch), 에이전트 내장 fuzzy apply(예: [claudette fuzzy_apply](https://docs.rs/crate/claudette/0.8.7/source/src/tools/fuzzy_apply.rs)) | 가장 가까운 위치나 퍼지 매칭으로 적용한다. 같은 블록이 여러 번 나오면 엉뚱한 사본에 "성공"한다 (patchguard 실측: drift 벤치마크에서 `git apply` 7.9%, GNU patch 20.4%가 조용히 오적용) | **더 좋게 만든다** (patchguard: 유일 위치에서만 적용, 후보 줄 보고, 유일 문맥 diff 생성) |
| 범용 개발 유틸 | mcp-server-devutils(17개: base64, uuid, json, jwt, hash…) 등 다수 | 이미 충분하다 | **만들지 않는다** |
| 시간대 변환 | MCP 공식 레퍼런스 `time` 서버 | 이미 있다 | **만들지 않는다** |
| CODEOWNERS·SPDX·k8s 수량 | 찾은 MCP 없음 | 빈도가 낮아 skill까지는 과하다 | **MCP 도구만** 만든다 |
| Dockerfile·.env·TOML·CSV·JSON·gitconfig·HCL 검사, URL·쿠키 등 값 검사 | — | proofkit 스레드의 `check`/`scan`/`proofkit mcp` 범위 | **여기서 만들지 않는다** (proofkit 스레드와 합의) |

## 3. 선정 결과

### 3.1 MCP

- **mcpserve**: 외부 의존성 0 MCP stdio 서버 층(라이브러리). 2026-07-28 무상태 프로토콜과
  2025-11-25 이전의 `initialize` 핸드셰이크를 함께 지원한다. proofkit 3단계(`proofkit mcp`)와 devfacts가
  같이 쓴다(proofkit 스레드 동의, 2026-12-09).
- **devfacts**: "AI가 추측하던 개발 도구 동작을 정답으로" 알려 주는 MCP 서버(단일 바이너리).
  도구 11개를 4개 묶음으로 나눠 구현한다.

| 묶음 | 도구 | 엔진 | AI가 틀리는 예 |
|---|---|---|---|
| 저장소 규칙 | `gitignore_check`, `gitignore_whatif`, `codeowners_lookup`, `editorconfig_resolve` | ignorespec, codeowners, ecfg | 추적 중인 파일에 `.gitignore`가 듣는다고 답함, `build/` 아래 `!build/keep.txt`가 된다고 답함, CODEOWNERS 첫 일치가 이긴다고 답함 |
| 일정·버전 | `cron_schedule`, `semver_check`, `license_check`, `k8s_quantity` | cronspec, semverreq, spdx, k8squantity | `0 8 */3 * 1`이 Kubernetes에서도 AND라고 답함, 봄 DST 날 `30 2 * * *`가 k8s에서 돈다고 답함, `1.3.0-beta`가 `^1.2.0`을 만족한다고 답함 |
| 패치 | `patch_apply`, `diff_unique` | patchguard | 반복 블록에 hunk를 엉뚱한 곳에 적용 |
| 조합 테스트 | `test_matrix` | covarr | 손으로 만든 pairwise 표가 쌍을 빠뜨림 |

### 3.2 skill

skill은 설명문이 아니라 **실행해서 확인하는 절차**로 만든다. SKILL.md 안의 `console` 예시는 게이트가
실제 바이너리로 실행해 출력까지 바이트 단위로 대조한다. 엔진이나 CLI가 바뀌면 skill이 틀리기 전에
게이트가 먼저 깨진다. 기존 skill들과의 가장 큰 차이가 이것이다.

| skill | 트리거 상황 | 실행 근거 |
|---|---|---|
| `cron-schedules` | GitHub Actions `on.schedule`, Kubernetes CronJob, crontab, Quartz/Spring `@Scheduled`, EventBridge 일정 작성·검토·디버깅 | cronspec / devfacts `cron_schedule` |
| `gitignore-doctor` | "왜 무시돼/왜 안 돼/왜 계속 status에 떠", `.gitignore` 수정 | ignorespec / devfacts `gitignore_*` |
| `safe-patch` | 사용자·PR·메일·다른 AI가 준 diff 적용, 남에게 줄 패치 생성 | patchguard / devfacts `patch_apply` |
| `pairwise-tests` | 매개변수가 많은 함수·설정·브라우저 매트릭스의 테스트 설계, 기존 테스트 표의 빈틈 | covarr / devfacts `test_matrix` |
| `parser-mismatch-review` | URL 검증 후 요청, 멀티파트, JSON, 쿠키 등 두 파서가 같은 입력을 읽는 코드의 보안 리뷰 | proofkit `check` (proofkit 스레드 동의: skill은 이쪽 담당) |
| `version-ranges` | package.json·Cargo.toml·requirements의 버전 범위 작성·해석, "이 버전이 범위에 드나" | semverreq, proofkit `check version` / devfacts `semver_check` |

빼는 것: CODEOWNERS·SPDX·k8s 수량 skill(MCP 도구 설명으로 충분), 범용 코드 리뷰·TDD·디버깅 skill
(커뮤니티에 이미 많다), 비개발자용 제품(별도 스레드 "비개발자용 수요 있는 제품 만들기" 담당).

## 4. 공통 규약 (모든 스레드가 따른다)

### 4.1 mcpserve API (B1이 만들고 B2~B5가 이 모양에 맞춰 코딩)

```rust
pub use jcs::Json;                       // 워크스페이스 jcs 크레이트의 JSON 값(proofkit도 이 타입을 쓴다)

pub struct Server { /* name, version, title, instructions, tools, 레거시 세션 상태 */ }
impl Server {
    pub fn new(name: &str, version: &str) -> Server;
    pub fn title(self, title: &str) -> Server;
    pub fn instructions(self, text: &str) -> Server;
    pub fn tool(self, tool: Tool) -> Server;
    pub fn tools(&self) -> &[Tool];
    /// tools/call과 같은 경로(입력 스키마 검사 포함). CLI의 `call`이 쓴다.
    pub fn call(&self, name: &str, arguments: &Json) -> Result<ToolResult, CallError>;
    /// JSON-RPC 메시지 한 줄 → 응답 한 줄(알림이면 None).
    pub fn handle(&mut self, line: &str) -> Option<String>;
    /// 줄 단위 stdio 루프. EOF면 Ok(()).
    pub fn serve<R: std::io::BufRead, W: std::io::Write>(&mut self, input: R, output: W) -> std::io::Result<()>;
}

pub struct Tool {
    pub name: String,            // snake_case
    pub title: String,
    pub description: String,     // 언제 이 도구를 써야 하는지(무엇을 추측하는 대신)까지 쓴다
    pub input_schema: Json,      // JSON Schema, additionalProperties: false
    pub output_schema: Option<Json>,
    pub annotations: Annotations,
    pub handler: Box<dyn Fn(&Json) -> ToolResult + Send + Sync>,
}
impl Tool {
    /// 스키마는 JSON 텍스트로 받는다(잘못된 JSON이면 패닉: 단위 테스트가 잡는다).
    pub fn new(name: &str, title: &str, description: &str, input_schema: &str,
               handler: impl Fn(&Json) -> ToolResult + Send + Sync + 'static) -> Tool;
    pub fn output_schema(self, schema: &str) -> Tool;
    pub fn read_only(self) -> Tool;     // readOnlyHint
    pub fn destructive(self) -> Tool;   // destructiveHint
    pub fn idempotent(self) -> Tool;    // idempotentHint
}
#[derive(Clone, Copy, Default)]
pub struct Annotations { pub read_only: bool, pub destructive: bool, pub idempotent: bool, pub open_world: bool }

pub struct ToolResult { pub summary: String, pub structured: Option<Json>, pub is_error: bool }
impl ToolResult {
    pub fn ok(summary: impl Into<String>, structured: Json) -> ToolResult;
    pub fn error(message: impl Into<String>) -> ToolResult;   // isError: true, 모델이 고쳐서 재시도할 수 있게 구체적으로
}
pub enum CallError { UnknownTool(String) }

pub mod json   { /* parse, to_string(삽입 순서 유지), to_string_pretty, get, as_str, as_u64, as_bool, as_array, obj, arr, s, n, b */ }
pub mod schema { pub fn validate(schema: &Json, value: &Json) -> Result<(), String>; }
```

- `tools/call` 결과: `content`는 텍스트 블록 2개 — `summary`, 그리고 `structured`의 JSON 직렬화
  (구조화 출력을 못 읽는 클라이언트도 전부 보게). `structuredContent`에 `structured`, 도구 실패면 `isError: true`.
- 입력이 `inputSchema`에 맞지 않으면 프로토콜 오류가 아니라 도구 오류(`isError: true`)로 돌려준다
  (2025-11-25 규정, 모델이 스스로 고치게).
- `schema::validate`가 다루는 부분집합: `type`(단일·배열), `properties`, `required`,
  `additionalProperties`(bool), `items`, `enum`, `const`, `minimum`, `maximum`, `minItems`, `maxItems`,
  `minLength`, `maxLength`, `anyOf`, `oneOf`. 그 밖의 키워드는 무시하지 말고 `validate`가 오류를 내서
  스키마 작성자가 부분집합 안에 머물게 한다(`description`, `title`, `default`, `examples`는 허용).

### 4.2 devfacts 크레이트 배치

```
crates/devfacts/
  Cargo.toml          # [package.metadata.proofworks] bundle = true; mcpserve + 엔진 path 의존(version = "=0.1.0" 병기)
  src/main.rs         # CLI: devfacts mcp | devfacts tools | devfacts call <tool> [JSON|-] | --help | --version
  src/lib.rs          # pub fn server() -> mcpserve::Server (instructions + tools::all())
  src/tools/mod.rs    # pub fn all() -> Vec<Tool> { repo::tools() + schedule::tools() + patch::tools() + matrix::tools() }
  src/tools/repo.rs       # B2
  src/tools/schedule.rs   # B3
  src/tools/patch.rs      # B4
  src/tools/matrix.rs     # B5
  tests/              # 묶음별 오라클·스키마·프로토콜 테스트
  Makefile            # verify / verify-full
  README.md
```

- 묶음 스레드는 자기 모듈 파일, `mod.rs`의 한 줄, `Cargo.toml`의 엔진 의존, 자기 테스트만 고친다.
- 모든 도구: 결과에 `summary`(한 문장) 포함, `outputSchema` 필수, 테스트에서 모든 구조화 결과를
  `mcpserve::schema::validate`로 검사. 네트워크 없음.
- 파일 시스템 도구: `root` 인자(기본: 환경변수 `CLAUDE_PROJECT_DIR`, 없으면 현재 디렉터리). `root` 밖으로
  나가는 경로(`..`, 절대경로, 심볼릭 링크로 탈출)는 거부. 읽기 크기·디렉터리 순회 개수 상한을 둔다.
- CLI 규약은 GAPS.md §G5와 proofkit의 것(도움말 stdout·종료 0, 오류는 `devfacts: <메시지>` +
  `Try 'devfacts --help'.`, 종료 0/1/2)을 따른다. `devfacts call`은 구조화 결과를 JSON 한 줄로 출력하고
  도구 오류면 종료 1.

### 4.3 skill 형식과 게이트 (K1이 만들었고 K2~K6이 따른다)

**기준 문서는 [skills/README.md](../../skills/README.md)의 "Writing a skill here"다.** K1(PR 122)이 실제로
만든 규약이 이 절의 처음 안과 다르면 README가 이긴다. 요약:

- 위치: `skills/<name>/SKILL.md`, 긴 자료는 `skills/<name>/reference/*.md`(SKILL.md에서 링크),
  실행 예시용 파일은 `skills/<name>/fixtures/`, 평가 케이스는 `skills/<name>/evals/<case>/`.
- frontmatter: `name`(디렉터리 이름과 같음, kebab-case, 64자 이하, `claude`·`anthropic` 금지),
  `description`(1024자 이하, 3인칭, 무엇을 하는지와 **언제 쓰는지**를 사용자가 실제로 칠 단어로).
  Claude Code가 아는 키만 허용(오타 키는 조용히 무시되므로 게이트가 막는다). 본문은 500줄 이하.
- 도구 우선순위를 본문에 명시: (1) devfacts MCP 도구가 연결돼 있으면 그것, (2) 없으면 워크스페이스 CLI와
  그 `cargo install --git https://github.com/Perdume/proofworks <crate>` 줄(예시가 실행하는 바이너리마다
  게이트가 요구한다), (3) git 등 기본 도구와 그 한계.
- **실행 예시**: SKILL.md와 `reference/*.md`의 ` ```console ` 블록을 `scripts/skills-check.py`가 실행한다.
  `$ command` 줄 다음이 기대 출력(stdout과 stderr를 터미널처럼 합친 것, 줄 끝 공백 무시, `...` 한 줄은
  임의 개수 줄과 일치). 블록마다 `fixtures/`의 새 복사본에서, `target/release`를 PATH 앞에 두고, `TZ=UTC`,
  빈 `HOME`, 고정된 git 사용자·날짜로 실행하며, 한 블록 안의 명령은 디렉터리를 공유한다. 종료 코드는
  비교하지 않으므로 중요하면 `; echo "exit=$?"`를 붙인다. 시각에 따라 바뀌는 출력은 `--from` 같은
  고정 시각 옵션으로 결정적으로 만든다.
- 링크는 skill 디렉터리 안으로만. 저장소의 다른 파일은 GitHub URL로, 벤더 문서로만 확인되는 사실은
  그 문서 링크로.
- **evals**: 현실적인 요청마다 `evals/<case>/` 폴더 하나(3개 이상), `claude plugin eval`이 읽는 형식:
  `prompt.md`(설정 블록 뒤 사용자 프롬프트), `case.yaml`(`schema_version: "1.1"`, `name`,
  `expected_outcome`), `graders/NN-*.md`(확인 가능한 문장 하나씩; `type: llm` 또는 skill 발동 확인용
  `type: tool_used` + `tool: Skill`). 예전 skill-creator `evals/evals.json`도 허용. 모델이 필요해 CI는
  형식만 검사한다.
- 배포: 마켓플레이스는 저장소 루트 `.claude-plugin/marketplace.json`(이름 `proofworks`)이고, **플러그인
  루트는 저장소가 아니라 `skills/`**다(`source: "./skills"`, `skills/.claude-plugin/plugin.json`의
  `"skills": "./"`). 설치 시 100 MB 워크스페이스 대신 skill 약 200 KB만 복사된다. 사용자는
  `claude plugin marketplace add Perdume/proofworks` → `claude plugin install proofworks@proofworks`.
- **devfacts MCP 항목은 devfacts가 main에 병합된 뒤** `skills/.claude-plugin/plugin.json`의 `mcpServers`에
  `devfacts: {command: "devfacts", args: ["mcp"]}`로 추가한다(B2 스레드 몫). 그 전까지 skill은 CLI를 쓴다.
- 새 skill은 `skills/README.md` 표에 한 줄을 추가한다. 확인: `make skills`,
  `python3 scripts/skills-check.py --build <name>`, `claude plugin validate skills`.

## 5. 스레드 브리프

순서: B1·K1을 먼저 시작한다. B2는 B1과 동시에 시작해도 된다(4.1 API에 맞춰 코딩, B1 병합 후 연결).
B3~B5는 B2의 골격 PR이 main에 들어간 뒤, K2~K6은 K1의 게이트 PR이 들어간 뒤 시작하면 충돌이 없다
(그 전에 시작해도 자기 디렉터리만 쓰면 된다).

---

### B1. mcpserve: 무의존 MCP stdio 서버 층

- **목표**: proofkit과 devfacts가 같이 쓰는 MCP 서버 라이브러리 `crates/mcpserve`. 외부 의존성 0
  (워크스페이스 `jcs`만 path 의존, `bundle = true`), `#![forbid(unsafe_code)]`, std만, 스레드·비동기 없음.
- **API**: 4.1절 그대로. 바꿔야 하면 proofkit 스레드(제목 "proofkit 통합 CLI·MCP 제품 제작")와
  devfacts 스레드에 먼저 알린다.
- **프로토콜**(spec: https://modelcontextprotocol.io/specification/2026-07-28):
  - 전송: stdio, 줄 단위 JSON. stdout에는 MCP 메시지만, 로그는 stderr. `\r\n` 허용. UTF-8 아니면 파싱 오류.
  - 현대(2026-07-28): `server/discover` 필수 구현(`resultType`, `supportedVersions`, `capabilities.tools`,
    `_meta["io.modelcontextprotocol/serverInfo"]`, `instructions`, `ttlMs`, `cacheScope: "public"`).
    요청 `params._meta["io.modelcontextprotocol/protocolVersion"]`이 있으면 무상태로 처리하고 모든 결과에
    `resultType: "complete"`와 serverInfo `_meta`를 붙인다. `tools/list` 결과에 `ttlMs`, `cacheScope`.
    지원하지 않는 버전은 `-32022` + `data: {supported, requested}`. 도구 목록은 등록 순서로 결정적.
  - 레거시(2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05): `initialize`에 클라이언트 버전이 지원
    목록에 있으면 그대로, 아니면 `2025-11-25`로 답한다. `notifications/initialized`·`notifications/cancelled`
    무시, `ping`은 `{}`. `initialize` 없이 온 `tools/list`/`tools/call`도 처리한다(관대하게).
  - JSON-RPC 오류: 파싱 `-32700`(id null), 잘못된 요청 `-32600`, 없는 메서드 `-32601`, 없는 도구·잘못된
    params `-32602`, 핸들러 패닉 `-32603`(`catch_unwind`로 잡고 서버는 계속 돈다). 배치 배열은
    2025-03-26용으로 받아서 배열로 답한다.
- **테스트·게이트**(`make verify.mcpserve`, 60초 이내): 단위 테스트, 메모리 버퍼로 돌리는 대화 시나리오
  (현대 discover→list→call, 레거시 initialize→initialized→list→call, 잘못된 버전, 깨진 JSON, 알림,
  배치, 입력 스키마 위반→isError, 패닉 격리), `schema::validate`의 부분집합 표 테스트, 공식 schema
  예시 JSON(spec 페이지의 예시를 테스트 데이터로 옮김)과 결과 모양 비교, wasm32 빌드는 생략 가능(std 전용)이면
  Makefile 주석에 이유를 쓴다. 가능하면 컨테이너의 Node 22로 `@modelcontextprotocol/sdk` 클라이언트가
  설치되는지 보고, 되면 실제 SDK 클라이언트로 상호운용 테스트를 `verify-full`에 넣는다(안 되면 미검증으로 명시).
- **브랜치**: `claude/mcpserve-core`. PR이 검증을 통과하면 직접 병합하고 proofkit·devfacts 스레드에 알린다.
- **범위 밖**: HTTP 전송, resources·prompts, sampling·elicitation·roots(2026-07-28에서 폐지 예정).

---

### B2. devfacts 골격 + 저장소 규칙 도구

- **목표**: `crates/devfacts`(4.2절 배치)와 첫 묶음 `src/tools/repo.rs`. 서버 `instructions`에는
  "git/GitHub/npm/cron/Kubernetes가 X를 어떻게 처리하는지 답해야 할 때 추론하지 말고 이 도구를 부른다"는
  사용 지침과 도구 목록을 짧게 쓴다.
- **도구**:
  - `gitignore_check` {root?, paths[≤1000], ignore_case?}: 경로마다 `ignored`, `tracked`(인덱스에 있으면
    무시 규칙이 적용되지 않음), `decided_by`{source, line, pattern, negative}, `excluded_dir`,
    `unreachable`(일치하지만 git이 적용하지 않는 규칙), `fix`(예: `build/` → `build/*`, `git rm --cached`).
    `ignorespec why --json`과 같은 판정(엔진 `ignorespec::fs::Repo`, `Ignore::explain`, `index`).
  - `gitignore_whatif` {root?, edits: [{file, append?|replace?}], limit?}: 디스크를 바꾸지 않고, 제안한
    `.gitignore` 수정 전후로 작업 트리를 걸어 무시 여부가 바뀌는 파일 목록(새로 무시/새로 포함, 추적 중이라
    영향 없음)을 돌려준다.
  - `codeowners_lookup` {root?, codeowners_path?, codeowners_text?, paths[]}: 기본 탐색 순서는 GitHub와 같다
    (`.github/CODEOWNERS` → `CODEOWNERS` → `docs/CODEOWNERS`, 실제 GitHub 문서로 재확인). 경로마다 GitHub
    방언 소유자, 결정한 줄, gitignore 방언과 갈리면 그 차이(`divergence`), 파싱 오류 줄.
  - `editorconfig_resolve` {root?, paths[]}: 대상 파일 위로 `.editorconfig`를 `root = true`까지 모아 `ecfg::resolve`로
    실효 속성(map)과 읽은 파일 목록을 돌려준다.
- **검증**: 오라클 = 실제 `git check-ignore -v --no-index`/`git ls-files`(컨테이너의 git), ignorespec의
  `spec/cases/` 일부를 도구 경유로 재실행, editorconfig는 ecfg의 공식 테스트 사례 일부를 경로 워크 포함 형태로.
  `root` 탈출 거부 테스트. 모든 결과의 outputSchema 검증. 바이너리를 띄워 stdio로 discover/initialize/
  list/call 하는 종단 테스트 1개 이상.
- **CLI**: `devfacts mcp`, `devfacts tools`, `devfacts call <tool> [JSON|-]`, `--help`, `--version`.
- **README**: Claude Code(`claude mcp add devfacts -- devfacts mcp`)와 일반 MCP 클라이언트 JSON 설정 예시,
  도구별 "AI가 흔히 틀리는 예"와 실제 출력. 루트 README 크레이트 목록에 한 줄.
- **브랜치**: `claude/devfacts-repo`. B1이 아직 병합 전이면 4.1 API대로 코딩해 두고 B1 병합 후 연결한다.

---

### B3. devfacts 일정·버전 도구

- **목표**: `src/tools/schedule.rs`.
- **도구**:
  - `cron_schedule` {expression, dialect: cronie|k8s|quartz|github|aws (필수), timezone?(IANA 또는 POSIX TZ,
    기본 UTC), from?(RFC 3339, 기본 현재), count?(1~50, 기본 5), direction?: next|prev}:
    실행 시각(UTC·현지·오프셋), 필드 풀이(분·시·일·월·요일, 일/요일 규칙, DST 정책), 같은 식을 다른
    방언이 다르게 읽는 경고와 증거 날짜(`cronspec::lint_with`), 방언 특유 경고(GitHub 5분 하한, GitHub `timezone:` 키가 없으면 UTC 등).
    `cronspec next/explain/lint` CLI와 같은 판정.
  - `semver_check` {range, versions[]}: npm(node-semver) 기준 만족 여부, 범위 유효성, `max_satisfying`,
    범위를 비교식으로 푼 형태(node의 `new Range(r).range`와 같은 문자열, 예 `^0.2.3` → `>=0.2.3 <0.3.0-0`).
    semverreq에 `Version`의 `Ord`/`Display`와 `Range`의 desugar 출력이 없으면 semverreq에 공개 API로
    추가한다(작은 추가 PR, semverreq 테스트·게이트 통과).
  - `license_check` {expression, approved?[]}: npm `spdx-expression-parse`와 같은 유효성, 모르는 ID,
    `approved` 목록으로 만족하는지(`spdx::satisfies`). proofkit 스레드가 지적한 대로 `canonical()`은 S-식이니
    출력 이름을 `ast`로 하고 중위 정규형은 만들지 않는다(필요하면 spdx에 추가).
  - `k8s_quantity` {quantities[], compare?}: API 서버와 같은 수용 여부, 정규 문자열, 정확한 값·milli 값,
    정렬 순서(`k8sq show/cmp`와 같음).
- **검증**: cron은 cronspec의 기록 코퍼스 일부를 도구 경유로 재실행, semver는 컨테이너의 npm에 들어 있는
  node-semver 7.7.4(`/opt/node22/lib/node_modules/npm/node_modules/semver`)와 수천 건 대조(desugar 문자열 포함),
  SPDX는 같은 위치의 `spdx-expression-parse`와 대조, k8s는 k8squantity의 기록 코퍼스 일부.
- **브랜치**: `claude/devfacts-schedule`. B2 골격이 main에 들어간 뒤 시작.

---

### B4. devfacts 패치 도구

- **목표**: `src/tools/patch.rs`.
- **도구**:
  - `patch_apply` {root?, patch(unified diff 텍스트, ≤4 MiB), strip?(기본: `a/`·`b/` 접두사면 1), dry_run?(기본 false)}:
    모든 파일의 모든 hunk가 유일 위치에서 맞을 때만 전부 쓴다(원자적: 하나라도 거부면 아무것도 안 씀).
    파일별 상태, hunk별 적용 줄, 거부 사유(`Ambiguous`면 후보 시작 줄 전부와 `git apply`가 골랐을 줄,
    `NotFound`면 가장 가까운 부분 일치 정보), 다음 행동 제안(문맥 넓히기, `diff_unique`로 다시 만들기).
    annotations: destructive(파일을 덮어씀). `root` 탈출·심볼릭 링크 거부, 새 파일·삭제·이름 변경은
    patchguard `apply_file`이 지원하는 범위만.
  - `diff_unique` {root?, path, new_content} 또는 {old_content, new_content, label?}: hunk마다 원본에서
    유일한 위치에만 맞는 unified diff(`patchguard diff`와 같은 출력).
- **검증**: patchguard의 drift 벤치마크 일부를 도구 경유로 재실행해 `patchguard apply --json`과 같은 판정,
  도구가 수락한 경우 `git apply`로도 바이트 동일한 결과, 거부 시 디스크 무변경, 원자성(두 번째 파일에서 거부되면
  첫 파일도 안 바뀜).
- **브랜치**: `claude/devfacts-patch`. B2 골격 이후.

---

### B5. devfacts 조합 테스트 도구

- **목표**: `src/tools/matrix.rs`.
- **도구** `test_matrix` {model(PICT 텍스트) 또는 parameters{name: [values]} + constraints[](PICT 문법),
  strength?(2~4, 기본 2), existing_rows?[{param: value}], mode: generate|check, budget?}:
  - generate: covarr로 행 생성. `existing_rows`가 있으면 그 행을 모두 포함하고 최소한의 행만 추가(seeds).
  - check: `existing_rows`가 강도 t에서 덮지 못한 조합 목록(상위 N개와 총수), 제약 위반 행, 하한.
  - 결과에 `verified: true`와 재검 결과(필요 t-튜플 수, 덮은 수, 빠진 수 0)를 항상 넣는다.
  - 결정적: 고정 seed·이동 예산, 실행 시간 상한(기본 10초).
- **검증**: 모든 생성 결과를 `covarr::verify`로 재검, `covarr gen`/`covarr check` CLI와 같은 판정,
  covarr README의 모델 예시, 제약이 만족 불가능한 모델의 오류 메시지.
- **브랜치**: `claude/devfacts-matrix`. B2 골격 이후.

---

### K1. skill 기반 + 플러그인 마켓플레이스 + `cron-schedules`

- **목표**: 4.3절의 형식·게이트·배포를 만들고, 첫 skill `cron-schedules`로 게이트를 실제로 돌린다.
- **게이트**: `scripts/skills-check.py`(Python 표준 라이브러리만): frontmatter 규칙, 디렉터리=이름,
  링크된 파일 존재, console 블록 실행·대조, evals 형식(4.3절, 실제 규약은 skills/README.md). 루트 Makefile에 `make skills`
  (필요한 바이너리를 `cargo build --release -p ...`로 만든 뒤 실행), `.github/workflows/verify.yml`에 skills
  잡 추가. `skills/README.md`: 목록, 설치(플러그인·수동 복사 `~/.claude/skills/`), 기존 skill과의 차이.
- **`cron-schedules` 내용**:
  - 방언 판별: 파일 위치·문맥으로(`.github/workflows/*.yml` → github, `kind: CronJob` → k8s,
    `@Scheduled`/Quartz → quartz, EventBridge·`cron(...)` → aws, crontab → cronie). 모르면 사용자에게 묻지 말고
    후보 방언 모두로 돌려 차이를 보여 준다.
  - 절대 손으로 계산하지 않는다: 다음 실행 시각은 `cron_schedule`(또는 `cronspec next`), 검토는
    `cronspec lint`로 다른 방언 차이와 DST 증거를 확인한 뒤 사용자 시간대로 날짜를 보여 준다.
  - 함정(각각 console 예시로 증명): 일/요일 OR·AND 차이(`0 8 */3 * 1`), 봄 DST 날 고정 시각 작업
    (`30 2 * * *` America/New_York: cronie는 03:00에 실행, k8s는 그날 건너뜀), GitHub 5분 하한과 시간대(`on.schedule[].timezone`이 없으면 UTC),
    Quartz의 초 필드·`?`·요일 번호(1=일요일), EventBridge 6필드와 연도·`?`.
  - GitHub Actions·Kubernetes·EventBridge 문서에서만 확인되는 사실(예: 기본 브랜치에서만 실행, 지연,
    CronJob `timeZone` 필드)은 구현 시점에 공식 문서를 다시 확인하고 출처 링크를 단다.
- **브랜치**: `claude/skills-cron`. 바로 시작.

---

### K2. `gitignore-doctor`

- **트리거**: "왜 이 파일이 무시돼/안 돼", "`.gitignore`에 넣었는데 계속 git status에 나와", ".gitignore 고쳐 줘".
- **절차**: (1) 추적 여부부터(`git ls-files --error-unmatch`, 추적 중이면 무시 규칙 무관 → `git rm --cached`),
  (2) `ignorespec why`(또는 `gitignore_check`)로 결정한 파일·줄·패턴과 적용되지 않는 규칙 확인,
  (3) 수정은 `gitignore_whatif`(또는 `ignorespec ls -i` 전후 비교)로 영향받는 파일을 먼저 보여 준 뒤 적용,
  (4) 전역 excludes·`.git/info/exclude`·`core.ignoreCase`·하위 `.gitignore` 우선순위·git 2.52 전후 `**` 차이.
- **함정 예시**(fixtures로 실제 저장소를 만들어 console 블록으로): 제외된 디렉터리 안의 `!`, 가운데 `/`가
  있으면 루트 고정, 끝 공백, `**/` 의미, 이미 추적 중인 파일. `.dockerignore`·`.npmignore`는 문법이 다르다는
  경고(이 skill 범위 밖).
- **브랜치**: `claude/skills-gitignore`. K1 게이트 병합 후.

---

### K3. `safe-patch`

- **트리거**: 사용자·PR·메일·이슈·다른 AI가 준 `.diff`/`.patch`/unified diff 적용, "이 패치 적용해 줘",
  남에게 줄 패치 만들기.
- **절차**: `patch_apply` dry_run 또는 `patchguard apply --check --json` → 전부 유일하면 적용 →
  거부되면 후보 줄을 사용자에게 보여 주고, 패치를 만든 원본이 있으면 `patchguard reanchor`, 없으면 문맥을
  넓힌 hunk를 다시 만든다. `patch -F`(fuzz), `git apply --3way`를 기본으로 쓰지 않는다. 패치를 만들어 줄 때는
  `patchguard diff`(유일 문맥)로.
- **근거 수치**: patchguard README의 drift 벤치마크와 실제 저장소 300커밋 측정을 인용하고, 반복 블록
  fixture로 `git apply`는 엉뚱한 곳에 성공하고 patchguard는 거부하는 console 예시를 넣는다.
- **브랜치**: `claude/skills-safe-patch`. K1 게이트 병합 후.

---

### K4. `pairwise-tests`

- **트리거**: "조합이 너무 많아", "브라우저×OS×로케일 테스트", 설정 플래그 매트릭스, table-driven 테스트 설계,
  "기존 테스트가 어떤 조합을 놓쳤나".
- **절차**: 매개변수와 값 뽑기(동치 분할·경계값, 잘못된 값은 `~`), 제약을 PICT 문법으로, 강도 선택
  (기본 2, 상호작용이 위험한 부분만 `{A,B,C} @ 3` 하위 모델), `test_matrix`/`covarr gen`으로 생성,
  `covarr check`로 재검, 기존 테스트 표는 TSV로 바꿔 `covarr check`로 빈틈 확인 후 `--seeds`로 최소 행만 추가,
  행을 언어별 table-driven 테스트로 옮기는 예(Python pytest.mark.parametrize, Go 표, JS each).
- **기존 skill과의 차이를 본문 첫머리에**: 모든 쌍 재검, 제약·하위 모델, 기존 표 확장·빈틈 탐지, 설치 불필요(단일 바이너리).
- **브랜치**: `claude/skills-pairwise`. K1 게이트 병합 후.

---

### K5. `parser-mismatch-review`

- **트리거**: SSRF 방어·URL 허용목록, 리다이렉트 검증, 업로드(멀티파트)·파일명, JSON 서명·중복 키·큰 숫자,
  쿼리 파라미터 중복, 쿠키, Content-Type charset, tar 압축 해제, base64·hex 입력 검증 코드의 리뷰.
- **절차**: 같은 입력을 두 번 해석하는 지점(검증기 vs 실제 사용처)을 데이터 흐름에서 찾고, 의심 값과
  적대적 변형을 `proofkit check <kind> [--json]`에 넣어 판독기별 결과를 비교, 불일치가 있으면 재현 입력과
  함께 보고, 고치는 방향은 "같은 파서를 두 곳에서 쓰기" 또는 `proofkit canon`의 정규형으로 한 번 바꾸고 검증.
- **계약**: proofkit CLI 계약은 `crates/proofkit/README.md`(console 예시는 `tests/readme.rs`가 재현),
  `proofkit --help`, README의 `--json` 키 목록. 1.5단계 병합 후 check 15종(ip·domain·cookie·content-type·data-url 추가),
  2단계에서 `scan`·`http`가 생긴다. 새 명령이 생기면 proofkit 스레드가 알려 준다.
- **주의**: `/mnt/project-files/`의 비공개 결함 기록(`*-private*`, `PRIVATE-*`, `private-issues/`)은 공개
  저장소에 옮기지 않는다. 예시는 이미 공개된 FINDINGS.md의 것만 쓴다.
- **브랜치**: `claude/skills-parser-review`. K1 게이트 병합 후.

---

### K6. `version-ranges`

- **트리거**: package.json·Cargo.toml·pyproject/requirements·go.mod의 버전 범위 작성·해석, "이 버전이 이
  범위에 들어가나", 업그레이드 범위 결정.
- **핵심 함정**(각각 실행 근거로): npm `^0.2.3`은 `<0.3.0`, `^0.0.3`은 `<0.0.4`; npm은 프리릴리스를 같은
  `major.minor.patch`에만 허용(`1.3.0-beta`는 `^1.2.0` 불만족); npm `"1.0"`은 x-range(`1.0.x`)인데 Cargo의
  `"1.0"`은 caret(`^1.0`); PEP 440과 SemVer가 `1.2.3-post.1`을 반대로 정렬(proofkit 스레드 확인 사항);
  Go는 `v` 접두사 필수. npm은 `semver_check`/`semverreq`, 교차 생태계는 `proofkit check version`.
  Cargo·PEP 440 주장은 구현 시점에 공식 문서 또는 실제 도구(`cargo`, 컨테이너의 `packaging` 26.3)로 확인한다.
- **브랜치**: `claude/skills-version-ranges`. K1 게이트 병합 후.

## 6. 우선순위

1. B1 mcpserve, K1 skill 기반+cron — 다른 항목의 바탕.
2. B2 devfacts 골격+저장소 규칙, K3 safe-patch, K4 pairwise-tests — AI 작업에서 사고가 가장 잦은 곳.
3. B3·B4·B5, K2·K5·K6.
