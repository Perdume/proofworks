# 명령줄 규칙

저장소의 모든 바이너리(크레이트별 도구와 [proofkit](crates/proofkit))는 같은 규칙으로 움직인다.
도구 하나를 익히면 나머지도 같은 방식으로 쓰고, 스크립트와 CI에서는 종료 코드와 JSON 모양을
도구마다 따로 외우지 않아도 된다.

```sh
make cli          # 바이너리 전부를 빌드하고 아래 규칙을 하나씩 확인 (scripts/cli-conformance.py)
```

## 한 바이너리: `proofkit <도구>`

개발자용 도구 65개(globdiff, lockdiff, cronspec, ignorespec, corsguard, httpcache, yamlguard, datefmt …)는
proofkit 하나로 설치해 하위 명령으로 쓴다. 도구 이름 뒤의 인자는 그 도구의 것이고, 출력과 종료 코드도 그 도구의 것이다.

```sh
cargo install --git https://github.com/Perdume/proofworks proofkit
proofkit list tools                       # 하위 명령으로 쓸 수 있는 도구
proofkit globdiff --help                  # 도구의 도움말 (사용법 줄은 `proofkit globdiff ...`)
proofkit lockdiff --git origin/main package-lock.json
```

- `globdiff ARGS`와 `proofkit globdiff ARGS`는 같은 코드다. 다른 점은 `--version`(`proofkit globdiff 0.1.0`)과
  사용 오류의 `Try 'proofkit globdiff --help'.` 줄뿐이고, 오류 메시지의 앞머리는 그대로 도구 이름(`globdiff: ...`)이다.
- proofkit 자신의 옵션(`--json` 등)을 도구 이름 앞에 쓰면 사용 오류다: 도구의 옵션은 이름 뒤에 쓴다.
- 개별 바이너리는 그대로 남아 있어 기존 스크립트는 바꾸지 않아도 된다.

## 공통 옵션

| 옵션 | 동작 |
|---|---|
| `-h`, `--help` | 사용법을 표준출력에 쓰고 종료 0. 하위 명령 뒤(`urlguard diff --help`)에서도, 입력을 기다리지 않고 바로 |
| `-V`, `--version` | `<바이너리> <버전>` 한 줄(예: `tarsync 0.1.0`), 종료 0 |
| `--` | 이후 인자는 옵션이 아니라 값이다. `--`로 시작하는 값을 넘길 때 쓴다: `shlex quote -- --force` |

모르는 옵션(`--no-such-option`)은 값으로 처리하지 않고 사용 오류로 거부한다.

## 입력

- 값은 인자로 받는다. 인자가 없으면 표준입력을 읽는다. 표준입력 전체가 값 하나인지(`numguard`, `jsonguard`처럼 줄바꿈도 값의 일부일 수 있는 도구),
  한 줄에 값 하나인지(`urlguard`, `purl`, `verdiff` 등, 빈 줄은 건너뛰고 CRLF 허용)는 각 도구의 `--help`에 적혀 있다.
- 인자 없이 터미널에서 실행하면 입력을 기다리며 멈추지 않고 사용법을 표준오류에 쓰고 종료 2.
  파이프나 리디렉션(`< file`, `</dev/null`)일 때만 표준입력을 읽는다.
- 파일을 받는 도구 대부분에서 `-`는 표준입력이다(`--help`에 표시).

## 종료 코드

| 코드 | 뜻 |
|---|---|
| 0 | 성공: 입력이 유효하다, 모든 파서가 같게 읽는다, 찾은 문제가 없다 |
| 1 | 거부: 입력이 유효하지 않다, 파서끼리 다르게 읽는다, `--fail-on` 이상의 문제가 있다, 조건을 만족하지 않는다(`semverreq`, `ecfg match`) |
| 2 | 사용 오류(모르는 옵션, 인자 부족) 또는 입출력 오류(파일 없음) |

예외는 git과 똑같이 동작하는 것이 목적인 두 도구다. [gitconfig](crates/gitconfig)는 git config의 결과 코드(0, 1, 3, 128)를,
[ignorespec](crates/ignorespec)의 `check`/`why`는 git check-ignore의 결과 코드(0 무시됨, 1 하나도 무시 안 됨, 128 오류)를
그대로 쓴다. 두 도구도 사용 오류만은 git의 129 대신 2로 통일했다. [satkit](crates/satkit)은 SAT 대회 관례(`solve` 10 sat,
20 unsat, 0 unknown, `maxsat` 30 optimum)를 따르고 사용 오류만 2다. [seatplan](crates/seatplan) `solve`는 시간 안에 배치를 못 찾으면 3이다. [locarr](crates/locarr) `gen --rows N`도 예산 안에 N행에 닿지 못하면 3이다. [proctor](crates/proctor) `solve`도 같다(0 배정, 1 규칙 충돌, 3 작업량 초과; `check`는 0 모두 지킴, 1 어김). [hwp5read](crates/hwp5read)는 암호·배포용·보안(DRM) 문서를 3으로 따로 알린다(손상·한글 문서 아님은 1). 이 문서를 바꾸는 [hwpconv](crates/hwpconv)도 같다(여러 파일 중 하나라도 손상이면 1, 그렇지 않고 잠긴 문서가 있으면 3).

