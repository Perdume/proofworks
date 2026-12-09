# CANDIDATES-24 — Phase 0 24차 발굴 (.editorconfig 해석) + 구현

2026-12-09. 생존 1개: ecfg(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/ecfg, make verify 통과). 근거는 `research/round24/`.

코디네이터 지정 미소유 시드 중 두 번째 타깃. 모든 에디터·포매터·LSP가 `.editorconfig`를 읽지만, wasm 플러그인이나 임베디드 도구에 그대로 넣을 **무의존(no_std) Rust 코어가 없다**. 공식 적합성 스위트가 오라클이라 제3자가 수 초 내 진위 판별 가능(Track D: 공식 적합성 테스트 + 레퍼런스 구현).

---

## ① ecfg — 무의존 EditorConfig 코어 (레퍼런스 적합)

### 1. 한 줄 정의 및 난제-도구 결합 구조
`.editorconfig` 파일을 파싱하고, 대상 경로를 EditorConfig 글롭 방언으로 섹션에 매칭하고, `root=true`까지 파일 트리를 올라가 최종 속성을 해석하는 무의존 코어. 난제(EditorConfig 레퍼런스의 글롭·INI·속성 전처리 의미를 정확히 재현)가 곧 도구 가치(에디터·포매터·LSP가 쓸 수 있는 드롭인 no_std/wasm 라이브러리). 공식 EditorConfig Python core를 오라클로 **0 불일치** 달성.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 공식 레퍼런스 구현**: EditorConfig Python core v0.17.1(`pip install editorconfig`)은 공식 `editorconfig-core-test` 적합성 스위트를 통과한다. 실행 가능한 레퍼런스 → 제3자가 `gen.py` 재실행으로 재검증.
- **글롭 방언이 드리프트 지점**: `*`(슬래시 비월경) vs `**`(월경), `?`, `[seq]`/`[!seq]`/`[a-z]`, `{a,b,c}` 대안, `{1..10}` 수치 범위, `/**/`, 이스케이프 처리, 점 없는 패턴 vs `/` 앵커 규칙. 구현마다 미묘하게 다르다.
- **핵심 재현 난제**: Python core는 컴파일된 정규식을 **그리디로 매칭한 뒤 수치 그룹을 1회만 검증**한다(범위를 맞추려 백트래킹하지 않으며, `\d+`는 1자리 이상 필요). 이 의미를 틀리면 인접 `{..}{..}` 범위 오탐과 빈 수치 캡처 오수용이 발생 — 퍼징으로 실제 2건 적발·수정.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe)`·wasm32 빌드되는 Rust EditorConfig 코어가 부재. 수요 5년+ 확실(모든 에디터·포매터·LSP). AI 불필요.
- **정직한 스코프**: 속성 **해석**(글롭+속성+파일트리)에 집중. 레퍼런스 퀴크까지 그대로 재현(불균형 `\{` 같은 퇴화 패턴은 레퍼런스도 깨지므로 매칭 실패 처리). 파서 에러 발생 동작과 CLI `-f` 모드는 범위 외.

### 3. Micro-PoC 실측 결과 (research/round24/ec/)
- 오라클: `editorconfig.get_properties()`로 1099케이스 생성 → `crates/ecfg/tests/corpus.rs`.
  - 61 수제(모든 글롭/속성/root 기능), 공식 스위트 glob/·properties/ 픽스처, 랜덤 퍼즈 900(2 시드).
- `make verify.ecfg`: ecfg::resolve가 1099케이스 전부 Python core와 일치(0 불일치).
- 강건성: 랜덤 패턴 30만 + 랜덤 config 4만, 무패닉·결정론·키 유일.
- 병목: `fnmatch.translate`의 문자 단위 상태기계(브레이스/브래킷/이스케이프), 그리디 구조 매칭 vs 1회 수치 검증, `splitDockerDomain` 유사 호스트 판정이 아니라 여기선 `**/` 접두/`/` 앵커 변환.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: resolve가 1099케이스 전부 Python core 정규형과 일치. ✓
3. robustness: 랜덤 패턴 30만 + config 4만 무패닉 + 결정론 + 키 유일. ✓
4. verify-full: python editorconfig 설치 시 `gen.py`로 코퍼스 재캡처(오라클 드리프트 감지).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
글롭 토큰 방출(`translate` 포팅)과 백트래킹 매처별 Python 대조 차분 → 퍼즈 최소 재현 → 규칙 수정 → 1099 코퍼스 + 퍼즈 재검. 그리디 구조 매칭 vs 지연 수치 검증 경계, `**`/`*`/`{n..m}`/브래킷-슬래시 퀴크가 토큰을 가장 많이 먹는다. 종료: 전 코퍼스 0 불일치 + 무패닉 유지.

---

## 발굴 광맥 메모 (24차)
- 입력-값 파싱(6종)·공급망(imgref)에 이어 **개발 환경 설정 파서**로 확장. 오라클은 "실행 가능한 레퍼런스 구현"이면 충분(코디네이터 확인).
- 남은 미소유 시드: CODEOWNERS 매칭(GitHub vs GitLab), 버전 범위 번역(npm/cargo/pip/maven). glob(ignorespec PR #56)·보안 스위트는 소유됨.
- 25차 판단: 실행 가능한 레퍼런스가 있는 개발 설정/매니페스트 포맷을 계속 탐색. 비중은 품질(0 불일치 게이트) 유지.
