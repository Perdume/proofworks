# CANDIDATES-27 — Phase 0 27차 발굴 (npm semver 범위 매칭) + 구현

2026-12-09. 생존 1개: semverreq(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/semverreq, make verify 통과). 근거는 `research/round27/`.

코디네이터 지정 시드가 끝나 **자율 선정** 타깃(25차 verdiff의 버전 *문자열* 수용을 버전 *범위* 매칭으로 확장). 모든 폴리글랏 공급망 도구가 `package.json`의 npm 범위를 읽지만, Rust의 `semver` 크레이트는 Cargo 전용이라 `||`·하이픈·x-range를 파싱조차 못하고 캐럿·프리릴리즈 규칙도 다르다. npm 의미의 범위 매칭을 제공하는 무의존(no_std) Rust 크레이트가 없다. 실행 가능한 레퍼런스(node-semver)가 오라클이라 제3자가 `gen.py` 재실행으로 수 초 내 진위 판별 가능(Track A/D: 표준 알고리즘 정확 재현 + 레퍼런스 대조).

---

## ① semverreq — 무의존 npm 호환 semver 범위 매처

### 1. 한 줄 정의 및 난제-도구 결합 구조
버전 문자열이 npm 범위를 만족하는지(`satisfies(version, range)`)를 node-semver와 **정확히 동일하게** 판정하는 무의존 코어. 범위 문법 전체(`^`·`~`·`x`/`*` x-range·`a - b` 하이픈·`||` 합집합·비교자 집합)와 node의 프리릴리즈 규칙(프리릴리즈 버전은 어떤 비교자가 같은 `major.minor.patch`를 고정할 때만 만족)을 재현. 난제(node-semver 범위 파이프라인의 정확 재현)가 곧 도구 가치(SBOM·미러·모노레포 린터가 쓸 드롭인 no_std/wasm 라이브러리). node-semver를 오라클로 **0 불일치** 달성.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 실행 가능한 레퍼런스**: node-semver(`semver`)의 `satisfies`는 npm 레퍼런스. 재실행 가능 → 제3자가 `gen.py`로 재검증.
- **Cargo `semver` 크레이트와의 결정적 차이**: Cargo `VersionReq`는 npm 문법(`||`·하이픈·`1.x` x-range)을 **파싱조차 못하고**, 겹치는 표면(`^`·`~`)에서도 프리릴리즈/캐럿 규칙이 다르다. 따라서 npm 범위를 다뤄야 하는 Rust 도구(`package.json` 감사기·레지스트리 미러·정책 린터)는 npm 의미가 필요한데, 그걸 주는 무의존 크레이트가 없었다.
- **핵심 재현 난제**: 범위 문자열 → 공백 정규화 → `||` 분할 → 세트별(빌드 메타 제거, 하이픈 치환, 연산자 트림, 토큰별 caret→tilde→x-range→star 치환, `>=0.0.0`→ANY, 원시 비교자 파싱) → null-set 축약 + Range-레벨 축약(ANY 분기가 있으면 전체가 `*`) → testSet(모든 비교자 통과 + 프리릴리즈 규칙). SemVer 비교는 25차(verdiff)를 재사용.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe)`·wasm32 빌드되는 Rust npm-범위 매처가 부재. 수요 5년+ 확실(모든 JS 생태계 도구·폴리글랏). AI 불필요.
- **정직한 스코프**: npm 범위 문법 전체 + 기본 옵션(includePrerelease=false) 프리릴리즈 규칙에 집중. Cargo-`VersionReq` 의미와 `coerce()`는 범위 외.

### 3. Micro-PoC 실측 결과 (research/round27/ver/)
- 오라클: `gen.py`가 9274 (version, range) 쌍(수제 엣지 + 퍼즈 ~8000)을 생성, node-semver의 범위 유효성 + 만족 여부를 기록 → `crates/semverreq/tests/corpus.rs`.
- `make verify.semverreq`: `valid_range` + `satisfies`가 9274 케이스 전부에서 node-semver와 일치(1509 만족, 0 불일치).
- 강건성: 랜덤 (version, range) 20만 쌍, 무패닉·결정론·무효 범위는 절대 만족 안 함.
- 퍼즈 발견 버그: (a) `replaceStars` 누락으로 bare `*`/`x` 범위 2054건 오거부 → x-range 확장 후 star 축약 추가, (b) `... || ~*`가 전체를 `*`로 축약하고 bare `*`가 프리릴리즈를 거부하는 Range-레벨 축약 1건 → 생성자 축약 포팅.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: `valid_range`+`satisfies`가 9274 케이스 전부에서 node-semver와 일치. ✓
3. robustness: 랜덤 20만 쌍 무패닉 + 결정론 + 무효 범위 불만족. ✓
4. verify-full: node + node-semver 설치 시 `gen.py`로 코퍼스 재캡처(오라클 드리프트 감지).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
범위 치환 파이프라인 단계별 node 대조 차분 → 퍼즈 최소 재현 → node 소스(range.js/re.js) 역참조로 규칙 수정 → 9274 코퍼스 + 강건성 재검. caret/tilde/x-range 확장, star/null-set/ANY 축약, 프리릴리즈 규칙이 토큰을 가장 많이 먹는다. 종료: 전 코퍼스 0 불일치 + 무패닉 유지.

---

## 발굴 광맥 메모 (27차)
- 버전 의미(verdiff, 수용/순서)에서 **버전 범위 매칭**(satisfies)으로 확장. 단일 캐노니컬 레퍼런스(node-semver) 정확 재현 = ecfg·imgref와 동형의 생존 유형.
- 자율 선정 1차: Cargo `semver` 크레이트가 못 하는 npm 범위를 무의존으로 제공 — Rust 생태계의 실제 공백.
