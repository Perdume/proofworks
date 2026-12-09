# CANDIDATES-5 — Phase 0 5차 발굴 (개발자 설정 포맷 파서)

2026-12-09. 4차에 이어 **개발자가 매일 쓰는 포맷의 파서 desync**를 더 팠다. 실측 근거는 `research/round5/`. 생존 2개: dockerguard(①), gitconfig(②).

---

## ① dockerguard — buildkit 호환 무의존 Dockerfile 파서 + 스캐너 안전성 린터

### 1. 한 줄 정의 및 난제-도구 결합 구조
moby/buildkit의 Dockerfile 파서(= 실제 `docker build`가 쓰는 파서)와 **AST 구조·토큰화가 일치**하는 무의존 Rust Dockerfile 파서. 그 위에 "이 Dockerfile이 스캐너에서 다르게 파싱될 위험"을 잡는 린터를 올린다. 난제(buildkit 수용·토큰화 동치)가 곧 도구 가치(스캐너 heredoc 우회 탐지)다.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **실제 보안 우회 재현.** Checkov 3.4.14 Dockerfile 프레임워크는 `dockerfile_parse`를 쓰고, heredoc을 처리하려 **하드코딩 전처리기 `convert_multiline_commands`**를 두는데 이게 오직 `RUN <<EOF ... EOF`(구분자 문자열 `EOF` 고정)만 합친다. 커스텀 구분자(`<<END`)나 indented heredoc(`<<-EOF`)은 놓친다.
  - 루트로 돌아가는 컨테이너(USER 없음)는 CKV_DOCKER_3가 **실패해야** 정상. heredoc 본문에 가짜 `USER 1000`을 숨기면: `<<EOF`는 전처리기가 막아 실패(정상), **`<<END`·`<<-EOF`는 전처리기를 피해** `dockerfile_parse`가 본문의 `USER 1000`을 진짜 USER 명령어로 오인 → **CKV_DOCKER_3 통과(우회)**. 실패 건수 2→1, parsing_errors=0.
- heredoc은 BuildKit 1.4(2021)부터 표준 문법인데 `dockerfile-parse`(Python, OpenShift/atomic-reactor)·`docker-file-parser`(JS) 둘 다 **heredoc 본문 줄을 별도 명령어로 오파싱**한다: `RUN <<EOF\necho a\necho b\nEOF` → buildkit `[FROM,RUN]`, 두 파서 `[FROM,RUN,ECHO,ECHO,EOF]`. 65개 중 heredoc 14개 전부 틀림.
- AI 없이 5년+ 수요: Docker/OCI 빌드는 사라지지 않고, IaC·컨테이너 스캐너(Checkov, hadolint 생태계, trivy)와 Dockerfile 린터·리라이터는 비-Go 파서를 쓴다. "스캔이 유효한데 조용히 비는" 공급망 리스크.

