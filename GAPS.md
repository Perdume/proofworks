# GAPS.md: 기존 크레이트·난제 결과 감사 (2026-12-09)

저장소의 55개 크레이트(감사 중에 병합된 cookieguard는 제외), 난제 결과(covarr·sortnet·medianet·tarsync·fastdate·floatproof),
`research/`, `candidates/CANDIDATES*.md`, `PROGRESS.md`를 점검해 남은 빈틈을 영향 순으로 정리했다.
각 항목의 상태는 아래 셋 중 하나다.

- **수정됨**: 이 감사 PR에서 고쳤다.
- **스레드**: 따로 맡을 작업. 항목마다 자기완결 브리프를 적었다.
- **결정 필요**: 되돌릴 수 없거나 방향을 바꾸는 일이라 사용자 결정이 먼저다.

## 점검 방법

- `make -k verify` 전체 실행(4 vCPU), 크레이트별 결과는 맨 아래 "게이트 실측".
- 크레이트마다 README, CLI, `verify`/`verify-full` 타깃, `#[ignore]` 테스트, TODO/`unimplemented!`,
  Cargo 메타데이터(`publish`, keywords, categories), crates.io 이름 점유 여부를 스캔.
- 난제 크레이트는 README·`records.toml`·`research/*/RESULTS.md`의 주장과 실제 인증서를 대조.
- 실제 TODO는 0건이다. `csvguard`의 `"TODO: Meaningful message"`는 Ruby CSV 파서의 오류 문구를 그대로 옮긴 것이다.

## 순위별 빈틈

