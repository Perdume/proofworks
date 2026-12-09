# CANDIDATES-25 — Phase 0 25차 발굴 (버전 문자열 해석) + 구현

2026-12-09. 생존 1개: verdiff(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/verdiff, make verify 통과). 근거는 `research/round25/`.

코디네이터 지정 미소유 시드 중 세 번째 타깃(버전-범위/문자열 해석). SBOM·감사·모노레포·미러 등 폴리글랏 공급망 도구가 같은 버전 문자열을 서로 다르게 해석하는데, 이 교차-생태계 불일치를 잡아주는 무의존(no_std) Rust 코어가 없다. 세 레퍼런스 구현(node-semver / packaging / golang.org/x/mod/semver)이 오라클이라 제3자가 `gen.py` 재실행으로 수 초 내 진위 판별 가능(Track B: 형식 문법 + 차분, Track D: 레퍼런스 대조).

---

## ① verdiff — 무의존 버전 문자열 교차-생태계 차분 코어

### 1. 한 줄 정의 및 난제-도구 결합 구조
하나의 버전 문자열을 SemVer 2.0.0 / PEP 440 / Go 모듈 세 생태계 규칙으로 각각 수용·비교하고, 세 해석이 **갈라지는 지점**(수용 여부·순서·의미)을 `Hazard`로 분류하는 무의존 코어. 난제(세 레퍼런스의 수용 문법과 정밀 순서 의미를 동시에 정확히 재현)가 곧 도구 가치(SBOM·audit·모노레포·미러가 쓸 드롭인 no_std/wasm 라이브러리). 세 레퍼런스 구현 전부를 오라클로 **0 불일치** 달성.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 실행 가능한 레퍼런스 3종**: node-semver(npm `semver`, `.valid()`/`.compare()`), Python `packaging.version.Version`(pip/PyPI 레퍼런스), `golang.org/x/mod/semver`(`IsValid`/`Canonical`). 셋 다 재실행 가능 → 제3자가 `gen.py`로 재검증.
- **교차-생태계 드리프트가 실전 버그원**: 같은 문자열의 해석이 생태계마다 다르다.
  - 컴포넌트 수: SemVer는 `X.Y.Z` 강제, Go는 `vMAJOR[.MINOR[.PATCH]]`(1~3)지만 `-pre`/`+build`는 완전한 3-컴포넌트 코어에서만 허용, PEP 440은 릴리즈 세그먼트 수 무제한(`1`, `1.0`, `1.2.3.4`).
  - 선행 0: `01.2.3`/`1.02.3` → SemVer·Go 거부, PEP 440은 `1.2.3`으로 정규화.
  - 수치 접미사: `1.2.3-1` → SemVer에선 **프리릴리즈**(`<1.2.3`)지만 PEP 440에선 **포스트릴리즈**(`>1.2.3`) — 순서가 정반대. `1.2.3-01` → SemVer/Go 거부, PEP 440 post 1.
  - 빌드 메타: `1.2.3+b` → SemVer/Go는 순서에서 무시, PEP 440은 **로컬 버전**이라 `1.2.3` 뒤로 정렬.
  - 프리릴리즈 철자: `1.2.3-alpha.beta` → SemVer/Go 유효, PEP 440 무효. `1.2.3-alpha` → PEP 440은 `1.2.3a0`으로 재해석.
  - epoch(`1!2.0.0`), 큰 수(SemVer는 2^53-1에서 캡, Go/PEP 440 무제한), v-접두(SemVer/PEP 440 관대, Go는 필수).
- **핵심 재현 난제**: PEP 440 수용은 Python `packaging`의 `VERSION_PATTERN`을 충실히 백트래킹 매칭(소문자화·v-접두·epoch·pre/post/dev/local 열거). SemVer 순서는 §11 우선순위(build 무시, 수치<알파). 이 셋을 한 코어에 동시에 담아 `hazards()`로 `AcceptanceDiverges`/`Pep440PostNotPre`/`Pep440BuildIsLocal`을 분류.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe)`·wasm32 빌드되는 Rust 교차-생태계 버전 차분 코어가 부재. 수요 5년+ 확실(모든 폴리글랏 공급망 도구). AI 불필요.
- **정직한 스코프**: 세 생태계의 **수용 판정**과 SemVer **순서**에 집중. 전체 범위 제약(`^`, `~`, `>=` 등) 해석은 범위 외(각 생태계 range 문법은 후속). 레퍼런스 퀴크(Go의 코어-컴포넌트 제약 등)는 그대로 재현.

### 3. Micro-PoC 실측 결과 (research/round25/ver/)
- 오라클: `gen.py`가 1155 버전 문자열(수제 엣지 + 1200 퍼즈, 중복 제거)을 생성, 각 생태계 수용 여부 + PEP 440 정규형 + node-semver 비교(semver-valid 96쌍)를 기록 → `crates/verdiff/tests/corpus.rs`.
- `make verify.verdiff`: `accepts`가 1155 문자열 전부에서 세 오라클과 일치(923건이 수용-불일치), `compare`가 96쌍 전부에서 node-semver와 일치(0 불일치).
- 퍼즈 발견 버그: Go는 코어가 3컴포넌트가 아니면 `-pre`/`+build`를 거부 → `go_accepts`에 반영(실측 56건 수정).
- 강건성: 랜덤 문자열 30만, 무패닉·`accepts` 결정론·자기비교 Equal.
- 병목: PEP 440 `VERSION_PATTERN` 백트래킹 매처(pre/post/dev/local 경계 열거)와 SemVer 프리릴리즈 식별자 수치/알파 비교.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: `accepts`가 1155 문자열 전부에서 node-semver/packaging/go와 일치. ✓
3. compare: SemVer 순서가 96쌍 전부에서 node-semver와 일치 + 반대칭. ✓
4. robustness: 랜덤 30만 무패닉 + 결정론 + 자기비교 Equal. ✓
5. verify-full: node `semver`·python `packaging`·Go 설치 시 `gen.py`로 코퍼스 재캡처(3-오라클 드리프트 감지).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
세 오라클 수용/순서별 차분 → 수용-불일치 케이스를 `Hazard`로 분류 → 퍼즈 최소 재현 → 규칙 수정 → 1155+96 코퍼스 재검. PEP 440 백트래킹 경계(post vs pre, local vs build)와 Go 코어-컴포넌트 제약, SemVer 큰 수 캡이 토큰을 가장 많이 먹는다. 종료: 전 코퍼스 0 불일치 + 무패닉 유지.

---

## 발굴 광맥 메모 (25차)
- 입력-값 파싱(6종)·공급망(imgref)·개발 설정(ecfg)에 이어 **버전 의미 레이어**로 확장. 오라클은 세 생태계의 실행 가능한 레퍼런스 구현 3종을 동시에 사용 — 단일 레퍼런스가 아니라 **교차-불일치 자체**가 도구 가치.
- 남은 미소유 시드: CODEOWNERS 매칭(GitHub vs GitLab 방언). 다음 라운드 타깃.