## 오류 메시지

```
$ tarsync verify --no-such-option
tarsync: unknown option '--no-such-option'
Try 'tarsync --help'.
```

표준오류에 `<도구>: <내용>` 한 줄, 사용 오류면 `Try '<도구> --help'.`를 덧붙인다. 표준출력에는 결과만 쓴다.
비개발자용으로 도움말이 한국어인 도구(neiscount 등)는 `usage:`·`exit status:` 대신 `사용법:`·`종료 코드:`를 쓴다.

## `--json`

`--json`을 받는 도구는 모두 아래 형식을 쓴다(예외는 아래). 입력 하나(값, 파일, URL)마다 한 줄에 객체 하나인 **JSON Lines**다.

```
$ numguard detect --json 010
{"input":"010","ok":false,"findings":[{"rule":"numguard/leading-zero-octal","severity":"medium","message":"leading zero then a digit (010): C and base-0 parsers read it as octal"}]}
```

| 필드 | 뜻 |
|---|---|
| `input` | 받은 입력 그대로(파일이면 경로, 표준입력이면 `-`). 여러 파일을 결과 하나로 합치는 명령(`tablediff diff`, `sheetmerge`)은 파일 목록 배열 |
| `ok` | 이 입력이 종료 코드 0 기준을 만족하면 `true`. 한 줄이라도 `false`면 종료 1, 전부 `true`면 종료 0 |
| `error` | 입력을 처리하지 못했을 때(파싱 실패, 파일 없음)의 이유. 이때 `ok`는 `false` |
| `findings` | 찾은 문제 목록. 각 항목은 `rule`(`<도구>/<케밥 이름>`, 예: `dockerguard/runs-as-root`), `severity`(`low`/`medium`/`high`), `message`, 그리고 도구별 추가 필드(`line`, `code`, `fix` 등) |

그 밖의 필드(파서별 해석, 정규형 등)는 도구마다 다르고 각 README에 있다. 도구 고유의 심각도는
`info`→`low`, `warning`→`medium`, `error`→`high`로 옮긴다. 문자열은 따옴표, 역슬래시, 제어 문자, DEL,
U+2028/U+2029까지 이스케이프하므로 어떤 입력이 들어와도 한 줄이 한 객체로 파싱된다(`make cli`가
이런 값으로 직접 확인한다).

보고서가 원래 있던 도구는 그 필드를 `input`, `ok`, `findings` 뒤에 그대로 둔다(웹 페이지가 받는 보고서와 같다). 이름이
겹친 필드만 옮겼다: [ooxmlscan](crates/ooxmlscan) `scan`의 장소 목록은 `places`, [gongmun](crates/gongmun) `check`와
[neiscount](crates/neiscount) `check`의 바이트·UTF-16 범위가 붙은 전체 목록은 `details`, [sendcheck](crates/sendcheck)는
맨 앞의 `ok`가 공통 필드로 대체됐다.

몇 가지는 모양이 다르다.

- `fname plan --json`은 폴더 하나의 바꾸기 계획이므로 실행 전체에 계획 객체 하나(`files`, `steps`, `issues`, `roster`)를 쓴다.
- `patchguard apply --json`은 여러 파일을 한 번에 적용하거나 전부 거부하므로 실행 전체에 객체 하나(`ok`, `files`, `hunks`, `refused`, `written`)를 쓴다.
- `ignorespec why --json`은 git check-ignore 종료 코드를 따르므로 `ok` 없이 경로마다 판정 근거(`path`, `ignored`, `decided_by` 등)를 쓴다.
- 목록을 보여 주는 명령(`gongmun rules`, `neiscount limits`·`rules`, `devfacts tools`, `photofit specs`, `pathguard list`)은 입력이 없으므로 각자의 JSON을 그대로 쓴다. `sheetmerge --opts`는 웹 페이지와 같은 입출력이 목적이라 페이지가 받는 JSON 그대로다.
- `tablediff merge --json`은 표를 표준출력에 쓰므로 `-o`가 없으면 JSON 줄을 표준오류에 쓴다.
- `mdparse --json`과 `hwp5read --json`은 보고서가 아니라 읽은 문서 자체(출력 형식)다.
- `aidoc show --json`은 보고서가 아니라 웹 페이지가 보여 주는 답변 설명(미리보기 HTML, 깨끗한 글, 요약, 공문 점검) 그대로이고, 페이지의 WASM이 주는 객체와 같다.
- `xlsxread --json`도 보고서가 아니라 통합문서의 시트와 셀(출력 형식)이다. 실행 전체에 객체 하나(`date1904`, `sheets`)를 쓰고, 읽을 수 없는 통합문서는 종료 1과 표준오류 한 줄이다.
- `xlslegacy --json`은 옛 `.xls`(BIFF, HTML, Excel 2003 XML)를 `xlsxread --json`과 같은 모양으로 쓰는 출력 형식이다. 객체 하나에 `kind`, `charset`, `date1904`, `sheets`가 있고, 읽을 수 없는 파일(암호 포함)은 종료 1과 표준오류 한 줄이다.

