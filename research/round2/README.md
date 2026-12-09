# Phase 0 2차 발굴 프로브 (candidates/CANDIDATES-2.md의 실측 근거)

모든 프로브는 2026-12-08 같은 컨테이너(4 vCPU Xeon 2.3GHz, rustc 1.97, Go 1.26, Node 22.23, Python 3.13)에서 돌렸고, 원문 출력은 각 폴더의 `LOG.txt`에 있다.

| 폴더 | 후보 | 판정 | 핵심 수치 |
|---|---|---|---|
| `ignorespec/` | gitignore 적합성 스펙 + git과 똑같은 무의존 매처 | 생존 | git 대비 틀린 케이스: gitignore_parser 38.0%, sabhiram 15.9%, go-git 10.2%, Rust `ignore` API 4.4%, pathspec 3.6%(유효 패턴에 예외 14건), ripgrep 실제 walker 0.1%, node-ignore 0% |
| `cronspec/` | cronie 기준 cron 적합성 스위트 + 방언·DST 린트 + 무의존 엔진 | 생존 | croniter 7.0.0: 요일 `5-5`를 매일로 해석, robfig(K8s): 요일 7 거부 7.2%, DST 16개 시나리오 중 6개에서 4개 라이브러리 불일치, robfig는 서머타임 시작일 02:30 작업을 건너뜀 |
| `patchguard/` | 문맥 모호성을 거부하는 unified diff 적용기·생성기 | 생존 | 중복 문맥 600건에서 조용히 엉뚱한 곳에 적용: GNU patch 29.5%, jsdiff fuzz=2 35.8%, git apply 17.7%, diffy 18.0% |
| `../fastdate/` (구현 후 이동) | Joffe 2025 64비트 날짜 알고리즘의 전 범위 증명 + 무의존 RFC 3339 커널 | 생존 | int32 전 범위 2^32개 불일치 0 (9.7초), Hinnant 6.69 ns 대 Joffe 3.61 ns, RFC 3339 포맷 6.5 ns (jiff 22.2, chrono 26.4, chrono format() 248.7) |
| `rejected/verscmp/` | 생태계별 버전 비교 | 탈락 | Debian·PEP 440·SemVer 12,000쌍에서 Trivy, osv-scalibr, uv, Masterminds, x/mod 모두 불일치 0 |
| `rejected/shellquote/` | 셸 인용 왕복 검증 | 탈락 | go-shellquote `#` 69건, Rust shell-words `{q,z}` 1건. Rust shlex, shell-quote는 0 |
| `rejected/ssrfguard/` | SSRF 호스트 판정 | 탈락 | 연결 시점 필터 2종은 36/36 차단. 문자열 판정 결함은 이미 CVE가 있는 `ip`(110건), `private-ip`(51건)에 몰림 |

.env 후보(`dotenv-canon`)는 1차 트랙 B 프로브(`research/track-b/dotenv-portable/`, 6개 구현 2,000개 중 55.0% 불일치)를 그대로 근거로 쓴다.
구현은 `crates/dotenv-canon/`(이식 가능한 문법, 엄격 파서, 포매터, 린트, 적합성 스위트), 오라클·검증 스크립트와 결과는 `research/dotenv-canon/README.md`에 있다. 1차의 6개 구현 2,000개 프로브를 91,364개 코퍼스로 넓혀 다시 재면 70.5%가 불일치한다.

## 재현

오라클은 저장소에 넣지 않는다(외부 의존성 0 규칙). 아래로 `/tmp/r2`에 설치하고, 각 폴더 스크립트의 절대 경로(`/tmp/r2/...`, `/tmp/probe_r2/...`)를 그대로 쓴다.

```sh
mkdir -p /tmp/r2/{node,py,go,rs}
(cd /tmp/r2/node && npm init -y && npm install ignore cron-parser croner semver diff shell-quote shell-escape shescape any-shell-escape ip ipaddr.js private-ip ssrf-req-filter request-filtering-agent)
pip install --target /tmp/r2/py/lib pathspec croniter packaging gitignore-parser patch-ng
(cd /tmp/r2/go && cp <repo>/research/round2/oracles/go/go.mod.txt go.mod && for f in <repo>/research/round2/oracles/go/*.go.txt; do d=$(basename $f .go.txt); mkdir -p $d; cp $f $d/main.go; done)
# Rust 오라클: oracles/rs/Cargo.toml.txt를 Cargo.toml로, *.rs를 src/bin/에 두고 cargo build --release
```

git 2.43, ripgrep 14.1, GNU patch 2.7.6, dpkg 1.22.6, bash 5.2, dash는 컨테이너 기본 설치본을 썼다.

## 구현 결과: patchguard (`crates/patchguard`, 2026-12-09)

§2.4 후보를 무의존 `no_std` + `alloc` 크레이트와 `patchguard` 바이너리(apply, check, diff, reanchor)로 구현했다. 적용기는 git apply 2.43의 매칭 규칙(apply.c의 네 조건)을 그대로 쓰되 후보 위치가 정확히 하나일 때만 적용한다. 생성기는 바뀐 부분의 위아래 문맥이 각각 파일에서 한 번만 나오도록 문맥을 늘린다(양쪽 고유 앵커). 게이트는 `make -C crates/patchguard verify`(약 27초)와 `verify-full`(오라클 재실행, 이 저장소 이력 재생)이고, 구현 측정 스크립트는 `research/patchguard/`에 있다.