### 3. Micro-PoC 실측 결과 (research/round5/docker/LOG.txt)
- 구조 불일치: python 27/65, node 19/65. heredoc 14개 전부.
- Checkov 엔드투엔드: `<<EOF` 실패(정상) vs `<<END`/`<<-EOF` CKV_DOCKER_3 통과(우회).
- 병목: heredoc 구분자(`<<`, `<<-`, 따옴표 구분자, 다중 heredoc), 줄 연속(`\`)과 escape 디렉티브, 주석 규칙, JSON/셸 형식 구분.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p dockerguard` 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드.
2. AST 구조 차분: 체크인한 `research/round5/docker` 코퍼스 + 회귀에서 dockerguard 명령어 리스트/인자/heredoc이 buildkit 라벨과 100% 일치.
3. heredoc 퍼즈: 구분자·`<<-`·따옴표·다중 heredoc 변형 10k개 무불일치.
4. 우회 회귀 테스트: bypass/*.Dockerfile에서 dockerguard가 heredoc 본문을 셸 텍스트로 올바르게 처리(가짜 USER를 명령어로 보지 않음).
5. verify-full: 줄 연속·CRLF·escape 디렉티브 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
문법 축(heredoc, 줄 연속, escape 디렉티브, 명령어 토큰화)별로 (a) buildkit 차분 코퍼스 생성 → (b) 최소 재현 축소 → (c) 규칙 수정 → (d) 전 코퍼스 + 우회 회귀 재검. heredoc 종결·다중 heredoc이 토큰을 가장 많이 먹는다. 종료: 코퍼스 0 불일치 + Checkov 우회가 "dockerguard가 먼저 경고"로 통과.

---

## ② gitconfig — git과 의미가 일치하는 무의존 git-config 파서·라이터

### 1. 한 줄 정의 및 난제-도구 결합 구조
`git` 자체(`git config --list`)와 **파싱 의미가 일치**하는 무의존 Rust git-config 파서·라이터. 줄 연속·따옴표·이스케이프·대소문자 규칙·멀티값·서브섹션 대소문자를 git과 똑같이 처리한다. 난제(git 파서 동치)가 곧 도구 가치(비-Git 도구에서 .gitconfig을 정확히 읽고 쓰기).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **테스트한 비-git 파서 중 git과 일치하는 게 없다.** git 오라클 대비 go-git/v5는 값 불일치 9건(전부 줄 연속·공백): `foo = a\<개행> b`를 git은 `"a b"`로 합치지만 go-git은 **개행이 든 `"a\n b"`**를 낸다. 내부 탭·EOF 트레일링 `\`도 다름. 즉 go-git 값을 믿는 도구는 git과 다른 데이터를 얻는다. go-git는 git이 받는 설정 3개를 거부하기도 한다.
- 널리 쓰이는 JS `ini` 7.0.0은 53개 중 31개 값 불일치(언쿼팅·이스케이프·연속·대소문자 의미 없음)에 더해 **git이 거부하는 깨진 설정 7개(미종결 따옴표, `[core` 등)를 수용**한다. `.gitconfig`을 `ini`로 읽는 개발자는 조용히 틀린 값을 얻는다.
- 6일 루프 적합: 문법이 git 문서에 완전 명세돼 전수에 가깝게 닫힌다. 수요 5년+ 확실(에디터·CI·크리덴셜 헬퍼·닷파일 매니저), AI 불필요. 2차 ignorespec(gitignore vs git)의 자매격.

### 3. Micro-PoC 실측 결과 (research/round5/gitconfig/LOG.txt)
- 오라클: git 2.43.0 `git config -f F --list -z`. git 거부 7건.
- go-git: 값 불일치 9, git-수용-거부 3. JS ini: 값 불일치 31, git-거부-수용 7.
- 병목: 줄 연속 공백 규칙, 따옴표 안/밖 `;`·`#` 주석, 이스케이프(`\t\n\\\"`), 서브섹션 대소문자, 멀티값 순서.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: 무의존 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드.
2. 파싱 차분: 체크인 코퍼스에서 git 라벨과 accept/reject 및 {key:[values]} 멀티맵 100% 일치.
3. 라이터 왕복: parse→write→`git config --list`가 동일 멀티맵(고정점).
4. 대소문자/서브섹션: 섹션·키 소문자화, 서브섹션 대소문자 보존을 git과 일치.
5. verify-full: 이스케이프·연속·주석 경계 스케일업 + 유니코드.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
어휘 규칙(연속·따옴표·주석·이스케이프)별로 git 차분 → 최소 재현 → 규칙 수정 → 왕복 불변식 재검. 줄 연속 공백 처리와 따옴표 내부 주석이 토큰을 가장 많이 먹는다. 종료: 코퍼스 0 불일치 + 라이터 왕복 고정점.

---

## 6라운드 씨앗
- `.editorconfig`: 공식 editorconfig-core-test 스위트 기준 적합성 + 무의존 매처.
- JSON Pointer/Patch(RFC 6901/6902): json-patch-tests 기준 적합성 스위트 + 무의존 구현.
- `.env` 심화: 셸 변수 전개(`${VAR:-default}`) 방언 + 무의존 안전 로더(2차 dotenv-canon 확장).
- URL/URI(WHATWG vs RFC 3986) 파싱 차분: 이미 유명하나 보안 영향(SSRF 허용목록 우회) 축으로 재평가.