| 순위 | ID | 빈틈 | 영향 | 상태 |
|---|---|---|---|---|
| 1 | G1 | CI가 없다. "make verify 통과"는 전부 작업 컨테이너의 자체 보고이고, PR은 독립 실행 없이 자체 병합됐다 | 모든 크레이트 주장의 신뢰도 | 수정됨 (워크플로 추가) |
| 2 | G2 | `verify-full`의 오라클 재검(oracle-drift)이 실패하지 못한다 | 31개 크레이트의 "오라클과 0 불일치" 주장이 고정 코퍼스로만 확인됨 | 수정됨 (scripts/oracle-drift.sh, 주간 CI) |
| 3 | G3 | covarr: 일반 파이프라인이 CA(4,13,2)에서 34행(정답 32), 32행은 시드 운에 기대는 별도 명령으로만 나온다. 기존 상한을 이긴 기록 0건 | 난제 축의 대표 결과가 비어 있음 | 스레드 (32행 결정론 도달, 2강도 기록 57건; 재개 방법은 research/covarr/records/hunt/README.md) |
| 4 | G4 | 배포 경로가 없다: 전 크레이트 `publish = false`, 17개 이름이 crates.io에서 이미 점유, 바이너리 릴리스 없음 | 개발자가 실제로 가져다 쓸 수 없음 | 준비 수정됨 (메타데이터·dry-run·릴리스 워크플로), 게시는 결정 필요. 2026-12-10에 다시 세면 크레이트 149개 중 30개 이름이 점유 |
| 5 | G5 | 작은 CLI들이 `--help`/`--version`을 모르고, 일부는 표준입력을 기다리며 멈춘다(`fnv --help`) | 첫 사용 경험 | 수정됨 (113개 공통 규칙 + `make cli` 검사, [CLI.md](CLI.md)). 나중에 들어온 21개 도구의 `--json`도 통일, `--json`이 있는데 검사가 없으면 `make cli` 실패 |
| 6 | G6 | sortnet: n=29~32 깊이 13 네트워크 미발견(새 기록 0) | 난제 축 | 보류 (2차 시도 마무리, RESULTS.md 8.11절, 재개용 `results/portfolio.tsv`) |
| 7 | G7 | medianet: 3x3 `u8`만 OpenCV보다 느리다(0.74배). 같은 프로세스에서 재면 3x3 `u16`(0.66배)·`f32`(0.71배)도 열세였다 | 성능 주장 중 유일한 열세 | 수정됨 (4096² u8 1.74배, u16 1.26배, f32 1.07배). 5x5 `f32` AVX2도 수정됨 (0.90배 -> 1.19배, OP-03) |
| 8 | G8 | 보안 패리티 스위트를 묶는 `httpguard` 통합이 계획만 있고 없다 | 10여 개 guard 크레이트가 따로 논다 | 수정됨 (proofkit `check`가 흡수, PR #116. 요청 단위 검사는 G33) |
| 9 | G9 | 37~50차 코덱·해시 크레이트가 crates.io의 성숙한 무의존 크레이트(fnv, shlex, crc32fast 등)와 겹친다. README에 "왜 이것을 쓰나"가 없다 | 레드팀 기준 (1) 약함 | 결정 필요 (G4와 함께) |
| 10 | G10 | tarsync의 건전성은 "테스트된 주장이지 증명이 아니다"(README). Phase 0의 형식 술어·유계 검증 약속이 남아 있다 | 난제 축 | 수정됨 (유계 공간 B 183,014개 전수, 6개 리더 모델 + 실제 리더, 반례 0). 남은 것: B 밖은 차분 실행 근거 |
| 11 | G11 | README 없는 크레이트 6개(fnv, shlex, qprint, mimeword, uucode, k8squantity-ffi) | 문서 | 수정됨 |
| 12 | G12 | 루트 README가 "Phase 0 후보 발굴 중" 상태로 크레이트 목록·설치법이 없었다 | 저장소 첫 화면 | 수정됨 |
| 13 | G13 | PROGRESS.md 상태가 낡음(idnaguard·b64strict가 미구현으로 표기) | 문서 정확성 | 수정됨 |
| 14 | G14 | wasm32 타깃이 없으면 54개 게이트가 `can't find crate for core`로 불친절하게 실패 | 재현성 | 수정됨 (`make toolchain` 선행 검사) |
| 15 | G15 | 루트에 CANDIDATES 보고서 50개가 흩어져 있다 | 저장소 탐색성 | 수정됨 (`candidates/`로 이동, `make layout`이 다른 위치를 막음. CI 잡은 G34에서) |
| 16 | G16 | verdiff: `1.2.3-post.1`, `-rev1`, `-r1`을 SemVer는 프리릴리스(<), PEP 440은 post(>)로 읽는데 `Pep440PostNotPre`가 `-숫자`만 잡았다 | 순서가 뒤집히는 버전을 놓침 | 수정됨 |
| 17 | G17 | verdiff: Go 판정이 `v`를 뗀 문자열을 전제해 `v1.2.3`이 `AcceptanceDiverges` 오탐 | 가장 흔한 Go 태그 형식에서 오탐 | 수정됨 |
| 18 | G18 | spdx: `canonical()`이 S-식만 내고, 사람이 쓰는 중위 표기 정규형이 없다 | proofkit `canon` 출력 | 수정됨 |
| 19 | G19 | fastdate 성능 게이트가 절대 시간(파싱 14ns)이라 GitHub 러너에서 실패(main CI 2회) | CI가 기능과 무관하게 빨개짐 | 수정됨 (같은 실행의 기준 알고리즘 대비 비율) |
| 20 | G20 | tomlguard: 점 키·헤더·인라인 테이블의 키 단계는 깊이 한도에 들어가지 않아 10만 단계에서 스택 넘침 | 큰 TOML 입력에 프로세스가 죽음 | 수정됨 (키 단계까지 합산한 256 한도, `TooDeep` 오류) |
| 21 | G21 | dotenv-canon: 주석 줄 200만 개에서 스택 넘침(godotenv·compose 모델의 재귀 주석 건너뛰기) | `lint`가 exit 134로 죽음 | 수정됨 (반복문) |
| 22 | G22 | dotenv-canon: compose 모델의 `${A:-${A:-…}}` 중첩이 시간·메모리 제곱(20만 단계 메모리 부족). 같은 종류로 npm 모델(빈 줄 연속)과 python 모델(닫히지 않은 `${` 연속)도 제곱 | 큰 `.env`에서 `lint`가 멈춤 | 수정됨 (compose 256 한도 오류, npm·python 선형화) |
| 23 | G23 | csvguard `lint`가 리더 결과 8개와 RFC 표를 전부 문자열로 들고 있음(4 MB 파일 RSS 1.2 GB) | 큰 CSV에서 메모리 부족 | 수정됨 (`lint_summary`, RSS 210 MB) |
| 24 | G24 | seqcov (OP-11): SeqCAN(3,11)이 9인지 10인지 미결. 9행 배열 없음(담금질 최선 미커버 4, LNS 3~5행 재해결 전부 UNSAT), 불가 증명은 case B(긴밀한 쌍) 22경우 중 3경우 완료·큐브 4,741개 중 341개 DRAT 검증 UNSAT(남은 약 77 CPU 시간), case A(전 쌍 4/5)는 이 분할로 수천 CPU 시간 추정. t=3 v=18,19,23~28과 t=4 v=7,10,11,12,14,16 배열은 읽은 최선값보다 작지만 2022년 표(유료)를 못 읽어 후보로만 등록 | 난제 축 | 스레드 (crates/seqcov/RESULTS.md, 재개 가능한 큐브 실행기, records.toml) |
| 25 | G25 | locarr (OP-13): 이진 (1̄,2)-위치 배열 k=13이 12행인지 13행인지 미결이었다. SAT를 1,030개 큐브로 나눠 분할 완전성(LRAT)과 큐브 136개를 검증한 뒤 4시간 예산에서 시간 초과. 상한 기록 22건(이진 k=13~23·30·40·50·100, 삼진 k=7~13)과 계수 하한(k=15~23에서 13·14)은 게이트가 재검사 | 난제 축 | 수정됨 (2026-12-18 남은 큐브 894개를 모두 반박: 1,030개 전부 UNSAT, 증명마다 lrat-check 통과, 22.9 CPU 시간. 12행 배열은 없으므로 k=13·14 모두 13행으로 확정. 주장은 crates/locarr/catalog/exact/claims.tsv, 기록은 research/locarr/k13n12, 게이트 `exact`가 열린 큐브가 없음을 확인) |
| 26 | G26 | emailguard: 주석·그룹이 깊게 중첩되면 스택 넘침(RFC 5322 주석 파서, Python 모델) | 주소 한 줄로 CLI와 `proofkit check email`이 죽음 | 수정됨 (반복문. Python 모델은 CPython 실측에 맞춘 100단계까지, 그 밖은 "모델 밖"으로 보고) |
| 27 | G27 | jsonguard: `hazards()`가 중첩마다 재귀한다. 또 깊은 중첩 자체가 세 파서의 불일치인데 hazard가 없었다 | 수십만 단계 입력에 스택 넘침, 1만 단계 문서를 "세 파서 일치"로 보고 | 수정됨 (반복문, `DeepNesting`, 세 파서 실측 기록) |
| 28 | G28 | jcs: 깊이 한도가 없고, 중복 키 조회가 제곱 시간이며, 이름이 두 번 나오는 객체를 말없이 정규화한다 | MCP 서버가 모든 메시지를 이 파서로 읽는다. 서명 대상이 원문과 달라진다 | 수정됨 (`MAX_DEPTH` 128, 키 색인, `DuplicateName` 거부) |
| 29 | G29 | jsonguard에 바이트를 글자로 바꾸는 단계의 hazard가 일부만 있다. BOM과 UTF-16/32는 넣었고, 잘못된 UTF-8과 값 뒤에 남은 데이터는 아직 없다 | 바이트 수준에서 리더마다 다르게 읽히는 문서를 "일치"로 보고 (proofkit은 잘못된 UTF-8을 `json/not-checked`로 표시) | 열림 (실측 표와 브리프) |
| 30 | G30 | dotenv-canon·composespec: 392바이트 `.env`로 실제 로더 넷(python-dotenv, godotenv, compose-go, dotenvy)이 100 MB 값을 만들고 한 줄 더면 1 GB다. 모델도 그대로 따라가 8줄(446바이트)에서 `lint`·proofkit `scan`은 메모리 할당 실패로 죽고 composespec은 3.3 GB를 썼다. 같은 조사에서 godotenv 모델의 제곱 시간 경로 2곳과 compose 모델의 "중첩 255단 × 긴 글"(1 MiB에 8.6초·4.4 GB)이 더 나왔다 | 수백 바이트 파일 하나로 도구가 죽거나 멈춤 | 수정됨 (참조가 가져오는 값과 다시 읽는 글 합계 1 MiB 한도, composespec은 프로젝트 전체 16 MiB. 넘으면 로더의 판독·오류가 아니라 "모델 한계"로 보고) |
| 31 | G31 | csvguard: 리더 모델 둘(papaparse, pandas)과 자체 리더·검사기에 입력 크기의 제곱으로 느려지는 경로가 있었다. 따옴표 필드만 한 줄로 이어진 128 KiB 문서의 `lint`가 4.7초였다 | 수백 KB 파일 하나로 도구가 멈춤 | 수정됨 (한 줄 2 MiB 세 모양에서 선형, 수정 전후 무작위 문서 64만 건의 결과 동일. pandas 모델에는 되풀이 읽기 한도 `runaway`가 생겼고 모델 한계로 따로 보고) |
| 32 | G32 | 오라클 핀이 최신 판과 다르게 읽는다. csvguard의 papaparse 모델(5.5.3)은 5.7.1과 코퍼스 320,062건 중 2,316건, pandas 모델(3.0.5)은 3.1.2와 18,498건이 다르다(발견 2·6과 버퍼 넘침 예는 pandas 3.1에서 재현되지 않는다). 핀이 정확하므로 `oracle-drift`는 통과한다 | 최신 리더를 쓰는 사용자에게 지난 판의 판독과 경고를 준다. 오라클을 고정한 다른 크레이트도 같은 위험 | 열림 (두 모델 갱신, 그리고 핀이 최신 판보다 뒤처졌는지 알려 주는 점검이 필요) |
| 33 | G33 | proofkit: 마무리하며 남긴 일. 엔진 네 곳(dockerguard, hclguard, verdiff, idnaguard)에 입력 크기의 제곱으로 느려지는 경로가 남아 있고, 웹 플레이그라운드와 요청 단위 `http` 검사는 시작하지 않았다 | 1 MB가 안 되는 입력 하나에 검사 한 번이 몇 초 걸린다. 설치 없이 써 볼 길이 없다 | 열림 (아래 목록) |
| 34 | G34 | main의 CI가 끝까지 돌지 못한다. `verify`는 main에서 285번 시작해 280번 취소됐고, 마지막 성공은 2026-12-09 18:57(KST)이다. `lean`은 한 번도 끝나지 않았다 | 그 뒤 병합된 PR이 한데 모인 main은 CI로 확인된 적이 없다 | 열림 (PR은 영향받는 크레이트만 검증하게 됨, PR #273. 남은 일은 아래) |
| 35 | G35 | floatproof (OP-05): yyjson의 yy 실수 출력 알고리즘(yyjson 0.13.0의 f64·f32 경로, 원형 yy_double.c)은 이름·논문·증명이 없었고, Żmij가 핵심을 yy로 바꾼 뒤에도 전 범위 검증이 없었다 | 난제 축 (널리 쓰이는 C JSON 라이브러리의 실수 출력) | 수정됨 (인증서 3개 실패 0, Rust·Python 독립 재도출 바이트 일치, 주입 결함 8종 전부 거부, 고정 소스를 그대로 컴파일한 C 하니스로 연결, 결함 없음. PROOF.md 13절) |

## 항목 상세

### G1. CI 부재 (수정됨)

`.github/workflows/verify.yml`을 추가했다. PR과 main 푸시마다 `make list`로 크레이트를 모아
크레이트당 한 잡으로 `make verify.<crate>`를 돌린다(rustup stable + wasm32, ipresolve 잡은 musl 타깃 2개 추가). 실패하면 크레이트 이름이
잡 이름에 나온다. 성능 게이트(sortnet 5배, fastdate·idnaguard perf)가 GitHub 러너에서 흔들리면
그 자체가 게이트 이식성 빈틈이므로 G2 스레드가 함께 다룬다. (G2 스레드 확인: PR #109의 CI 실행에서
56개 잡 전부 통과, 성능 게이트 흔들림 없음.)

### G2. oracle-drift가 실패하지 못한다 (수정됨)

수정 전 `verify-full`의 `oracle-drift` 타깃 실태:

| 유형 | 크레이트 | 하는 일 |
|---|---|---|
| 안내문만 출력 | codeowners, ecfg, imgref, purl, semverreq, spdx, uritemplate, verdiff | 재생성 스크립트 경로를 echo할 뿐 아무것도 실행하지 않음 |
| 파일 존재만 확인 | floatparse, hexguard, numguard, pctguard | 프로브 파일이 있는지만 봄 |
| 재생성하지만 실패 안 함 | base32, base85, cbor, checksum, fnv, httpdate, ipcanon, jcs, jsonguard, jsonpatch, maildate, mimeword, punycode, qprint, qsguard, sfield, shlex, uriref, uucode | 추적 중인 코퍼스를 제자리에서 덮어쓰고 `git diff --stat ... \|\| true`, 종료 코드는 항상 0 |

브리프: 크레이트마다 오라클을 임시 디렉터리에 재생성해 커밋된 코퍼스와 비교하고, 차이가 있으면
0이 아닌 코드로 끝나게 한다(추적 파일을 덮어쓰지 않는다). 오라클 버전(Python·Go·Node 패키지)을
스크립트에 고정하고, 오라클이 없으면 "건너뜀"이 아니라 "미검증"으로 명시한다. 주 1회 예약 CI
잡(`verify-full` 중 oracle-drift만)을 추가한다. 완료 기준: 31개 전부 코퍼스를 한 바이트 바꾸면
`make verify-full.<crate>`가 실패한다.

수정 내용 (자세한 표는 `research/ORACLES.md`):

- `scripts/oracle-drift.sh <crate>`가 31개 타깃을 대신한다. 생성기 입력을 임시 디렉터리에 복사하고,
  만들어져야 할 파일을 지운 뒤 고정된 오라클을 돌려 커밋된 파일과 바이트 단위로 비교한다. 추적 파일은
  쓰지 않는다. 종료 코드 0 `VERIFIED`, 1 `DRIFT`(diff 출력), 2 `UNVERIFIED`(오라클을 못 돌림, 통과로
  치지 않음). `make oracle-drift`(전체, 약 20초)와 `make oracle-drift.<crate>`를 루트에 추가했다.
- 고정: `scripts/oracle-pins.env`에 CPython 3.13·Go 1.24·Node 22 계열과 공식 스위트 5개 + editorconfig
  픽스처의 커밋 SHA, 프로브 옆에 npm `package-lock.json`, `go.mod`/`go.sum`, pip `requirements.txt`.
  `/tmp/...node_modules`·`/tmp/vmod`에 기대던 생성기(codeowners, semverreq, verdiff, jsonguard, qsguard 등)를
  자기 디렉터리 기준으로 고쳤다. imgref의 모듈 오라클은 Go 1.25 이상을 요구해 go1.25.0 툴체인을 정확히 받아 쓴다.
- 손으로 옮긴 표만 있던 7개(floatparse, hexguard, numguard, pctguard, jsonguard, qsguard, imgref)는 프로브를
  다시 돌릴 수 있게 하고, 기록된 출력에서 `tests/oracle.rs`(imgref는 `tests/golden.rs`)를 생성해 테스트가
  그것과 같은지 확인하게 했다. 이 과정에서 jsonguard 테스트가 오라클 기록 20건 중 `bom_prefix` 1건을
  빠뜨린 것을 찾아 복원했다(세 파서 모두 거부, 크레이트도 hazard 없음·strict 거부로 일치).
- 주간 CI `.github/workflows/oracle-drift.yml`: 매주 월요일 04:17 UTC, 크레이트당 한 잡. 각 계열의 최신
  패치를 설치하므로 패치 릴리스의 표준 라이브러리 변화도 드리프트로 잡힌다. 공식 스위트 6개는 상류 HEAD
  기준으로도 돌리는 비차단 잡이 있다.
- 실측(2026-12-09, CPython 3.13.18 / Go 1.24.7 / Node 22.23.5): 31개 전부 `VERIFIED`. 비교 대상 91개 파일
  각각을 한 바이트 바꾸면 91/91이 종료 코드 1로 실패했다.
- 첫 CI 실행이 실제 드리프트 1건을 잡았다: GitHub 러너의 gcc 15는 기본이 C23이고, glibc 2.38 이상에서
  C23 `strtol(s, 0)`은 `0b` 접두사도 받아 `"0b101"`을 5로 읽는다(기록은 C17의 0). numguard의 C 프로브를
  `-std=gnu17`로 고정했다(`ORACLE_CSTD`). 두 경우 모두 `"0b101"`은 발산 사례라 크레이트 판정은 그대로다.

### G3. covarr: 32행과 기록 (스레드)

- `bench/BENCH.md`: `covarr ca 4 13 2`(60초)는 34행. CAN(4,13,2) = 32는 `covarr coset 4 13 2 2 8`로만
  나오고, `catalog/anchors/README.md` 표대로 시드 1~8 중 60초 안에 성공하는 것은 시드 3뿐이다.
- (해결 전) `records.toml`은 비어 있었다. 지금까지의 결과는 모두 알려진 최선값과 같거나 컸다.
- 상태(2026-12-09): `covarr ca 4 13 2`가 결정론적으로 32행(`reach32` 게이트). `records.toml` 57건, 전부 2강도에서
  living covering array 표보다 작다(예: CA(31;2,1260,3) 32→31, CA(388;2,23,17) 442→388). 3·4강도 기록은 아직 없다.
  탐색은 2026-12-09에 멈췄고, 재개 스크립트·순서·못 돌린 시작 배열은 `research/covarr/records/hunt/README.md`에 있다.
  Colbourn CA 표는 Cloudflare Access 로그인 뒤에 있고, 이 컨테이너에서 Wayback Machine은 egress 정책으로
  막힌다. arXiv는 열린다.

브리프: (1) `ca` 파이프라인에 coset-union 단계를 포트폴리오로 넣어 `covarr ca 4 13 2 --threads 4`가
결정론 예산 안에서 32행에 도달하게 하고, 생성기 고정 + leader 탐색(6/8 성공) 같은 안정화로 시드
의존을 줄인다. 게이트에 "32행 도달"을 추가한다. (2) arXiv 논문(2510.17596, 1711.10040, 1509.03547 및
Torres-Jimenez 계열)에서 t=3~4, v=2~4 중간 k의 최선 상한 표를 만들어 `research/covarr/bounds.tsv`로
커밋하고, 그 표를 기준으로 coset·symbol-group 탐색을 돌려 실제로 더 작은 배열을 찾으면 인증서와 함께
`records.toml`에 올린다. 못 찾으면 비교한 인스턴스와 차이를 기록한다.

### G4. 배포 (스레드 + 결정 필요)

- 전 크레이트 `publish = false`.
- crates.io에 이미 있는 이름 17개: base32, base85, cbor, checksum, codeowners, fastdate, fnv, gitconfig,
  httpdate, imgref, jsonguard, punycode, purl, shlex, sortnet, spdx, uritemplate.
- keywords/categories 없는 크레이트 18개: b64strict, cronspec, csvguard, dataurlguard, dockerguard,
  dotenv-canon, fastdate, hclguard, ignorespec, k8squantity, k8squantity-ffi, mimeguard, multiguard,
  patchguard, sortnet, tarsync, tomlguard, urlguard.
- 미리 빌드한 바이너리 없음. 지금은 `cargo install --git`만 가능(루트 README에 적어 둠).
- 2026-12-10 재조회(`python3 scripts/release.py names`, 크레이트 149개): 점유 30개. 위 17개에 chatlog, checkdigit, kanon,
  lockdiff, mdparse, ooxml, pdfmerge, pdftext, proctor, renamer, satkit, secretscan, unorm이 더해졌다.

결정 필요: crates.io 게시는 되돌릴 수 없으므로 이름 체계(예: 공통 접두사)와 게시 여부는 사용자가
정한다. 스레드가 결정 없이 할 수 있는 일: 메타데이터 보강, `cargo publish --dry-run` 전수 통과,
태그 푸시 시 linux/macOS/windows 바이너리를 만드는 릴리스 워크플로(게시 단계는 수동 승인).

**준비 완료 (2026-12-09, [RELEASING.md](RELEASING.md))**

- 56개 크레이트 전부 keywords·categories·`homepage` 보강, covarr의 crates.io 규칙 위반 키워드
  (`combinatorial-testing`, 21자) 수정, k8squantity-ffi 경로 의존성에 `version` 추가.
- 루트 `LICENSE-MIT`·`LICENSE-APACHE`(선언만 있고 본문이 없었다)와 크레이트별 링크.
- `make publish-check`: 매니페스트 린트 + 잠금을 뺀 복사본에서 `cargo publish --dry-run --workspace`.
  56개 전부 통과, 최대 압축본 tarsync 6.06 MiB(한도 10 MiB).
- `.github/workflows/release.yml`: 태그 `v*` 푸시 시 5개 타깃(Linux x86_64/arm64 musl 정적,
  macOS arm64/x86_64, Windows x86_64)에서 55개 바이너리 빌드·스모크 실행, 타깃별 압축 파일 +
  `SHA256SUMS`로 **릴리스 초안** 생성(공개는 사람이 Publish).
- 남은 결정: crates.io 게시 여부와 이름(점유 30개), G9의 중복 코덱 처리, 첫 태그(`v0.1.0`) 시점.
  `publish = false` 잠금은 결정 전까지 유지.

### G5. CLI 사용성 (수정됨)

바이너리 113개 전부(proofkit, 나중에 합류한 hanenc·zipkit·csvfix·satkit·seatplan 등 포함)가 [CLI.md](CLI.md)의 규칙을 따른다: `-h`/`--help`는 어디에 있든 사용법을
쓰고 종료 0, `-V`/`--version`은 `<바이너리> <버전>`, 모르는 옵션과 인자 부족은 종료 2와 `Try '<도구> --help'.`,
인자 없이 터미널에서 실행하면 사용법을 표준오류에 쓰고 종료 2, `--json`은 입력마다 `{"input","ok",...}` 한 줄,
finding은 `{"rule":"<도구>/<이름>","severity":"low|medium|high","message"}`. 공통 코드는 `scripts/cli_std.rs`
한 파일을 크레이트마다 복사해 외부 의존성 0을 지킨다. `make cli`(`scripts/cli-conformance.py`)가 바이너리마다
열린 파이프·터미널·`/dev/null` 표준입력으로 이 규칙을 5초 제한 안에서 확인하고, `--json` 도구 62개와 proofkit에는
따옴표·제어 문자·U+2028이 섞인 값을 넣어 JSON Lines가 깨지지 않는지 본다. 처음 실행했을 때 56개 중 통과 0개
(`--help`에서 멈춤 17개, 터미널에서 입력을 기다림 12개), 지금 113/113. CI `cli` 잡이 PR마다 돌리므로 새 바이너리도 이 규칙을 지켜야 병합된다. 통일 이후 들어온 도구 15개(csvfix, sheetmerge, tablediff, zipfix 등)의 `--json`도 같은 `input`·`ok`·`findings` 앞머리로 맞췄고, `--help`에 `--json`이 있는데 검사 사례가 없는 바이너리는 `make cli`가 실패한다(예외는 CLI.md에 이유와 함께). 그 뒤 들어온 wdiff·sheetdiff·img2pdf·stampcut·inkmask·sheetform도 맞춰 남은 도구가 없다. 스크립트에 영향이
있는 동작 변경(cronspec 종료 코드, dockerguard·hclguard JSON Lines 등)은 CLI.md 마지막 절에 모았다.

처음 감사 때 기록:


54개 바이너리에 `--help`와 `--version`을 `</dev/null`로 돌린 결과:

| 동작 | 개수 | 바이너리 |
|---|---|---|
| `--help`에 사용법 출력, 종료 0 | 15 | b64strict, csvguard, dataurlguard, dotenv-canon, gitconfig, hclguard, idnaguard, ignorespec, ipresolve, k8sq, mimeguard, multiguard, patchguard, tomlguard, urlguard |
| `--help`를 입력 데이터로 처리(조용히 빈 출력 또는 "INVALID") | 11 | ecfg, httpdate, ipcanon, maildate, mimeword, purl, spdx, uritemplate, verdiff, jcs, uriref |
| "unknown command" 또는 사용법과 함께 종료 1~2 | 28 | 나머지 |
| `--version` 지원 | 3 | dotenv-canon, hclguard, patchguard |

터미널에서 `fnv --help`를 치면 `--help`를 변형 이름으로 받고 표준입력을 기다리며 멈춘다. 브리프: 모든 바이너리가
`--help`/`-h`(사용법, 종료 0), `--version`(크레이트 버전)을 처리하고, 표준입력이 터미널이면 사용법을
출력하며, 잘못된 인자에는 종료 코드 2를 쓰게 한다. 테스트는 바이너리 전부에 `--help`를 `</dev/null`로
돌려 5초 안에 종료 0을 확인하는 스크립트 하나. 진행 중인 proofkit 통합 CLI가 같은 엔진을 감싸므로
옵션 이름과 출력 형식을 맞춘다.

### G6. sortnet 기록 (스레드, 장시간)

`research/sortnet/RESULTS.md`: n=29~32 깊이 13 미발견, 예산 안에 답이 안 나온 공간 5건. 같은 문서 6절의
다음 시도(6층 후보를 묶어 좁힌 8층 SAT 인스턴스, 앞 몇 층을 대칭으로 고정한 비대칭 완성,
Wang식 전수 접두부 풀)를 실행하고 결과(발견 또는 조건부 음성)를 RESULTS.md에 추가한다.
성공 확률이 낮으므로 G3 이후에 둔다.

2차 시도(2026-12-09, RESULTS.md 8절): 세 가지를 모두 돌렸다(`--merge-last`, `--sym-layers`, 16+14
부분 접두부 384조합). 기록은 없다. 탐욕 6층 접두부는 출력 약 1,000개를 넘으면 완성이 없는데(n=26·28 보정),
n=30 최소가 1,693개라 이 계열은 닿지 않는다. 대신 6층까지 SAT에 맡기면(5층 + SAT 8층) n=28이
출력 1,607개짜리 6층으로 풀려, 출력 수가 지표가 아님을 확인했다. 다음은 n=30·32 5층 + 8층 장시간 실행이다.

2차 시도 마무리(2026-12-09, RESULTS.md 8.8~8.11절): n=30 실행 6개와 n=32 실행 1개에 약 15 CPU시간을 썼고
답은 없었다(TIMEOUT, 해 없음의 증거 아님). 큐브 분할, 양방향 절, 반례 유도 풀이(`cegar.py`)는 보정에서 모두
느렸고, CaDiCaL SAT 지향 설정은 중앙값으로 빠르지만 시드 편차가 커서 시드 포트폴리오가 맞다. n=32는 공통 거울 쌍을
고정하면 n=30과 같은 크기(292만 절)이고 해 하나로 n=29~32 네 기록을 준다. 재개는
`batch.py research/sortnet/results/portfolio.tsv --jobs 4`(4코어 약 12시간 한 바퀴).

### G7. medianet 3x3 u8 (스레드)

README 표에서 OpenCV `medianBlur` 대비 3x3 `u8`만 0.74배였다. 3x3 전용 경로(열 정렬 재사용 폭 확대,
AVX-512 바이트 min/max, 행 2개 동시 처리)를 시도해 1.0배 이상을 목표로 하고, 커널은 기존대로
`.mm` 파일 + 0-1 전수 검증으로 만든다.

**결과 (수정됨).** 예전 표는 프로세스를 따로 띄워 잰 값이었다. 같은 프로세스에서 같은 numpy 배열로
번갈아 재는 `research/medianet/bench/interleaved.py`를 만들어 다시 재니 예전 코드는 3x3 세 타입 모두
열세였다(u8 약 1.0배, u16 0.66배, f32 0.71배). 원인은 연산 수가 아니라 메모리 왕복이었다(행을 링
버퍼로 복사, u8은 정렬된 열을 버퍼에 저장 후 다시 읽음).

새 3x3 경로(`crates/medianet/src/x86.rs`, AVX-512·AVX2, 7개 픽셀 타입 전부)는 한 벡터의 세 열을
레지스터에서 `sort3`로 정렬하고, 이웃 열은 앞뒤 벡터와의 1픽셀 시프트(`valignq`+`vpalignr` 등)로 만든
뒤 `sel3x3`를 돌려 바로 저장한다. 중간 버퍼가 없고, 두 행 아래 원본 행을 소프트웨어 프리페치한다.
커널은 같은 `.mm` 파일에서 `build.rs`가 레지스터 전용 매크로로도 생성하므로 0-1 전수 증명이 그대로
적용된다. 행 2개가 가운데 열 정렬을 공유하는 방식은 Adams 특허(US 11,756,175) 회피를 위해 쓰지 않았다.

4096² 한 스레드, 7라운드 교차 측정의 라운드별 비율 중앙값(AVX-512 / AVX2): 3x3 u8 1.74 / 1.66,
u16 1.26 / 1.19, f32 1.07 / 1.08. 640x480 1.87·1.71·1.53, 1080p 1.34·1.34·1.27, 4K 1.53·1.42·1.22.
u8·u16 출력은 OpenCV와 바이트 단위로 같다. `Method::Auto`는 이제 모든 창 크기·타입에서 분리형을 쓴다.
게이트에 3x3 폭 1~200 전수와 5,000까지의 넓은 행, 멀티스레드 동일성(u8·u16) 테스트를 추가했다.

L2(2 MB)를 넘는 이미지는 이 VM에서 다른 테넌트와 메모리 대역폭을 나눠 써서 세션마다 비율이 흔들린다
(프리페치 전 1080p u8 0.9~1.6배).

**5x5 `f32` AVX2 (OP-03, 수정됨).** 남아 있던 열세 0.90배는 OpenCV의 AVX-512 경로와 비교한 값이었다.
OpenCV 5.1은 이 CPU에서 `medianBlur`를 AVX-512로 돌린다(`OPENCV_CPU_DISABLE=AVX512-SKX,AVX512-CLX`로
끄면 5x5 f32 431 -> 270 Mpix/s; 밑줄 표기 `AVX512_SKX`는 무시돼 예전엔 "AVX-512 경로 없음"으로 잘못 봤다).
그래도 목표는 OpenCV 최고 경로 기준으로 두고 고쳤다. x86 5x5 행은 이제 1 KiB 띠의 열 정렬을 L1의 순위
행 5개에 두고 `sel5x5`가 비정렬 로드(min/max 메모리 피연산자로 접힘)로 읽는다: 스필 0, 셔플 0, 벡터당
명령 약 260 -> 161. 3x3처럼 레지스터에 들고 가는 방식은 스필 34회로 0.99배, 프리페치는 5x5에서 7~12%
손해였다. 4096² 7라운드 중앙값: AVX2 1.19배(OpenCV 기본=AVX-512 대비, 세션 2개는
`research/medianet/RESULTS.md` 4.3), OpenCV AVX2 대비 1.90배, AVX-512 1.50배. 7개 픽셀 타입·두 ISA 모두
예전 블록 경로보다 8~41% 빨라 타입별 분기는 없다.

### G8. httpguard 통합 (수정됨)

PROGRESS.md는 guard 계열을 하나의 `httpguard`로 묶는 것을 다음 단계로 적었지만 착수 흔적이 없었다. 별도 크레이트
대신 proofkit이 흡수했다(PR #116: ip, domain, cookie, content-type, data-url을 `check`에 추가). 남은 것은 요청 하나를
통째로 보는 `http` 검사이고 G33에 있다.

### G9. 코덱·해시 크레이트의 차별점 (결정 필요)

37~50차 크레이트 다수는 crates.io의 무의존 크레이트와 기능이 겹친다. 차별점(레퍼런스와 바이트 단위
일치, 비정규형 거부)은 실제로 있지만 README에 "기존 X 대신 이것을 쓸 이유" 절이 없다. 선택지:
README마다 비교 절을 추가하거나, 하나의 `codecs` 크레이트로 합치거나, proofkit 안의 내부 엔진으로만
둔다. G4 이름 결정과 함께 정하면 된다.

### G10. tarsync 형식 검증 (수정됨)

README 54행: "This is a tested claim, not a proof." 정규 해석 술어를 순수 함수로 분리하고, 헤더 체인
길이·필드 값이 유계인 공간에서 술어 통과 입력이 6개 리더 모델과 같은 멤버 목록을 낸다는 것을
전수 또는 SAT로 확인하는 검증기를 추가한다.

**결과 (수정됨).** 술어는 이미 `verify_with(.., Policy::AMBIGUITY_ONLY)`라는 순수 함수였으므로 리더 쪽을
모델로 만들었다. `crates/tarsync/tests/models/`에 6개 리더(GNU tar 1.35 Ubuntu 빌드, CPython 3.13,
Go 1.24.7, tar-rs 0.4.46, node-tar 7.5.24·8.1.5)를 소스에서 옮긴 실행 모델을 두고, 기록된 30,935개
아카이브의 실제 리더 판정 185,610개를 전부 재현해야 통과하는 충실도 게이트를 붙였다. 유계 공간 B
(`tests/common/bounded.rs`, 22개 곱공간의 합, 183,014개)를 전수로 돌려 tarsync가 통과시킨 아카이브는
6개 모델이 모두 tarsync와 같은 멤버 목록을 내야 한다(`tests/bounded.rs`, 약 2초, `make verify`).
`make verify-full`은 같은 통과 아카이브 42,517개를 실제 리더 6종에 돌려 tarsync·모델과 모두 일치함을
확인한다(255,102회, 차이 0).

첫 실행에서 무작위 차분이 한 번도 만들지 않은 구멍 6종이 나왔다(uid/gid 2^32 이상, base-256 값
2^53 이상, 공백으로 시작하는 pax 키, 종결자 없는 8자리 체크섬, 압축 매직으로 시작하는 v7 첫 헤더,
뒤에 멤버 없는 전역 헤더). 규칙 S06·M09를 추가하고 H03·X01·X10을 강화해 닫았다. 8자리 체크섬은 실제
Debian 아카이브 2개(ocaml-lwt-dllist, ocaml-magic-mime)에도 있었고 node-tar는 이를 빈 목록으로 읽는다.
이전 tarsync는 둘 다 통과시켰다.

2차 확장(확장 헤더 자체 필드, pax 키 쌍, 장치 번호, mode×타입, 멤버 간 관계, 긴 이름, ustar 분할,
확장 데이터 크기)에서 7번째 구멍이 나왔다. 이름 필드가 빈 확장 헤더와 링크명이 있는 L/K 헤더를
node-tar 7이 무효로 버려 그 헤더가 실어 나르던 경로가 사라진다. M01·M05를 넓혀 닫았다.

3차 확장(특이 이름 32종, 장치·하드링크·FIFO에 pax 키 40×32, 확장 헤더 4개 연쇄, 확장 헤더와 멤버의
magic 조합)은 새 구멍 없이
통과했다. 대신 오라클 하네스의 결함 하나가 드러났다. `run.py`가 출력 줄을 `str.splitlines`로 나눠
node-tar 오라클이 그대로 내보낸 U+2028·U+0085에서 JSON이 끊겼다. `\n`으로만 나누도록 고쳤다.

4차: 모델은 초당 약 45,000개를 읽으므로 기록용 무작위 생성기를 모델로 대량 검사했다(`make model-fresh`,
`examples/bounded.rs random`). 새 시드 1,000만 개 중 반례 1개가 나왔고 실제 리더로 확인됐다. 링크 멤버의
헤더 링크명 칸이 비어 있고 대상이 pax `linkpath`나 K로만 주어지면, node-tar 7은 pax·K를 적용한 뒤에 헤더
칸을 다시 읽어 링크를 무효로 버리고, 대기 중이던 긴 이름·대상을 다음 멤버에 붙인다. M06을 넓혀 닫고
이 경우를 B에 `link-sources` 공간으로 넣었다. 수정 후 1,000만 개 반례 0. 빠른 게이트에 10만 개 조각을 넣었다.
이어서 2,000만 개를 더 돌려 반례 1개를 찾았다. 크기 칸이 `000000000\0 \0`처럼 NUL 뒤에 공백이 있으면 node-tar 8은
"invalid size"로 아카이브 전체를 거부한다(크기 칸만 공백·숫자·공백·NUL 순서를 엄격히 본다). H03을 넓혀 닫고 숫자
칸 인코딩에 "숫자, NUL, 공백"을 추가해 B에 넣었다(183,014개). 수정 후 3,000만 개 반례 0.

남은 것: B 밖은 여전히 차분 실행과 규칙의 보수성에 기댄다. B를 넓힐 때마다 모델 검사(초 단위)와
실제 리더 재검(`make bounded`)이 같이 돈다.

### G19. 성능 게이트의 기계 의존성 (수정됨)

CI를 켠 뒤 main 실행 두 번에서 fastdate만 실패했다. `RFC 3339 parse <= 14 ns`가 개발 컨테이너(Xeon 2.3 GHz)
기준 절대값이었고, GitHub 러너는 기준 알고리즘(Hinnant `civil_from_days`)까지 포함해 전부 약 1.45배 느려
14.4~15.8 ns가 나왔다. 게이트를 같은 실행에서 잰 Hinnant 시간 대비 비율(포맷 1.35배, 파싱 2.4배 이하)로
바꿔 예전과 같은 여유를 유지했다(개발 컨테이너 0.61배/1.72배, 러너 0.62배/1.70~1.76배). sortnet(5배),
idnaguard·medianet 성능 게이트는 이미 비율이거나 러너에서 통과했다.

### G16~G18. proofkit 통합 중 발견한 엔진 빈틈 (수정됨)

proofkit(통합 CLI·MCP)이 엔진을 묶다가 찾았다.

- **G16 verdiff post 표기**: `verdiff::pep440::parse`를 새로 넣었다. packaging의 정규식 캡처(epoch, release,
  pre, post, dev, local)를 같은 순서로 재현하고 정규형(`str(Version)`)을 출력한다. `hazards`는 이제 "SemVer는
  프리릴리스, PEP 440은 자기 릴리스보다 뒤(post)"인 모든 표기를 잡는다(`-post.1`, `-post1`, `-post`,
  `-rev1`, `-r1`, `-1.dev`). 코퍼스 1,176건의 정규형과 무작위 40만 건을 packaging 26.3과 대조해 0 불일치.
- **G17 Go `v` 접두사**: `accepts(Go, s)`는 `s`가 `v`로 시작하면 그대로, 아니면 `v`를 붙여 판정한다. 오라클
  (`govalid.go`)도 같은 규칙으로 바꿔 코퍼스를 다시 만들었고, 바뀐 행은 `v`로 시작하는 19행뿐이다. 새 행을
  추가하다 node-semver 7.8.6이 대문자 `V` 접두사를 거부하는데 verdiff는 받아들이던 버그도 찾아 고쳤다.
- **G18 spdx 중위 정규형**: `Expr::infix()` / `spdx::infix()`와 CLI `--infix`. 연산자 대문자, 공백 하나, 트리에
  필요한 괄호만 쓴다. 코퍼스의 유효 식 3,785개와 무작위 트리 20만 개가 같은 트리로 되돌아오고, 괄호를 하나라도
  빼면 트리가 바뀐다. npm spdx-expression-parse 5.0.0에 3만 3,785개를 넣어 같은 AST를 확인했다.

### G20~G23. 적대적 입력 내구성 (수정됨)

proofkit의 내구 시험(큰 입력·깊은 중첩)에서 나온 결함과, 그 수정 중 같은 방법으로 더 찾은 것이다.

- **G20 tomlguard**: 배열·인라인 테이블만 `MAX_NESTING`(256)으로 막고 있었고, `a.a.a…` 키·`[a.a…]` 헤더·
  인라인 테이블 안의 점 키는 단계마다 재귀가 한 번씩 늘었다. 이제 헤더 단계 + 키 단계 + 배열·인라인 중첩을
  합쳐 256을 넘으면 `ErrorKind::TooDeep`이다. 10만 단계 키 6가지 위치가 전부 오류로 끝나고, 한도 정확히
  256인 문서 5종이 1 MiB 스택(Windows 주 스레드, WebAssembly)에서 파싱·lint·JSON 출력·다운그레이드된다.
- **G21 dotenv-canon 주석 줄**: godotenv·compose 모델의 `getStatementStart`가 주석 줄마다 재귀했다(Go 원본의
  구조 그대로). 반복문으로 바꿨다.
- **G22 dotenv-canon 시간 제곱**: compose 모델은 중첩 기본값을 한 단계씩 따라가며 남은 값을 매번 다시 읽는다.
  `${NAME:-…}`류 참조가 256개 이상인 값은 일하기 전에 "interpolation too deep to model" 적재 오류로 거부한다
  (255개는 그대로 모델링, 실제 파일은 한 자릿수). 같은 시험을 6개 모델 전부로 넓히자 npm 모델(정규식 엔진이
  실패한 시작 위치마다 메모를 버려 빈 줄 20만 개에서 수 분)과 python 모델(닫히지 않은 `${`마다 값 끝까지
  다시 읽음)이 더 걸렸다. 정규식 엔진은 실패한 시작 위치의 메모를 다음 위치에 넘기고(결과가 시작 위치와
  무관함을 무작위 2만 건 × 패턴 2개로 대조), python 모델은 앞으로만 움직이는 스캔으로 바꿨다. 이제 적대적 입력
  19종 × 20만 회가 1 MiB 스택에서 6개 모델·`check`·`parse`·`format` 전부 합쳐 약 3초에 끝난다
  (`tests/hostile.rs`). 9만 1,364개 코퍼스의 오라클 다이제스트는 그대로다.
- **G23 csvguard 메모리**: `lint`는 라이브러리 API로 리더 결과를 돌려주므로 그대로 두고, 차이만 계산하는
  `lint_summary`를 추가해 CLI가 쓰게 했다. RFC 표는 파싱된 문서에서 필요할 때 읽고, 리더 결과는 비교 즉시
  버린다. 한 바이트 필드 4 MiB에서 할당 최고치 612 MB → 137 MB(입력 바이트당 146 B → 33 B), CLI RSS
  1,168 MB → 206 MB. 출력은 바이트 단위로 같고, 무작위 입력 2만 건과 코퍼스 16개 중 1개(2만 6건) × 2 프로필에서
  `lint`와 같은 결과다. 리더 모델 자체를 행 단위 스트리밍으로 바꾸면 더 줄지만 8개 모델을 다시 짜야 해서 하지 않았다.

### G26~G28. 중첩 깊이와 큰 객체 (수정됨)

proofkit에 `check email`을 넣으며 한 내구 시험과, 같은 시험을 JSON 엔진으로 넓혀 찾은 것이다.

- **G26 emailguard**: 재귀는 두 곳이었다. `rfc5322`의 주석 파서(`(((…`)와 Python 모델의 `getcomment`·그룹
  (`a:a:a:…`). 주석 파서는 열린 주석을 목록에 두는 반복문으로 바꿨다. Python 모델은 원본이 재귀라서 한도를
  실측했다. CPython 3.13.18(재귀 한도 1,000)에서 `parseaddr`는 스크립트 맨 위에서 불러도 주석 497겹, 그룹
  992겹에서 `RecursionError`를 낸다(CVE-2023-36632로 공개된 동작). 모델은 주석과 그룹 각각 100겹까지 CPython과
  같은 답을 내고(실측 205건, `tests/data/nesting-record.tsv`), 그 밖은 `Reading::Unmodeled`다. `desync`는
  파서 모델이 읽지 못한 주소를 "일치"로 보고하지 않고 `emailguard/parser-not-modeled`(exit 1)로 알린다. 이제
  적대적 입력 2,755종 × 20만 회가 64 KiB 스택에서 끝나고 시간은 선형이다(100만 회 반복 약 2초). CLI 길이
  상한은 넣지 않았다. 원인이 없어졌고, RFC의 길이 한도는 `check`가 이미 보고하며, 상한은 거부 사유만 하나
  늘린다. `%` 주소 해킹의 근거는 RFC 5321 부록 C가 아니라 RFC 1123 5.2.16절로 고쳤다.
- **G27 jsonguard**: `hazards()`의 관대한 스캐너를 열린 배열·객체를 바이트 하나씩 목록에 두는 반복문으로
  바꿨다. 옛 구현과 무작위 문서 200만 건에서 결과가 같고, 100만 단계 문서 11종이 256 KiB 스택에서 끝난다.
  깊이 자체도 불일치였다. 실측(`research/round17/json/nesting_*`, 5가지 모양 × 10가지 깊이와 한도 탐색):
  CPython 3.13.18은 9,998단계까지 읽고 9,999단계부터 `RecursionError`, Go 1.24.7은 10,000단계까지 읽고
  10,001단계부터 "exceeded max depth", Node 22.23.5는 시도한 1,048,576단계까지 전부 읽는다. 그래서 9,998단계를
  넘는 문서에 `Hazard::DeepNesting`을 내고, `nesting()`으로 깊이를 알려 준다. 기록은 `make verify-full`의
  oracle-drift가 세 파서로 다시 만들어 비교한다. 고정 버전 밖의 실측: CPython 3.12.3은 9,997단계, 3.11.18은
  995단계(3.11까지는 인터프리터 재귀 한도 1,000에서 호출 깊이를 뺀 만큼), Windows의 3.13은 C 재귀 한도가
  3,000이다. 이 값들은 검출기에 넣지 않고 README에 적었다. 엄격 파서의 한도는 "동시에 열린 배열·객체 128개"로
  정확히 세게 고쳤다(전에는 값 단위로 세어 빈 배열 129겹이 통과했다).
- **G28 jcs**: 파서·출력·소멸자가 전부 단계마다 재귀라서 `[` 수십만 개에 스택이 넘쳤다. `MAX_DEPTH` 128과
  `Error::TooDeep`을 넣었다(500만 괄호 입력이 256 KiB 스택에서 오류로 끝남). 객체는 새 키마다 앞의 멤버를
  전부 비교해서, 키 20만 개가 두 번씩 나오는 40만 멤버 객체에 106초가 걸렸다. 멤버가 32개를 넘으면 색인을
  만들어 0.2초다(`mcpserve`가 32 MiB까지의 MCP 메시지를 이 파서로 읽는다). 마지막으로 `canonicalize`가
  `{"a":1,"a":2}`를 `{"a":2}`로 말없이 정규화하던 것을 `Error::DuplicateName`으로 거부한다. RFC 8785는 I-JSON을
  입력으로 하고(3.1절, 이름 중복 금지) 서명 검증 전에 I-JSON 여부를 확인하라고 한다(5절). 숫자 범위 밖
  (`1e999`)과 짝 없는 서러게이트는 전부터 거부했는데 오류가 "JSON 아님" 하나였다. `NotADouble`,
  `LoneSurrogate`로 나눴다. `parse`는 그대로 마지막 값을 취한다(`JSON.parse`와 같음).

### G29. JSON의 바이트 단계 (열림)

jsonguard의 오라클은 문서를 문자열로 넘긴다(`research/round17/json/cases.json`). 실제 서비스는 바이트를
받고, 바이트를 글자로 바꾸는 방식이 리더마다 다르다. `research/round17/json/bytes`로 잰 결과(문서 70개를
읽는 방법 8가지로 읽음, `crates/jsonguard/tests/data/bytes-record.tsv`, CPython 3.13.18 / Go 1.24.7 / Node 22.23.5):

| 문서 | Go `Unmarshal` | Python `json.loads(bytes)` | Node `JSON.parse(buffer)` | Node `Response.json()` |
|---|---|---|---|---|
| UTF-8 BOM + `{"a":1}` | 거부 | **읽음** | 거부 | **읽음** |
| UTF-16, UTF-32(BOM 유무 무관) | 거부 | **읽음** | 거부 | 거부 |
| 문자열 안의 `0xFF` | **U+FFFD로 읽음** | 거부 | **U+FFFD로 읽음** | **U+FFFD로 읽음** |
| 잘린 시퀀스 `E2 82` | U+FFFD 2개 | 거부 | U+FFFD 1개 | U+FFFD 1개 |
| CESU-8 서러게이트 `ED A0 80` | U+FFFD 3개 | **`\ud800`로 읽음** | U+FFFD 3개 | U+FFFD 3개 |
| `{"a":1}` 뒤에 `0xFF` | 거부 | 거부 | 거부 | 거부 |

같은 표에서 Go `json.NewDecoder(r).Decode`는 값 뒤의 쓰레기를 보지 않고 첫 값을 돌려준다(HTTP 핸들러에서
흔한 호출). Node의 `Response.json()`은 BOM 두 개도 읽는다. `hazards()`는 BOM과 UTF-16/32 말고는 이 문서들에 아무것도 내지 않고,
엄격 파서는 전부 거부한다. proofkit은 BOM과 UTF-16/32를 판정하고(`json/byte-order-mark`, `json/utf16-or-utf32`),
잘못된 UTF-8은 `json/not-checked`로 표시해 "문제없음"으로 보이지 않게만 해 두었다.

할 일: (1) 바이트 문서용 오라클(16진 케이스, 리더별 진입점 열)을 고정 버전으로 기록하고 drift 검사에 넣는다:
했음. 리더 열은 Go `Unmarshal`·`Decoder`, Python `json.loads`의 bytes·str, Node `JSON.parse(buffer)`·fatal `TextDecoder`·
`Response.json()`·`require()`이고 `make oracle-drift.jsonguard`가 다시 재서 비교한다. 리더가 갈리는 문서 50개 중
`hazards()`가 아직 표시하지 못하는 것은 `crates/jsonguard/tests/bytes.rs`의 `NOT_FLAGGED_YET`에 있다.
(2) `Hazard`에 BOM(했음: `ByteOrderMark`. BOM 뒤가 JSON인 문서, BOM 두 개는 `Response.json()`만 읽음), UTF-8 아닌
인코딩(했음: `Utf16OrUtf32`. Python `json.detect_encoding`처럼 판단하고 `surrogatepass`로 디코딩해 Python이 읽는
문서), 문자열 안의 잘못된 UTF-8(치환 개수가 Go와 WHATWG 디코더에서 다른 경우 포함)을 추가한다. (3) Go `Decoder`의
뒤따르는 데이터는 리더 모델 열을 하나 더 두는 문제라 따로 판단한다.
(4) proofkit `check json`과 `scan`의 `json/not-checked`를 실제 판정으로 바꾼다: BOM과 UTF-16/32는 했음, 잘못된
UTF-8은 (2) 다음.

### G30. dotenv-canon·composespec: 변수 치환 폭발과 남은 제곱 경로 (수정됨)

proofkit의 큰 입력 탐색(값 16종·파일 7종, 모양 약 1만 가지를 크기 상한까지)에서 나왔고, 고치는 중에 같은
방법으로 두 가지를 더 찾았다.

- **치환 폭발**: 값이 앞 줄의 값을 몇 번이든 참조할 수 있어 줄마다 크기가 곱해진다. `V0=aaaaaaaaaa` 뒤에
  `V1=${V0}`×10, `V2=${V1}`×10 … 식으로 7줄을 쌓은 392바이트 파일을 고정 버전의 실제 로더에 넣어 쟀다:
  python-dotenv 1.2초, godotenv 1.9초, compose-go 2.1초, dotenvy 1.4초에 각각 1억 바이트짜리 값을 만든다
  (npm dotenv와 Node는 치환을 하지 않아 50바이트 그대로). 8줄(446바이트)이면 1 GB다. 모델도 같은 일을 해서
  8줄 파일에 `dotenv-canon lint`와 proofkit `scan`은 메모리 할당 실패로 죽었고(exit 134), composespec은
  4.6초에 3.3 GB를 쓰고서야 답했다(한 줄 더면 열 배). 긴 값 하나를 줄마다 다시 참조하는 모양(사슬 없이)도
  같은 결과다.
  이제 한 파일의 참조가 가져오는 값이 합쳐 1 MiB(`dialect::MAX_EXPANSION`, 리눅스가 변수 하나로 넘겨주는
  128 KiB보다 크다)를 넘으면 모델이 멈추고 "expansion too large to model"을 낸다. 한도는 바이트 단위로
  정확하다(1 MiB는 모델링, 1바이트 더는 거부). compose 모델은 값을 덧붙이지 않고 검사만 하는 `${V:+x}`도
  값을 복사하므로 가져온 순간에 센다.
- **모델 한계는 로더의 답이 아니다**: 한계에서 멈춘 적재는 `Loaded::beyond_model()`로 구분되고, `lint`는
  "X fails"가 아니라 "X is not modelled on this file"이라고 쓴다. 비교(`disagreement`)에서도 그 로더는 빠진다.
  전에는 빈 변수 목록이 "(not set)"으로 비교에 들어가, 따라가지 않은 로더가 아무것도 설정하지 않는다고
  말하는 셈이었다.
- **godotenv 모델의 제곱 시간 2곳**: Go 원본대로 문장마다 키의 끝(`=`·`:`)을 찾는데, 줄 끝이 `\r`뿐이고
  `=`가 없는 파일(`0\r0\r…`: `\r`이 키에서는 공백, 값에서는 줄 끝)에서는 문장마다 파일 끝까지 걸었다
  (64 KiB에 1.8초, 800 KB는 2분 넘게). `export` 뒤 공백 검사(`bytes.IndexFunc(...) == 0`)도 다음 공백을
  파일 전체에서 찾았다(`exportA=1` 줄 반복 256 KiB에 14초). 앞 문장이 "여기서 끝까지 키 끝이 없다"고
  확인한 위치를 기억하고, 공백 검사는 첫 룬만 보게 했다. 답은 같고(아래 대조) 800 KB에 0.08초, 2 MB에
  0.05초다.
- **compose 모델의 중첩 × 길이**: 깊이 한도(256)는 있었지만 단계마다 값의 나머지를 다시 읽고 그 사본을
  아래 단계가 끝날 때까지 들고 있어서, 255단이 1 MiB 글을 감싸면 8.6초에 4.4 GB를 썼다(4 MiB면 메모리 부족).
  중첩 호출이 다시 읽는 글자 수를 같은 1 MiB 한도에서 차감하고, 다 쓰면 "interpolation too deep to
  model"로 멈춘다. 같은 파일이 0.07초·49 MB에 끝난다.
- **composespec**: 보간기가 호출마다 따로 한도를 가지면 compose 파일의 문자열 수만큼 곱해지므로,
  `Interpolator::with_allowance`로 프로젝트 전체(`.env`, `env_file`, 모든 문자열)에 16 MiB 한도 하나를 건다.
  넘으면 `ErrorKind::Unsupported`("docker compose에는 이런 한도가 없다")이고 결과는 내지 않는다. 깊이 한도도
  같은 방식으로 바꿨다. 전에는 "template nesting too deep"이 docker compose의 설정 오류(`Config`)처럼
  보고됐는데, 그건 compose가 아니라 모델의 한계다.
- **검증**: 수정 전후 코드로 무작위 파일 500만 개 × 모델 6개의 결과(변수·값·오류 문구) 다이제스트가 같다.
  실제 로더 6종을 다시 빌드해 새 모양(`\r`, `export`, 참조) 위주의 파일 6만 개를 대조했고 불일치 0이다
  (Node의 배열 인덱스 꼴 이름 285개 파일은 실제 환경과 대조했다: `crates/dotenv-canon/FINDINGS.md` 25번).
  코퍼스 9만 1,364개의 기록은 실제 로더 재실행으로 재현되고, 적합성 164건과 정규 파일 6만 8,685개도 실제
  로더 6종에서 불일치 0이다. 적대적 입력 시험은 23종 × 20만 회와 한도 시험 3개로 늘었다(`tests/hostile.rs`).

### G31. csvguard: 한 줄짜리 큰 문서에서 제곱 시간 (수정됨)

proofkit의 큰 입력 탐색에서 나왔다. 고친 뒤 두 토큰·세 토큰 조합 약 2만 1천 모양을 크기를 키워 가며 다시
쟀고, 선형을 넘는 모양은 남지 않았다.

- **papaparse 모델**: papaparse 원본대로 따옴표 필드가 끝날 때마다 다음 구분자와 다음 줄바꿈을 `indexOf`로
  다시 찾았는데, 없으면 입력 끝까지 걷는다. 따옴표 필드만 한 줄로 이어진 128 KiB 문서의 `lint`가 4.7초였다
  (지금 0.04초, 2 MiB에 0.6초). 마지막 탐색의 시작 위치와 결과를 기억해 같은 구간을 두 번 걷지 않는다. 답은
  `indexOf`와 같다. 원본도 5.7.0까지 같은 탐색을 했고 그것이 CVE-2026-127056이다(5.7.1에서 수정). 모델은
  리더가 무엇을 읽는지를 옮긴 것이지 비용을 옮긴 것이 아니다. 구분자 추측용 미리보기(10행)가 따옴표 없는
  문서를 끝까지 줄 단위로 나눈 뒤 10행만 쓰던 것도 필요한 행까지만 나누게 했다.
- **pandas 모델**: pandas 3.0의 토크나이저가 같은 줄을 되풀이해 읽는 문서(FINDINGS 2번)를 모델이 바이트
  단위로 따라갔다. 이제 한 바퀴를 기록해 두고 재생한다. 버퍼·행·오류가 바이트 단위 실행과 같다는 것은 무작위
  문서 3,000건으로 게이트가 대조한다. 다시 읽는 양에는 128 MiB 한도를 두었고, 넘으면 오류 종류 `runaway`로
  끝난다. 이것은 pandas의 답이 아니라 모델의 한계다. `Reading::beyond_model()`로 구분되고, `lint`와 `read`
  명령, proofkit `scan`은 "끝까지 따라가지 않았다"고 쓴다. 코퍼스 문서는 전부 한도 안이라 실제 pandas와
  대조한 결과는 하나도 바뀌지 않았다.
- **자체 리더와 검사기**: 문제(issue)마다 그 줄의 처음부터 글자를 세어 열 번호를 구했다. 필드마다 문제가 있는
  한 줄 문서에서 제곱이었다. 줄마다 센 곳을 기억한다.
- **검증**: 수정 전후 코드로 무작위 문서 64만 건(짧은 문서 60만, 긴 문서 4만)의 `parse`·`check`·모델 8개·
  구분자 추측·`lint_summary`·`format` 결과 다이제스트가 같다(긴 문서 중 새 한도를 넘는 23건은 비교에서 뺐다).
  코퍼스 320,062건의 오라클 다이제스트와 적합성 43건은 그대로다. `tests/robust.rs`에 한 줄 2 MiB 세 모양
  (따옴표 필드, 필드마다 문제, 평범한 필드) × `parse`·`check`·모델 8개·`lint_summary`의 선형 시간 시험을
  추가했다. 크기를 두 배로 늘렸을 때 시간이 세 배 미만이어야 한다(제곱이면 네 배). 처음에는 8배 크기에
  24배 미만으로 쟀는데, `parse`는 캐시를 벗어나는 크기에서 바이트당 비용이 세 배라 제곱 항 없이도 22~26배가
  나와 한 번 실패했다. 그래서 둘 다 캐시보다 훨씬 큰 크기(2 MiB, `parse`는 16 MiB)에서 두 배만 비교한다.

### G32. 오라클 핀이 최신 판과 다르게 읽는다 (열림)

G31을 고치며 실제 리더를 다시 설치했다가 알게 됐다. csvguard의 모델은 고정한 버전(README 표)의 실제 리더와
코퍼스 320,062건에서 일치한다. 그런데 그 뒤에 나온 판은 같은 문서를 다르게 읽는다.

| 리더 | 고정 | 최신(2026-12-09) | 코퍼스에서 다르게 읽는 문서 | 적합성 43건 중 |
|---|---|---|---|---|
| papaparse | 5.5.3 | 5.7.1 | 2,316 (delim 1,556, table 313, mutant 439, long 8) | 0 |
| pandas | 3.0.5 | 3.1.2 | 18,498 (short 3,744, table 7,193, mutant 6,369, long 1,189, big 3) | 4 |

- papaparse는 5.5.5에서 구분자 추측이 바뀌었다. `,,;\n;`를 5.5.4까지는 쉼표로 나눠 `[["","",";"],[";"]]`로,
  5.5.5부터는 세미콜론으로 나눠 `[[",,",""],["",""]]`로 읽는다(5.5.3~5.7.1 일곱 판을 차례로 설치해 확인).
- pandas는 3.1.0에서 토크나이저가 바뀌었다(3.0.6은 3.0.5와 같다). 적합성 사례 `cr-space-loop`(FINDINGS 2번,
  262,145행)는 2행으로, `buffer-overflow`는 오류 없이 3행으로 읽고, `nul`과 `text-after-quote-nul`은 NUL을
  값에 그대로 둔다(FINDINGS 6번). 필드 수 검사(3·4번)에 해당하는 코퍼스 문서 둘도 반대로 읽는다.
- 그래서 지금 csvguard는 pandas 3.1 이상, papaparse 5.5.5 이상을 쓰는 사람에게 지난 판의 판독을 보여 주고,
  NUL 규칙(N01)처럼 더는 해당하지 않는 리더를 이름으로 든다. FINDINGS의 pandas 항목도 "3.0까지"라고 써야 맞다.
- `oracle-drift`(G2)는 고정한 버전을 다시 설치해 기록과 비교하므로 이 차이를 볼 수 없다. 오라클을 고정한
  크레이트가 서른 개쯤이라 csvguard만의 일이 아닐 수 있다.
- 할 일: (1) 두 모델을 최신 판으로 옮기고 지난 판은 버전이 붙은 별도 id로 남길지 정한다. (2) 고정한 버전과
  레지스트리의 최신 버전을 나란히 보여 주고, 뒤처진 핀에 대해 코퍼스를 새 판으로 다시 읽어 차이 건수를 내는
  주간 점검을 만든다.
- 결정(2026-12-11): 지난 판 모델은 따로 두지 않는다. `papaparse`·`pandas` id가 최신 판을 뜻하고, 지난 판의
  판독은 git 기록과 FINDINGS 설명으로만 남는다.
- papaparse (2026-12-11): 모델과 핀을 5.7.1로 옮겼다. 5.5.5부터는 필드 수가 가장 고른(delta가 가장 작은)
  구분자가 이기고, 평균 필드 수는 delta가 같을 때만 본다. 5.5.4까지는 평균도 올려야 이겼다. 실제 5.7.1이
  코퍼스 320,062건 기록과 적합성 43건을 그대로 내고, 6글자 이하 이식 문서 230,567건(전에는 230,591건; 새
  추측으로 P01에 걸리는 24건이 빠졌다)과 `fmt` 출력 10,000건을 실제 리더 8개가 모두 표대로 읽는다. 5.5.4에서
  5.7.1 사이의 다른 변경(헤더 BOM, `unparse`, 내려받기 시간 제한, 탐색 캐시)은 설정 없는 `Papa.parse(text)`의
  판독을 바꾸지 않는다.
- pandas (2026-12-18): 모델과 핀을 3.1.2로 옮겼다. 3.1의 토크나이저(C++로 다시 씀)는 공백으로 시작한 줄에서
  그 줄의 처음(마지막 `\n`이나 `\r` 다음)보다 앞으로 되돌아가지 않고, 값의 NUL을 그대로 두고, 둘째 행부터 모든
  행을 첫 행의 필드 수에 맞춘다(많으면 오류, 적으면 빈 문자열로 채움). 그래서 모델을 버퍼와 되풀이 읽기가 없는
  상태 기계로 다시 썼고, 실제 3.1.2와 코퍼스 320,062건이 모두 같다. 핀은
  `research/csvguard/oracles/python/requirements.txt`(pandas와 휠 셋)에 두고 `oracles/build.sh`가 그 판만 설치하며,
  `oracle.py`는 다른 판을 거부한다. 고정 리더 8개가 NUL을 모두 같게 읽게 되어 규칙 N01을 없앴다(코드는 다시
  쓰지 않는다). 6글자 이하 이식 문서는 460,557건(엄격 110,998건)으로 늘었고, 실제 리더 8개가 이 문서들과 `fmt`
  출력 10,000건을 모두 표대로 읽는다. 3.1에 새로 생긴 병렬 읽기(경로로 준 5 MB 이상 파일)는 모델에 없다.
- pandas (2026-12-22): 모델이 262,144글자마다 끊던 데이터 덩어리를 실제처럼 262,144바이트마다 끊는다. 그 경계가
  줄 앞의 공백 안에 오면 pandas는 경계 앞의 공백을 잃고, 첫 행의 U+FEFF가 경계에 오면 그 글자를 버린다.
  `check`가 이런 파일을 통과시켜서 규칙 S02를 더했다. 코퍼스는 320,066건이 됐다.

### G33. proofkit: 마무리하며 남긴 일 (열림)

2026-12-10에 proofkit 작업을 닫으며 적는다. 들어간 것은 CLI(PR 110), httpguard 흡수(116), `scan`과 MCP
서버(166), JSON·`sh quote` 수정(324), 엔진 수정 다섯 건(403, 405, 406, 408, 409), 그리고 `check email`·
비밀값 MCP 도구(`find_secrets`, `mask_secrets`)·값 보고서 상한이다.

- **엔진 네 곳의 제곱 시간 (수정됨, G35)**: 큰 입력 탐색(값 16종·파일 7종, 모양 약 1만 가지를 크기
  상한까지)에서 여섯 엔진이 걸렸다. dotenv-canon(G30)과 csvguard(G31)에 이어 dockerguard, hclguard,
  verdiff, idnaguard도 2026-12-10에 고쳤다(PR 412, 413, 414, 416).
- **proofkit 회귀 시험**: "크기 상한에서 시간과 보고서 크기가 입력에 비례한다"를 값 16종·파일 7종 전부에
  대해 게이트로 두는 일. 위 네 엔진이 고쳐져야 통과한다.
- **방어 정리**: 엔진을 고치기 전에 proofkit에 넣어 둔 방어(입력의 크기나 깊이를 먼저 재고, 넘으면
  `<kind>/not-checked`로 보고) 가운데 이제 엔진이 스스로 한계를 보고하는 것은 엔진의 보고를 그대로 쓰도록
  줄일 수 있다. 지금도 보고 내용은 같다.
- **웹 플레이그라운드**: proofkit 명령줄 전체를 WebAssembly 모듈 하나로 빌드해 원본 실행 파일과 같은 답을
  내는 것까지 확인했다(2.9 MB, 압축 1.0 MB). 페이지(값 검사, 파일 검사, 변환 도구, 규칙 설명)와 브라우저
  종단 간 시험은 만들지 않았고, 초안 크레이트는 저장소에 넣지 않았다.
- **깊은 JSON (수정됨, 2026-12-11)**: jsonguard에 `validate`를 넣었다. 엄격 파서와 같은 판정(오류 종류와
  위치까지 같음)을 값을 만들지 않고 내며, 열린 배열·객체를 목록에 두어 깊이 제한도 재귀도 없다. 그 전에
  엄격 파서의 UTF-8 해독기가 F8~FC 바이트를 글자로 받던 버그를 고쳤다(`"\xF8\x90\x80\x80"`이 U+10000).
  proofkit `check json`과 `scan`은 이제 깊이와 관계없이 문서를 비교하고, Go·Python·JavaScript가 모두 읽는
  9,998단계를 넘으면 `json/deep-nesting`(medium: CPython 3.13은 9,999단계부터, Go는 10,001단계부터 거부, Node는
  읽음)을 낸다. CPython 3.14는 상수 대신 남은 스택으로 정한다(스택 8 MiB에서 약 4만 단계). 그래서 NaN이 든
  깊은 문서도 읽는 리더가 있는 문서(`DIVERGENT`)다. `json/not-checked`는 잘못된 UTF-8에만 남는다(G29).
  정규형(jcs)과 MCP 메시지 파서는 값을 만들므로 128단계 한도를 그대로 둔다.
- **`canon email` (수정됨, 2026-12-18)**: `check email`이 보고하던 정규형(RFC 5321 Mailbox의 권장 표기,
  도메인은 소문자, 로컬 부분은 쓴 그대로)을 `canon email`과 MCP `canonical_form`으로도 낸다. 라이브러리
  열두 개가 모두 받아 같은 메일함으로 읽는 주소에만 주고, 갈리면 check의 요약과 규칙으로 거절한다
  (`INFO@example.com`은 email-validator가 `info`로 읽어 거절).
- **셸 단어 MCP 도구 (수정됨, 2026-12-18)**: MCP 서버에 `quote_shell_words`(단어 → POSIX 셸 명령줄,
  `sh quote`와 같음)와 `split_shell_words`(명령줄 → 단어, `sh split`과 같음)를 더했다. 요약은 단어를 JSON
  문자열로 보여 백슬래시와 줄바꿈을 구별하고, 구조화된 결과가 정확한 값이다. `skills/shell-quoting`의 1순위
  도구가 이것이다.
- **하지 않은 기능**: 요청 단위 `http` 검사(지금은 값 단위), `scan`이 파일에서 비밀값을 찾는 일, JSON의
  잘못된 UTF-8과 값 뒤에 남은 데이터(G29).
- **리더 모델 갱신**: G32.

### G34. main의 CI가 완주하지 못한다 (열림)

2026-12-10 11시(KST)에 GitHub Actions 기록을 세었다.

| main에서 | 시작 | 취소 | 실패 | 성공 | 대기 |
|---|---|---|---|---|---|
| `verify` | 285 | 280 | 3 | 1 | 1 |
| `lean` | 266 | 265 | 0 | 0 | 1 |

- **취소**: 두 워크플로의 `concurrency`가 `cancel-in-progress: true`라서, main에 다음 PR이 병합되면 돌던 실행이 취소된다.
  병합 간격이 실행 시간보다 짧은 동안은 끝날 수 없다.
- **대기열**: PR 하나가 크레이트마다 잡 하나씩 140개 넘게 만든다. 끝나지 않은 실행이 272개이고, 그중 227개는 이미 main에
  들어간 커밋의 것이라 결과가 필요 없다.
- 한 일: PR은 영향받는 크레이트만 검증한다(PR #273). main은 병합마다 전부 검증한다.
- 할 일: (1) 취소는 PR에만 건다. `release.yml`은 이미
  `cancel-in-progress: ${{ github.event_name == 'pull_request' }}`다. main에서는 돌던 실행이 끝나고 가장 최근 병합만 다음
  차례로 남는다. 같은 파일을 고칠 때 `make layout`도 잡으로 넣는다(지금은 `make verify` 전체를 돌릴 때만 검사한다).
  (2) 끝냄(2026-12-22): 주간 점검의 `pathguard`와 `yamlguard` 잡은 러너의 기본 JDK(25)가 핀(21)과 달라 `UNVERIFIED`로
  끝났다. 이제 `scripts/oracle-drift.sh`가 러너에 함께 깔린 JDK 21(`JAVA_HOME_21_X64`)을 찾아 쓴다. 워크플로는 그대로다.
  (3) 이미 병합된 커밋의 대기 실행을 취소한다. (4) main에서 `verify`와 `lean`이 한 번 끝까지 도는 것을 확인하고
  결과를 아래 "게이트 실측"에 적는다.

### G35. dockerguard·hclguard·verdiff·idnaguard: 큰 입력에서 제곱 시간 (수정됨)

G33의 큰 입력 탐색에서 나온 네 엔진을 2026-12-10에 고쳤다. 넷 다 답은 맞았고 죽지도 않았지만 1 MB가 안 되는
입력 하나에 수 초가 걸렸다. 고칠 때마다 수정 전후 코드에 같은 무작위 입력을 넣어 모든 공개 함수의 결과
다이제스트가 같음을 확인했고, 크기를 두 배로 늘렸을 때 시간이 세 배 미만이어야 하는 시험을 게이트에 넣었다
(제곱이면 네 배).

| 엔진 | 느리던 입력 | 원인 (이 저장소의 코드) | 고친 뒤 | 대조 | PR |
|---|---|---|---|---|---|
| dockerguard | `FROM` 줄만 8만 개(1 MB)의 `lint` 8.9초, 한 `RUN` 줄의 heredoc 4만 개 5.4초, `${a:-...}` 250단 안의 1 MB 단어 2.9초 | `FROM`마다 앞선 단계 전체에서 이름을 다시 찾음, `<<단어`마다 열린 heredoc 전부와 비교, `${...}` 한 단마다 글을 위 단으로 복사 | 0.22초, 0.13초, 0.04초 | 무작위 문서 41만 5천 건, 렉서만 입력 40만 건 × 설정 8가지 | [#413](https://github.com/Perdume/proofworks/pull/413) |
| hclguard | 닫히지 않는 `/*`가 되풀이된 128 KiB의 `lint` 4.1초, 숫자 여럿과 bool 하나인 63 KiB 조건식의 `eval` 13.8초 | `/*`마다 입력 끝까지 `*/`를 찾음. 그 밖에 발견마다 처음부터 센 줄·열, 정렬된 목록에 키 삽입, 속성 선형 탐색, `for` 키 중복 검사, 모든 타입 쌍을 비교한 타입 통합 | 2 MiB에 0.15초, 255 KiB에 0.17초 | 무작위 문서 105,600건(시드 4개) | [#412](https://github.com/Perdume/proofworks/pull/412) |
| verdiff | `1.2.3-` 뒤 숫자 10만 개 4~12초, `!=` 2,000개(16 KB) 4초 | PEP 440 패턴의 대안마다 숫자를 정규화한 글을 만듦, `!=`마다 구간 목록 전체를 새로 만듦, `str()`·`Marker::variables()`의 중복 검사 | 0.007초, 128 KiB에 0.28초 | 공개 함수 결과 2,640만 건 | [#416](https://github.com/Perdume/proofworks/pull/416) |
| idnaguard | `xn--` 뒤 10만 자 레이블의 ToASCII 1.15초, 서로 다른 CJK 5만 자 부호화 13.1초, 결합 문자 5만 개 NFC 5.5초, U+0660 10만 개 CONTEXTO 7.0초 | Punycode 복호기가 코드 포인트마다 출력 중간에 끼워 넣음(RFC 3492 예시 코드의 방식), 부호기·NFC 정렬·CONTEXTO 규칙 A.7~A.9의 반복 탐색 | 0.02~0.2초 | 무작위 입력 62만 건 + 다른 시드 31만 건 | [#414](https://github.com/Perdume/proofworks/pull/414) |

- 남은 것: idnaguard에서 한 글자가 18자로 펼쳐지는 U+FDFA 모양은 `compare`에서 3만 2천 자에 1.2초다. 크기에
  비례하므로 이 항목에서는 닫는다.
- idnaguard 게이트의 마지막 속도 하한(`bench --min-rate 1000000`, 브라우저 경로 `domain_to_ascii`에만 건다)은
  Windows 노트북에서 수정 전 main도 넘지 못한다(65만~79만 건/초). 4 vCPU Linux에서 정한 하한이라 CI에서 다시
  확인했다. 2026-12-10 GitHub 러너(ubuntu-26.04)의 `verify (idnaguard)` 잡 두 개에서 283만 건/초(PR #414, 65c214ef)와
  524만 건/초(main 761e0301)로 하한의 2.8~5.2배라 하한은 그대로 둔다.
- 다음: G33의 proofkit 회귀 시험(값 16종·파일 7종 전부를 크기 상한에서 시간 시험)은 이제 통과할 수 있다.

## 게이트 실측

2026-12-09 `make -k verify`, 4 vCPU 컨테이너, rustc 1.97.0, 전체 19분 6초.

- **54개 게이트 전부 통과** (`k8squantity-ffi`는 `k8squantity` 게이트 안에서 검사).
- b64strict는 처음에 wasm32 타깃 미설치로 실패했다(`can't find crate for core`). 타깃 설치 후 재실행해
  통과(10초). 이 실패가 G14의 근거다.
- ipresolve는 musl 타깃이 없으면 musl·musl32 라이브 차분을 건너뛴다(게이트는 통과). 두 타깃을 설치하고
  다시 돌리면 라이브 차분 전부 0 불일치로 통과(22초). CI 워크플로는 ipresolve 잡에만 두 타깃을 설치한다.
- `#[ignore]` 테스트 2개는 보고서·벤치용이다(idnaguard `code_diff_report`, sfield `bench_throughput`).
  건너뛰어서 빠지는 검증은 없다.