`make cli`는 `--help`에 `--json`이 있는 바이너리마다 위 형식을 실제로 확인하는 사례가 있는지 본다. 사례가 없고
위 예외 목록(`scripts/cli-conformance.py`의 `JSON_OWN`)에도 없으면 실패하므로, 새 도구는 처음부터 이 형식으로 들어온다.

## `--fail-on`

린터는 `--fail-on LEVEL`로 어느 심각도부터 종료 1로 볼지 고른다. `never`는 보고만 하고 종료 0이다.

| 도구 | 기본값 |
|---|---|
| [proofkit](crates/proofkit) `check` | `medium` (`low`, `medium`, `high`) |
| [dockerguard](crates/dockerguard) `lint` | `error` (`error`, `warning`, `info`, `never`) |
| [dataurlguard](crates/dataurlguard) | `medium` (`low`, `medium`, `high`) |
| [cronspec](crates/cronspec) `lint` | `warning` (`error`, `warning`, `never`) |
| [datefmt](crates/datefmt) `lint` | `medium` (`low`, `medium`, `high`, `never`) |
| [lockdiff](crates/lockdiff) | `high` (`low`, `medium`, `high`, `never`) |
| [cspguard](crates/cspguard) `lint` | `medium` (`low`, `medium`, `high`, `never`) |

## 구현

- 공통 코드는 [scripts/cli_std.rs](scripts/cli_std.rs) 한 파일이다(`--help`/`--version` 처리, 사용 오류, 표준입력 판단, JSON 문자열 이스케이프, finding 객체, `json_line`으로 한 줄 조립).
  외부 의존성 0 규칙 때문에 공용 크레이트로 묶지 않고, [scripts/cli-sync.sh](scripts/cli-sync.sh)가 이 파일을 쓰는 크레이트마다
  `src/cli_std.rs`로 복사한다. 복사본이 원본과 다르면 `make cli`가 실패한다. 고칠 때는 `scripts/cli_std.rs`를 고치고 `scripts/cli-sync.sh`를 돌린다.
- proofkit은 자체 CLI 계층을 쓰지만 같은 검사(도움말, 버전, 사용 오류, 터미널, JSON)를 통과해야 한다.
- 개발자용 도구 65개는 proofkit의 하위 명령이기도 하다(`proofkit globdiff ...`, [crates/proofkit/src/tools.rs](crates/proofkit/src/tools.rs)).
  proofkit은 각 도구 바이너리의 소스를 그대로 컴파일해 넣으므로 옵션·출력·종료 코드가 같다. `cli_std.rs`는 라이브러리 안에
  컴파일될 때(`CARGO_BIN_NAME`이 없을 때) 하위 명령 단어를 인자에서 빼고, 도움말·`--version`·사용 오류의 `Try` 줄에
  `proofkit <도구>`를 쓴다. 그래서 도구는 인자를 `std::env::args()`가 아니라 `cli::args()`·`cli::args_os()`로 읽는다.
  `make cli`는 proofkit을 확인할 때 이 도구마다 자기 바이너리와 도움말·사용 오류가 같은지도 본다.
- [scripts/cli-conformance.py](scripts/cli-conformance.py)는 바이너리마다 표준입력을 열어 둔 파이프, 터미널(pty), `/dev/null` 세 가지로
  위 규칙을 확인하고(각 5초 제한), `--json`을 받는 도구 74개와 proofkit에는 까다로운 값을 넣어 JSON Lines가 맞는지 본다. CI의 `cli` 잡이 PR마다 돌린다.

## 이번 통일로 바뀐 동작

스크립트에서 쓰던 경우 확인할 것:

