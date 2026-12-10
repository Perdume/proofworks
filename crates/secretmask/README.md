# 비밀 키 가리개 (secretmask)

로그·설정 파일·스택트레이스를 AI, 이슈, 메신저에 붙이기 전에 API 키·토큰·비밀번호·개인 키를 가리고,
받은 답은 원래 값으로 되돌리는 도구입니다. 저장소 검사 도구(gitleaks, trufflehog)와 달리 **붙여 넣기 직전**에 쓰고,
접두어 정규식만 보는 붙여넣기 도구와 달리 **검증 숫자와 구조로 진짜 키와 문서 예시를 구별**합니다.
키를 인터넷으로 확인하지 않습니다. **안올림**(파일을 올리지 않는 사무 도구) 묶음의 하나입니다.

> **[secretmask.html 내려받기](https://github.com/Perdume/proofworks/raw/main/apps/secretmask/dist/secretmask.html)** (약 420 KB, 설치 없음, 인터넷 없이 동작)

> **엔진**: 비밀 찾기와 판정은 [secretscan](../secretscan)이 맡습니다(형식 22종, 검증 숫자·키 수식·공식 출처·재현율 게이트).
> secretmask의 `src/engine.rs`는 그 위의 얇은 어댑터이고, 이 크레이트는 명령줄·화면·대응표·개인정보(kpii)를 맡습니다.

## 판정 세 가지

| 판정 | 뜻 | 기본 동작 |
|---|---|---|
| **진짜형** (`valid`) | 형식의 검증이 맞음: GitHub·npm 토큰의 CRC-32, RSA·DSA 개인 키의 수식(`n = p·q`, `e·d ≡ 1` …), PGP 키의 CRC-24, age 키의 Bech32 | 가림, `--check` 실패 |
| **검증 불가** (`unverifiable`) | 형식은 맞지만 오프라인으로 더 확인할 방법이 없음 (Slack, Stripe, AWS, JWT, 비밀번호 값 …), 암호로 잠긴 키, 한 글자만 틀린 토큰(오타일 수 있음) | 가림, `--check` 실패 |
| **예시·변조** (`invalid`) | 검증 숫자·수식이 틀림, 문서 예시(`AKIAIOSFODNN7EXAMPLE`, jwt.io 예시, `xxxx`, `<your-token>`), 줄인 키(`MIIE...`) | 표시만, `--check` 통과 |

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

## 찾는 형식

형식별 규칙·검증 방법·공식 출처는 [secretscan README의 형식 표](../secretscan/README.md#formats)에 있습니다. 종류(`kind`) 이름은 엔진의 것을 그대로 씁니다.

| 종류 (`kind`) | 무엇 | 대응표 표시 |
|---|---|---|
| `github` | GitHub 토큰 (`ghp_` … CRC-32, `ghs_<앱 번호>_<JWT>`, `github_pat_`) | `GITHUB_TOKEN` |
| `gitlab` | GitLab 토큰 (`glpat-` …) | `GITLAB_TOKEN` |
| `npm`, `pypi` | npm 토큰(CRC-32), PyPI 토큰(마카롱 구조) | `NPM_TOKEN`, `PYPI_TOKEN` |
| `slack`, `slack_webhook` | Slack 토큰, 웹훅 주소 | `SLACK_TOKEN`, `SLACK_WEBHOOK` |
| `stripe`, `openai`, `anthropic`, `google`, `api_key` | 서비스 API 키 | `STRIPE_KEY`, `OPENAI_KEY`, `ANTHROPIC_KEY`, `GOOGLE_KEY`, `API_KEY` |
| `aws_key_id`, `aws_secret` | AWS 액세스 키 ID와 비밀 키 | `AWS_KEY_ID`, `AWS_SECRET` |
| `huggingface`, `sendgrid`, `age` | Hugging Face 토큰, SendGrid 키, age 비밀 키(Bech32) | `HF_TOKEN`, `SENDGRID_KEY`, `AGE_KEY` |
| `jwt` | JWT (`eyJ…`) | `JWT` |
| `private_key` | PEM·OpenSSH·PGP 개인 키 블록, JSON 속 `\n`도 | `PRIVATE_KEY` |
| `db_password`, `url_password` | 접속 주소 속 비밀번호 (`postgres://user:비밀번호@host`) | `DB_PASSWORD`, `URL_PASSWORD` |
| `password`, `secret` | `password`, `token`, `api_key` … 이름 뒤의 값 (`.env`, YAML, JSON, 헤더). `${VAR}`·코드는 뺌 | `PASSWORD`, `SECRET` |

대역 엔진 시절에 저장한 대응표의 옛 종류 이름(`aws-key-id`, `private-key`, `url-password`, `secret-value` …)도 읽습니다.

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
요약: 닮은꼴 형식 17가지(512비트 RSA 키는 수식이 맞게 생성)가 엔진에서 기대한 종류·판정으로 나오는지, CLI 종료 코드와 `--check` 보고서 기록 비교(예시만 있는 파일은 통과),
픽스처 7개(메일 인용 `> `·diff `+`·컨테이너 로그 접두가 붙은 키, 문장 속 BEGIN 줄 뒤의 키 포함)의 찾기·세 방식·되돌리기를 네이티브와 페이지 속 WASM에서 같은 기록과 비교, 무작위 입력 400개 되돌리기 왕복,
페이지 속 WASM 처리량 하한 10 MB/s(측정 20 MB/s 안팎, 엔진 자체 속도 게이트는 secretscan), 두 페이지를 디스크에서 열어 붙여 넣기부터 내려받기까지 바이트 비교, 네트워크 요청 0건.

```sh
cargo run --release -p secretmask --example bench   # 8 MB 로그 처리 속도 (네이티브)
cargo run -p secretmask --example expand < 틀.txt   # 틀을 닮은꼴 값으로 채우기
```
