# 비밀 키 가리개 (secretmask)

로그·설정 파일·스택트레이스를 AI, 이슈, 메신저에 붙이기 전에 API 키·토큰·비밀번호·개인 키를 가리고,
받은 답은 원래 값으로 되돌리는 도구입니다. 저장소 검사 도구(gitleaks, trufflehog)와 달리 **붙여 넣기 직전**에 쓰고,
접두어 정규식만 보는 붙여넣기 도구와 달리 **검증 숫자와 구조로 진짜 키와 문서 예시를 구별**합니다.
키를 인터넷으로 확인하지 않습니다. **안올림**(파일을 올리지 않는 사무 도구) 묶음의 하나입니다.

> **[secretmask.html 내려받기](https://github.com/Perdume/proofworks/raw/main/apps/secretmask/dist/secretmask.html)** (약 420 KB, 설치 없음, 인터넷 없이 동작)

> **엔진 상태**: 탐지 엔진 `secretscan`(R2-13)이 병합되기 전이라, 지금은 그 API 계약대로 만든 대역 엔진
> (`src/engine.rs`)이 들어 있습니다. 대역 엔진도 아래 형식을 실제로 찾고 GitHub·npm 검증 숫자, PEM 구조, JWT 머리를
> 확인하지만, 형식 목록·공식 출처·재현율 게이트는 `secretscan`의 몫입니다. 엔진이 병합되면 `src/engine.rs`만 그 위의
> 얇은 어댑터로 바뀌고 CLI·화면·게이트는 그대로입니다.

## 판정 세 가지

| 판정 | 뜻 | 기본 동작 |
|---|---|---|
| **진짜형** (`valid`) | 검증 숫자나 구조가 맞음 (GitHub `ghp_`의 CRC-32, npm, PEM 개인 키의 DER 길이, JWT 머리의 `alg`) | 가림, `--check` 실패 |
| **검증 불가** (`unverifiable`) | 형식은 맞지만 오프라인으로 더 확인할 방법이 없음 (Slack, Stripe, AWS, 비밀번호 값 …) | 가림, `--check` 실패 |
| **예시·변조** (`invalid`) | 검증 숫자·구조가 틀림, 문서 예시(`AKIAIOSFODNN7EXAMPLE`, `xxxx`, `<your-token>`), 줄인 키(`MIIE...`) | 표시만, `--check` 통과 |

예시를 가리지 않는 것은, 문서나 이슈에서 "이 형식의 키를 넣으세요"라는 설명까지 지워 글을 망가뜨리지 않으려는 것이고,
CI에서 문서 예시 때문에 실패하지 않게 하려는 것입니다. `--mask-invalid`(화면에서는 "예시·변조" 버튼)로 함께 가릴 수 있습니다.

## 명령줄

```sh
secretmask < app.log > safe.log                        # 일부만 가리기: ghp_********Ab12
secretmask --mode full app.log                         # [GITHUB_TOKEN]
secretmask --map map.json app.log > safe.log           # [GITHUB_TOKEN_1], 대응표 map.json (권한 600, 있으면 이어 씀)
secretmask --restore map.json reply.txt > restored.txt # AI 답의 [GITHUB_TOKEN_1]을 원래 키로
secretmask --pii app.log                               # 한국 개인정보(이름·전화·이메일·주민번호 …)도 함께 (kpii)
secretmask --json app.log                              # {"input","ok","findings":[...],"text": 가린 글,...}

secretmask --check src/ config/ .env                   # 보고서, 진짜형·검증 불가가 있으면 종료 코드 1
secretmask --check --fail-on valid .                   # 검증된 것만 실패
secretmask --check --json .                            # 비밀이 있는 파일마다 한 줄 {"input","ok","findings":[...]}
```

`--check` 보고서에는 키 자체를 쓰지 않습니다(`app.env:3:14: 진짜형 GitHub 토큰 ghp_********Ab12 (검증 숫자(CRC-32)가 맞아요)`).
폴더는 따라 들어가되 `.git`, `node_modules`, `target`과 이진 파일은 건너뜁니다.
종료 코드: 0 끝남(또는 찾은 것 없음), 1 `--check`에서 실패 기준에 걸림, 2 사용법·입출력 오류.

### 커밋 전 검사 (pre-commit)

`.git/hooks/pre-commit` (실행 권한 `chmod +x`):

```sh
#!/bin/sh
# 스테이지된 파일 중 비밀 키가 든 것이 있으면 커밋을 멈춘다
git diff --cached --name-only --diff-filter=ACMR -z | xargs -0 -r secretmask --check
```

[pre-commit](https://pre-commit.com) 프레임워크를 쓴다면 `.pre-commit-config.yaml`:

```yaml
repos:
  - repo: local
    hooks:
      - id: secretmask
        name: secretmask (비밀 키 검사)
        entry: secretmask --check
        language: system
        types: [text]
```

### GitHub Actions

```yaml
name: secrets
on: [push, pull_request]
jobs:
  secretmask:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - run: cargo install --locked --git https://github.com/Perdume/proofworks secretmask
      - run: git ls-files -z | xargs -0 secretmask --check
```

## 찾는 형식 (대역 엔진)

| 종류 (`kind`) | 형식 | 판정 | 공식 출처 |
|---|---|---|---|
| GitHub 토큰 (`github`) | `ghp_`/`gho_`/`ghu_`/`ghs_`/`ghr_` + 30자 + CRC-32 base62 6자 | 진짜형 / 예시·변조 | [GitHub 블로그: 새 토큰 형식](https://github.blog/engineering/behind-githubs-new-authentication-token-formats/) |
| GitHub 앱 설치 토큰 (`github`) | `ghs_<앱 번호>_<JWT>` (수백 자, 2026년 새 형식) | 검증 불가 | [GitHub Changelog](https://github.blog/changelog/) |
| GitHub 세분화 토큰 (`github-pat`) | `github_pat_` + 22자 `_` 59자 | 검증 불가 | [GitHub Docs: 토큰](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens) |
| npm 토큰 (`npm`) | `npm_` + 36자 (검증 숫자가 맞으면 진짜형) | 진짜형 / 검증 불가 | [npm Docs: 접근 토큰](https://docs.npmjs.com/about-access-tokens) |
| PyPI 토큰 (`pypi`) | `pypi-AgEIcHlwaS5vcmc…` (pypi.org 매크로) | 검증 불가 | [PyPI: API 토큰](https://pypi.org/help/#apitoken) |
| Slack (`slack`) | `xox[abpors]-…` | 검증 불가 | [Slack: 토큰 종류](https://api.slack.com/authentication/token-types) |
| Stripe (`stripe`) | `sk_live_`, `rk_live_` | 검증 불가 | [Stripe: API 키](https://docs.stripe.com/keys) |
| OpenAI (`openai`) | `sk-proj-…`, `sk-…` | 검증 불가 | [OpenAI: API 키](https://platform.openai.com/docs/api-reference/authentication) |
| Anthropic (`anthropic`) | `sk-ant-…` | 검증 불가 | [Anthropic: API 키](https://docs.anthropic.com/en/api/getting-started) |
| Google API 키 (`google`) | `AIza` + 35자 | 검증 불가 | [Google Cloud: API 키](https://cloud.google.com/docs/authentication/api-keys) |
| AWS 액세스 키 ID (`aws-key-id`) | `AKIA`/`ASIA` + 16자 | 검증 불가 / 예시 | [AWS: 액세스 키](https://docs.aws.amazon.com/IAM/latest/UserGuide/id_credentials_access-keys.html) |
| AWS 비밀 키 (`aws-secret`) | `aws_secret_access_key` 같은 이름 뒤 40자 | 검증 불가 / 예시 | 같은 곳 |
| JWT (`jwt`) | `eyJ…`.`…`.`…`, 머리에 `alg` | 진짜형 / 예시(jwt.io 예시) | [RFC 7519](https://www.rfc-editor.org/rfc/rfc7519) |
| 개인 키 (`private-key`) | `-----BEGIN … PRIVATE KEY-----` 블록, JSON 속 `\n`도 | 진짜형 / 예시·변조 | [RFC 7468](https://www.rfc-editor.org/rfc/rfc7468) |
| 주소 속 비밀번호 (`url-password`) | `scheme://user:비밀번호@host` (postgres, mysql, redis, https …) | 검증 불가 / 예시 | [RFC 3986 §3.2.1](https://www.rfc-editor.org/rfc/rfc3986#section-3.2.1) |
| 비밀번호·토큰 값 (`secret-value`) | `password`, `secret`, `token`, `api_key` … 이름 뒤의 값 (`.env`, YAML, JSON, 헤더). `${VAR}`·코드는 뺌 | 검증 불가 / 예시 | |

`--pii`를 주면 [kpii](../kpii)가 한국 개인정보(`pii:name`, `pii:phone`, `pii:email`, `pii:rrn`, `pii:ip` …)를 같은 글에서 함께 찾고,
같은 바이트를 두 엔진이 찾으면 비밀이 이깁니다. 대응표 하나(`map.json`)에 두 가지 표시가 함께 들어갑니다.

## 라이브러리와 WebAssembly

연산은 모두 `바이트 + JSON 옵션 → JSON 메타데이터 + 바이트`이고(`secretmask::run`), WASM 모듈은 안올림 규약대로
`mem_alloc`/`mem_free`와 `op_scan`, `op_mask`, `op_restore`, `op_expand`를 내보냅니다(`src/wasm.rs`, 결과 `[u32 LE JSON 길이][JSON][바이트]`).

- `scan` 옵션 `{pii, year}` → `{"findings":[[start,end,"kind","verdict","why",detail],…],"labels":{…},"verdicts":{…}}`, 바이트는 오프셋이 가리키는 글
- `mask` 옵션 `{mode, findings:[[start,end,"kind",detail],…], base}` → `{"count","spans","entries","map"}`, 바이트는 가린 글
- `restore` 옵션 `{map}` → `{"replaced","unknown","entries"}`, 바이트는 되돌린 글
- `expand`: `{{github:1}}` 같은 틀을 닮은꼴 값으로 채움(아래)

## 픽스처에 진짜 같은 키를 두지 않기

GitHub 푸시 보호나 다른 비밀 검사기가 저장소를 막거나 경보를 내지 않도록, 저장소에는 검증 숫자가 맞는 토큰을 한 글자도 두지 않습니다.
픽스처(`apps/secretmask/tests/fixtures/`)는 `{{github:1}}`, `{{pem:12}}` 같은 틀이고, 시험할 때 `secretmask::samples::expand`가
결정적으로 닮은꼴 값(검증 숫자는 맞지만 어디에도 쓰이지 않는 값)을 채웁니다. 기록값(`golden.json`, `tests/expected/check.txt`)도
값을 다시 틀로 돌려 적고, `recorded_texts_hold_no_look_alike_secret` 시험이 이를 확인합니다. 화면의 "예시 넣어 보기"도 틀을 엔진이 채웁니다.

## 게이트

`make verify.secretmask`(빠름, 네트워크 없음)와 `make verify-full.secretmask`(+ Chromium). 무엇을 보는지는 [Makefile](Makefile) 머리말에 있습니다.
요약: 대역 엔진의 형식별 닮은꼴 200개씩 판정, CLI 종료 코드와 `--check` 보고서 기록 비교(예시만 있는 파일은 통과),
픽스처 6개의 찾기·세 방식·되돌리기를 네이티브와 페이지 속 WASM에서 같은 기록과 비교, 무작위 입력 400개 되돌리기 왕복,
처리량 하한 20 MB/s, 두 페이지를 디스크에서 열어 붙여 넣기부터 내려받기까지 바이트 비교, 네트워크 요청 0건.

```sh
cargo run --release -p secretmask --example bench   # 8 MB 로그 처리 속도 (네이티브)
cargo run -p secretmask --example expand < 틀.txt   # 틀을 닮은꼴 값으로 채우기
```
