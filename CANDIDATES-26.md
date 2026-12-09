# CANDIDATES-26 — Phase 0 26차 발굴 (CODEOWNERS 매칭) + 구현

2026-12-09. 생존 1개: codeowners(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/codeowners, make verify 통과). 근거는 `research/round26/`.

코디네이터 지정 미소유 시드의 마지막 타깃("CODEOWNERS 매칭 — GitHub vs GitLab 방언"). 모든 모노레포 리뷰 게이트·CI 소유권 린터·코드리뷰 라우터가 `CODEOWNERS`를 읽지만, GitHub과 gitignore 기반 도구(GitLab 계열·대부분의 린터)가 **같은 파일로 서로 다른 소유자를 산출**한다. 이 교차-방언 불일치를 잡아주는 무의존(no_std) Rust 코어가 없다. 실행 가능한 레퍼런스 2종이 오라클이라 제3자가 `gen.py` 재실행으로 수 초 내 진위 판별 가능(Track B: 형식 문법 + 차분, Track D: 레퍼런스 대조).

---

## ① codeowners — 무의존 CODEOWNERS 매처 + 방언 불일치 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
`CODEOWNERS` 파일을 파싱하고, 대상 경로의 소유자를 **GitHub 방언**과 **gitignore 방언(GitLab 계열·CI 린터)** 양쪽으로 해석해 두 결과가 갈라지는 지점을 `Hazard`로 분류하는 무의존 코어. 난제(두 레퍼런스의 글롭 의미를 동시에 정확히 재현)가 곧 도구 가치(리뷰 게이트·린터가 쓸 드롭인 no_std/wasm 라이브러리 + CI 가드 CLI). 두 레퍼런스 구현 모두를 오라클로 **0 불일치** 달성.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 실행 가능한 레퍼런스 2종**: GitHub 방언은 `github.com/hmarr/codeowners` v1.2.1(GitHub 알고리즘의 사실상 레퍼런스), gitignore 방언은 `codeowners-utils`(npm, `ignore` 패키지로 매칭 = gitignore 의미). 둘 다 재실행 가능 → 제3자가 `gen.py`로 재검증.
- **실전 버그원인 교차-방언 드리프트**:
  - 꼬리 와일드카드: `apps/*`는 양쪽 모두 `apps/foo`를 매칭하지만 `apps/foo/bar`는 **gitignore만** 매칭 — GitHub은 `*` 꼬리를 하위 경로로 확장하지 않는다. (`Hazard::GithubUnowned`: 린터가 `@team-apps` 소유라 하지만 GitHub은 리뷰어를 요구하지 않음.)
  - 꼬리 `/**`·디렉터리 패턴: 양쪽 다 하위로 확장하지만 와일드카드 꼬리의 "디렉터리가 내용을 소유" 규칙이 미묘하게 다름.
  - 단일 세그먼트 패턴의 앵커링/부유(floating), 선행 `**/` 처리.
- **핵심 재현 난제**: GitHub 매처는 hmarr `match.go`/`parse.go`의 충실 포팅(패턴→세그먼트 regex, last-match 룰셋). gitignore 매처는 `ignore` 엔진의 컴파일 regex와 **조상 디렉터리 테스트 드라이버**(각 조상을 꼬리 슬래시와 함께 테스트 후 리프)를 직접 역설계한 세그먼트 모델. 꼬리 `**`의 최소 세그먼트 수가 dir-only 여부에 따라 `a/**`(≥1, `a` 제외) vs `a/**/`(≥0, dir-only 억제가 "내부여야 함"을 강제)로 갈리는 지점을 퍼징으로 적발.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe)`·wasm32 빌드되는 Rust CODEOWNERS 코어가 부재(기존 Rust 크레이트들은 glob/ignore 의존 + 단일 방언). 수요 5년+ 확실. AI 불필요.
- **정직한 스코프**: 현실적 패턴 공간(리터럴, `*`, `?`, 경로 위치별 단일 `**`, 선행/후행 슬래시)에 집중. 인접 `**/**`(실사용 전무·`ignore`가 불규칙 컴파일)는 단일 `**`로 정규화. 범위 제약 생태계·GitLab `[section]` 헤더는 범위 외.

### 3. Micro-PoC 실측 결과 (research/round26/co/)
- 오라클: `gen.py`가 461 CODEOWNERS 파일(수제 21 + 퍼즈 440) + 경로를 생성, Go 1프로세스·Node 1프로세스로 두 방언 소유자를 기록 → `crates/codeowners/tests/corpus.rs`.
- `make verify.codeowners`: `owners()`가 5352 케이스 전부에서 두 오라클과 일치(307 방언-불일치), 불일치 플래그가 두 오라클 불일치와 정확히 일치(⟺ 불변식).
- 강건성: 랜덤 파일 12만 파싱 무패닉, 랜덤 룰셋 12만 결정론적 해석 + 플래그 일관.
- 병목: gitignore 조상-디렉터리 드라이버 재현, 꼬리 `**`의 dir-only별 최소 세그먼트, 세그먼트 글롭 백트래킹.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: `owners()`가 5352 케이스 전부에서 hmarr(GitHub)·codeowners-utils(gitignore)와 일치. ✓
3. divergence: 불일치 플래그 ⟺ 두 오라클 불일치. ✓
4. robustness: 랜덤 파일 12만 무패닉 + 랜덤 룰셋 12만 결정론 + 플래그 일관. ✓
5. verify-full: go(hmarr)·node(codeowners-utils) 설치 시 `gen.py`로 코퍼스 재캡처(2-오라클 드리프트 감지).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
두 방언 매처별 오라클 대조 차분 → 불일치 케이스를 `Hazard`로 분류 → 퍼즈 최소 재현 → `ignore` 컴파일 regex/드라이버 역설계로 규칙 수정 → 5352 코퍼스 + 강건성 재검. 꼬리 `**` dir-only 경계, 조상 테스트 드라이버, 세그먼트 글롭이 토큰을 가장 많이 먹는다. 종료: 전 코퍼스 0 불일치 + 무패닉 유지.

---

## 발굴 광맥 메모 (26차)
- 공급망(imgref)·개발 설정(ecfg)·버전 의미(verdiff)에 이어 **소유권/리뷰 게이트 레이어**로 확장. 코디네이터 지정 미소유 시드 4종(이미지 레퍼런스·editorconfig·버전 범위·CODEOWNERS)을 모두 소진.
- 단일 레퍼런스가 아니라 **교차-방언 불일치 자체**가 도구 가치라는 패턴(verdiff와 동형): 레퍼런스 2종을 동시에 오라클로 사용.