| 게이트 (CANDIDATES-2 §2.4) | 결과 |
|---|---|
| 위생: 의존성 0, `forbid(unsafe_code)`, wasm32 | 통과 |
| 고정 시드 2,000건 드리프트 벤치에서 조용한 오적용 0 | patchguard 생성 패치(-U3, -U1) 모두 0. 같은 2,000건의 일반 `diff -u` 패치에서 git apply 158, GNU patch 407, jsdiff fuzz 2 461, diffy 165 |
| 정답 수 ≥ git apply | 프로브 계열 500건에서만 충족(242 대 241). 혼합 계열 1,500건은 683(-U3), 742(-U1) 대 git 808로 미달 |
| 모호하지 않은 경우 git apply와 바이트 동일 | 적용한 모든 실행에서 git과 같은 바이트(정리 T1, 6,900회 실측). 내장 git 모델이 실제 git apply 선택을 6,900회 전부 재현 |
| 생성 패치가 git apply, GNU patch로 적용됨 | 실제 저장소 6곳 1,800커밋, 4,037개 파일 diff를 patchguard, git apply, GNU patch -F0, GNU patch 모두 4,037/4,037 정확히 적용 |
| 10^5 속성 퍼즈 | 삽입 전용 88,099회, 한 번 자르고 잇기 74,776회 오적용 0(같은 입력에서 git의 일반 패치는 2,913, 3,414회). 변형 패치 10만 개 패닉 0 |
| 소형 모델 전수 검사 | 정리 T2 742,074회, T3 1,675,548회 오적용 0. T4(창이 살아남으면 정답 아니면 거부) patchguard 0 대 git 54 |

혼합 계열에서 정답 수가 git보다 적은 이유: 고유 앵커 패치는 문맥이 더 넓어서, 대상 근처를 고치는 드리프트에 더 자주 걸려 거부한다. git apply에 같은 고유 패치를 주면 정답 수가 똑같으므로(683, 744) 차이는 적용기가 아니라 패치 형식에서 온다. 맞바꾸는 대가는 git의 일반 패치 74건 오적용이 0건으로 줄어드는 것이다. -U1은 이 손실을 절반 넘게 줄인다.

실사용 근거: ripgrep, serde, requests, express, cobra, flask의 최근 커밋 1,800개에서 `git diff`가 만든 8,002개 헝크 중 109개(1.36%, requests는 4.53%)가 이미 만들어질 때부터 파일 안 두 곳 이상에 맞는다. 고유 앵커를 위해 3줄보다 넓은 문맥이 필요했던 헝크는 7,874개 중 862개(10.9%, 문맥 +4,262줄)다.

한계: 편집된 블록을 그대로 복사한 뒤 원본을 바꾸는 적대적 드리프트(300건)는 어떤 적용기도 구별할 수 없다(파일이 블록을 옮긴 결과와 바이트 단위로 같다). patchguard 63건, git 64건 오적용이며 게이트에서 제외하고 보고만 한다(THEOREMS.md 명제 5).

## 구현 결과: ignorespec (`crates/ignorespec`, 2026-12-09)

§2.1 후보를 무의존 `no_std` + `alloc` 크레이트와 `ignorespec` 바이너리(why, check, ls, conform)로 구현했다. git의 `wildmatch.c`와 `dir.c` 제외 로직을 줄 단위로 옮겼고, git 2.52의 `match_pathname` 변경 전후를 둘 다 지원한다(`Dialect::Before2_52`). 게이트는 `make -C crates/ignorespec verify`(약 4초)와 `verify-full`(오라클 설치 후 약 80초)이다.

| 게이트 (CANDIDATES-2 §2.1) | 결과 |
|---|---|
| 위생: 의존성 0, `no_std` + `alloc`, `forbid(unsafe_code)`, wasm32 | 통과 |
| `spec/cases` 스위트, 고정 2,000건 이상 불일치 0 | 2,929건(경로 53,715개) 불일치 0, SPEC.md 예제 32개 |
| verify-full이 설치된 git으로 기대값 재생성 | git 2.56.1로 2,329건, 2.43.0으로 600건 다시 물어 변화 0 |
| 새 시드 20,000건 git 비교 불일치 0 | 20,000건(경로 376,244개) 불일치 0 |
| 계층 케이스 | hier 600건, 디스크 작업 트리 550개, CLI 차분 1,500개 저장소 × 5개 명령 바이트 동일(SHA-1/256, 인덱스 v2~v4) |
| FINDINGS 항목마다 고정 버전, 최소 재현, git 출력, verify-full 재현 | 14건, 재현 29개, 14개 구현의 기록된 답 대비 변화 0 |
| Linux 커널 `.gitignore` × 경로 10만 개가 `ignore` crate 이상 속도 | Linux 6.19 `.gitignore` 398개 × 100,000 경로에서 단일 목록 1.14배, 전체 트리 1.60배 빠르고 git과 차이 0 |

오라클은 위 `/tmp/r2`와 별도다. `research/ignorespec/build-oracles.sh`가 git 2.56.1과 2.43.0을 kernel.org 소스에서 빌드하고, 비교 대상 구현(libgit2 1.9.7, `ignore` 0.4.35, gix-ignore, go-git, git-pkgs/gitignore, dulwich, pathspec 등)과 Linux 6.19 벤치 데이터를 `/tmp/ignorespec-oracles`에 설치한다. 버전과 사용법은 `research/ignorespec/README.md`에 있다.
