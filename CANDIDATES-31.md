# CANDIDATES-31 — Phase 0 31차 발굴 (RFC 6570 URI Template) + 구현

2026-12-09. 생존 1개: uritemplate(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/uritemplate, `make verify.uritemplate` 통과). 근거는 `research/round31/`.

**자율 선정** 타깃. 당초 31차는 CPE(purl과 함께 취약점 피드의 또 다른 식별자)로 계획했으나, **유일한 실행 가능 CPE 오라클**인 PyPI `cpe` 패키지가 Python 3.13에서 휠 빌드 실패하는 2015년 프로젝트이고 NIST IR 7695 충실 구현도 아니라 오라클로 부적합 → **훨씬 크리스프한 오라클(스펙 저자가 관리하는 공식 적합성 스위트)**이 있는 RFC 6570 URI Template로 전환. CPE는 신뢰할 오라클(유지보수되는 Go 라이브러리 등) 확보 시 후속 라운드 후보로 유지. 공식 `uritemplate-test` 스위트가 오라클이라 제3자가 `gen.py` 재실행으로 수 초 내 진위 판별 가능(Track D).

---

## ① uritemplate — 무의존 RFC 6570 URI Template 확장기

### 1. 한 줄 정의 및 난제-도구 결합 구조
URI Template(`http://x/{+path}{?q,lang}`)을 변수 집합에 대해 전개하는 무의존 코어. 리터럴 percent-인코딩, 연산자 전체(`+ # . / ; ? &`), prefix(`:N`)·explode(`*`) 수식어, list/연관배열 처리, reserved-vs-unreserved 인코딩 규칙을 RFC 6570 4개 레벨 전부 재현. 난제(공식 적합성 스위트 완전 통과)가 곧 도구 가치(REST 클라이언트·하이퍼미디어·엣지 워커가 쓸 드롭인 no_std/wasm 라이브러리). 공식 스위트 270 케이스(양성 234·음성 36) **0 불일치**.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 공식 적합성 스위트**: `uritemplate-test`는 스펙 저자가 관리하고 모든 구현이 자가 인증에 쓰는 스위트. 기대 출력이 JSON에 **공개**돼 있어(순서 미지정 시 허용답 집합 포함) 별도 구현을 돌릴 필요 없이 기대값 자체가 오라클 → 제3자가 `gen.py`로 재검증.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe)`·wasm32 빌드되는 Rust URI Template 확장기가 (기존 `uritemplate`/`uri_templates` 크레이트들과 달리) 공식 스위트 전체를 통과하면서 의존성 0. API 클라이언트·엣지 워커·WASM 샌드박스에 공급망 표면 없이 투입. 수요 5년+ 확실. AI 불필요.
- **핵심 재현 난제**: (a) 리터럴은 unreserved∪reserved와 기존 `%XX` 삼중자 보존·그 외 인코딩(공식 스위트는 ABNF가 누락한 `'`도 리터럴로 유지), (b) 연산자 표(first/sep/named/ifemp/allow), (c) U vs U+R 인코딩(+·#는 reserved 허용+삼중자 보존, lone `%`→`%25`), (d) prefix는 **유니코드 코드포인트** N개(멀티바이트 정확: `{greek:1}`→`%CE%B1`), (e) explode는 list=멤버/map=key=value(키 인코딩), (f) 무효 템플릿 거부(잘못된 연산자·varname·prefix·복합값 prefix·미종결 중괄호).
- **정직한 스코프**: 공식 스위트와 정확히 일치(확장만; 역연산 match/파싱은 스코프 외). 변수값은 문자열/리스트/연관배열(숫자는 문자열화).

### 3. Micro-PoC 실측 결과 (research/round31/uritemplate/)
- 오라클: 공식 JSON 4종(spec-examples·by-section·extended·negative)을 벤더링. `gen.py`가 그룹별 {변수, 케이스}로 `crates/uritemplate/tests/corpus.rs` 생성(Exp::One/Any/Invalid).
- `make verify.uritemplate`: 270 케이스(양성 234·음성 36, 4개 레벨 전부)가 공식 스위트와 일치, **0 불일치**.
- 강건성: 랜덤 템플릿 40만, 무패닉·결정론·성공 전개는 ASCII(올바른 percent-인코딩).
- 이터레이션: 리터럴 `'`(및 reserved 집합)이 인코딩되던 2건 → is_literal_ascii를 unreserved∪reserved로 수정 → 0 불일치.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: 공식 uritemplate-test 270 케이스 전부 통과. ✓
3. robustness: 랜덤 40만 무패닉·결정론·ASCII 출력. ✓
4. verify-full: 공식 스위트 JSON 재취득 후 `gen.py`로 코퍼스 재생성.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
공식 스위트 케이스별 차분 → 규칙 수정 → 270 코퍼스 + 40만 강건성 재검. 리터럴/값 인코딩 집합 경계, 연산자 표, prefix 코드포인트, explode list/map 비대칭, 무효 문법 거부가 토큰을 가장 많이 먹는다. 종료: 전 스위트 0 불일치 유지.

---

## 발굴 광맥 메모 (31차)
- 공급망/식별자 레이어(purl·spdx)에서 **웹/API 인프라**(URI Template)로 인접 확장. 공식 적합성 스위트 = 지금까지 중 가장 크리스프한 오라클(실행 프로세스 불필요).
- CPE는 오라클 부적합으로 보류 — "오라클 품질이 타깃 선정을 좌우한다"는 방법론 재확인(§1·§2의 수 초 내 제3자 검증 가능성).
- 다음 인접 광맥: RFC 3986 URI 참조 분해·정규화(공식 예제 다수), RFC 6901 JSON Pointer(JSON 스펙 예제), JSON Patch(RFC 6902, 공식 테스트 스위트 json-patch-tests), Content-Security-Policy 파싱 — 모두 공식 예제/스위트 보유.