- 모든 도구: `--help`, `-h`, `--version`, `-V`를 값으로 처리하던 도구 11개(ecfg, httpdate, ipcanon, maildate, mimeword, purl, spdx, uritemplate, verdiff, jcs, uriref)가 이제 사용법·버전을 쓴다. 인자 없이 터미널에서 멈추던 도구 12개와 `--help`에서 표준입력을 기다리던 17개(`fnv --help` 등)는 바로 끝난다.
- 사용 오류는 모두 종료 2다. gitconfig·ignorespec은 129에서 2로 바뀌었다.
- [cronspec](crates/cronspec) `lint`: error 수준 finding도 종료 1(이전 2), `--fail-on`(기본 `warning`) 추가, 파싱되지 않는 식은 종료 1.
- [semverreq](crates/semverreq): 만족하지 않거나 범위가 잘못되면 종료 1.
- [ecfg](crates/ecfg) `match`: 맞는 섹션이 없으면 종료 1, 상대 경로와 여러 경로 허용.
- [codeowners](crates/codeowners): 파싱 오류는 종료 1. [cbor](crates/cbor): 잘못된 hex 입력은 종료 1.
- [dockerguard](crates/dockerguard)·[hclguard](crates/hclguard) `lint --json`: 배열 하나 대신 파일마다 한 줄(JSON Lines), rule 이름은 `dockerguard/runs-as-root`처럼 도구 접두사 + 케밥 이름(기존 코드 `DG201`은 `code` 필드에 남음).
- [multiguard](crates/multiguard)·[tarsync](crates/tarsync)·[mimeguard](crates/mimeguard)·[urlguard](crates/urlguard)·[dataurlguard](crates/dataurlguard)·[ipresolve](crates/ipresolve) `--json`: 기존 필드는 그대로 두고 `input`, `ok`, `findings`를 추가했다. ipresolve가 `\xNN`처럼 JSON이 아닌 이스케이프를 쓰던 문제도 고쳤다.
- 나중에 들어온 15개 도구의 `--json`: 보고서 앞에 `input`, `ok`, `findings`가 붙었다. 이름이 겹친 필드는 옮겼다(ooxmlscan `findings`→`places`, gongmun·neiscount `check`의 목록→`details`). [kmask](crates/kmask) `scan`은 파일마다 한 줄(이전엔 항목마다 한 줄)이고 개인정보를 찾으면 종료 1(이전 0). [secretmask](crates/secretmask) `--check --json`은 비밀이 있는 파일마다 한 줄이고 끝의 요약 객체가 없어졌다(요약은 표준오류). [jpegmeta](crates/jpegmeta)·[zipfix](crates/zipfix)는 읽지 못한 파일도 `{"input","ok":false,"error"}` 한 줄을 쓴다.
- [img2pdf](crates/img2pdf): `--json`과 `inspect` 줄 앞에 `input`, `ok`, `findings`가 붙었고, 거절된 그림도 `--json`이면 한 줄을 쓴다.
- [stampcut](crates/stampcut): `--json`과 `inspect` 줄 앞에 `input`, `ok`, `findings`가 붙었다. 읽을 수 없는 그림과 잉크가 없는 그림은 종료 1(이전 2), `--json`이면 `ok: false` 한 줄.
- [inkmask](crates/inkmask) `--json`: 보고서 앞에 `input`, `ok`, `findings`(잉크가 없으면 `inkmask/no-ink`)가 붙었고, 그림이 아닌 입력도 `ok: false` 한 줄을 쓴다(종료 1 그대로).
- [drawproof](crates/drawproof) `--json`: `input`, `ok`, `findings`가 앞에 붙었다. `verify --json`의 맨 앞 `ok`는 공통 필드가 됐고 실패한 검사는 `drawproof/<id>` finding이다. `--version`과 다른 인자 뒤의 `--help`를 이제 받는다.
- [ramsey](crates/ramsey): 도움말에 사용법·종료 코드 절이 생겼고 `--version`과 다른 인자 뒤의 `--help`를 받는다.
- [sheetform](crates/sheetform) `--json`(inspect, form, convert): 보고서 앞에 `input`, `ok`, `findings`(convert는 확인할 값마다 `sheetform/<종류>`, 빈 필수 칸은 `high`)가 붙었고, 거절된 파일·레시피도 `ok: false` 한 줄을 쓴다.
- [sheetdiff](crates/sheetdiff) `--json`: 비교 결과 앞에 `input`(두 파일), `ok`(같음), `findings`(추가·삭제·바뀐 줄, 열 변화, 겹치는 키는 `high`)가 붙었다.
- [wdiff](crates/wdiff) `--json`: `stats`, `hunks` 앞에 `input`(두 파일), `ok`(바뀐 것 없음), `findings`(바뀐 종류마다 하나, 금액·날짜·기간·비율·조항은 `high`)가 붙었다.
- 값을 하나씩 받는 도구는 인자가 없으면 표준입력 줄을 값으로 읽는다(`fastdate conv`는 터미널에서도 인자를 받으면 바로 출력).
