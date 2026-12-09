# Phase 0 2차 발굴 프로브 (CANDIDATES-2.md의 실측 근거)

모든 프로브는 2026-12-08 같은 컨테이너(4 vCPU Xeon 2.3GHz, rustc 1.97, Go 1.26, Node 22.23, Python 3.13)에서 돌렸고, 원문 출력은 각 폴더의 `LOG.txt`에 있다.

| 폴더 | 후보 | 판정 | 핵심 수치 |
|---|---|---|---|
| `ignorespec/` | gitignore 적합성 스펙 + git과 똑같은 무의존 매처 | 생존 | git 대비 틀린 케이스: gitignore_parser 38.0%, sabhiram 15.9%, go-git 10.2%, Rust `ignore` API 4.4%, pathspec 3.6%(유효 패턴에 예외 14건), ripgrep 실제 walker 0.1%, node-ignore 0% |
| `cronspec/` | cronie 기준 cron 적합성 스위트 + 방언·DST 린트 + 무의존 엔진 | 생존 | croniter 7.0.0: 요일 `5-5`를 매일로 해석, robfig(K8s): 요일 7 거부 7.2%, DST 16개 시나리오 중 6개에서 4개 라이브러리 불일치, robfig는 서머타임 시작일 02:30 작업을 건너뜀 |
| `patchguard/` | 문맥 모호성을 거부하는 unified diff 적용기·생성기 | 생존 | 중복 문맥 600건에서 조용히 엉뚱한 곳에 적용: GNU patch 29.5%, jsdiff fuzz=2 35.8%, git apply 17.7%, diffy 18.0% |
| `fastdate/` | Joffe 2025 64비트 날짜 알고리즘의 전 범위 증명 + 무의존 RFC 3339 커널 | 생존 | int32 전 범위 2^32개 불일치 0 (9.7초), Hinnant 6.69 ns 대 Joffe 3.61 ns, RFC 3339 포맷 6.5 ns (jiff 22.2, chrono 26.4, chrono format() 248.7) |
| `rejected/verscmp/` | 생태계별 버전 비교 | 탈락 | Debian·PEP 440·SemVer 12,000쌍에서 Trivy, osv-scalibr, uv, Masterminds, x/mod 모두 불일치 0 |
| `rejected/shellquote/` | 셸 인용 왕복 검증 | 탈락 | go-shellquote `#` 69건, Rust shell-words `{q,z}` 1건. Rust shlex, shell-quote는 0 |
| `rejected/ssrfguard/` | SSRF 호스트 판정 | 탈락 | 연결 시점 필터 2종은 36/36 차단. 문자열 판정 결함은 이미 CVE가 있는 `ip`(110건), `private-ip`(51건)에 몰림 |

.env 후보(`dotenv-canon`)는 1차 트랙 B 프로브(`research/track-b/dotenv-portable/`, 6개 구현 2,000개 중 55.0% 불일치)를 그대로 근거로 쓴다.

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
