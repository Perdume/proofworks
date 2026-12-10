# CANDIDATES-35 — Phase 0 35차 발굴 (RFC 7386 JSON Merge Patch) + 구현

2026-12-09. 생존 1개: jsonpatch::merge_patch(①). 34차 `crates/jsonpatch`를 확장(새 크레이트 아님 — JSON 모델·파서·직렬화기 재사용; 30차 spdx+satisfies와 동일 패턴). `make verify.jsonpatch` 통과. 근거는 `research/round35/`.

**자율 선정** 타깃. 34차 JSON Patch(RFC 6902, 명시적 연산 시퀀스)의 자매 표준인 **JSON Merge Patch(RFC 7386)** — `application/merge-patch+json` 미디어 타입으로 HTTP PATCH·설정 오버레이에 널리 쓰인다. 오라클은 **RFC 7386 부록 A 권위 표 + npm `json-merge-patch` 레퍼런스 차분**(랜덤 4000 케이스; 28·29차 차분 패턴). 경로 의존 금지 규칙상 jsonpatch 크레이트 안에서 기존 JSON 모델을 공유한다.

---

## ① jsonpatch::merge_patch — 무의존 RFC 7386 JSON Merge Patch

### 1. 한 줄 정의 및 난제-도구 결합 구조
오버레이 문서를 재귀 병합하는 무의존 함수: 패치가 객체면 `null` 멤버는 키 제거, 그 외 멤버는 치환 또는 (중첩 객체면) 병합; 패치가 객체가 아니면(배열 포함) 대상을 통째로 치환. 절대 실패하지 않음. "난제"는 **공식 부록 + 레퍼런스 구현과 완전 일치하는 재귀 의미론** — 특히 타입 변화(객체↔비객체 시 대상 폐기), 배열 비병합, 중첩 null 제거. 이게 곧 도구 가치(HTTP PATCH 서버·설정 오버레이·k8s). 부록 15 + 차분 4000 = 4015 케이스 **0 불일치**.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = RFC 부록 + 레퍼런스 차분**: RFC 7386 부록 A는 (원본, 패치)→결과의 권위 표. `probe.js`가 이 15 케이스를 npm `json-merge-patch`로 적용해 **레퍼런스가 RFC와 일치함을 먼저 단언**(불일치 시 즉시 실패)하여 오라클을 표준에 고정하고, 이어 랜덤 4000 케이스를 생성. 제3자가 `gen.py`(+node) 재실행으로 재검증.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32 빌드되는 RFC 7386 구현이 부록과 레퍼런스 전부와 일치하면서 의존성 0. 34차 JSON Patch와 **한 크레이트**로 두 PATCH 표준(6902·7386)을 모두 제공 → HTTP 서버에 공급망 표면 없이 투입.
- **재귀 의미론 난제**: (a) 패치 객체의 `null`→키 제거(없으면 무시), (b) 비-null 멤버는 대상 멤버와 재귀 병합(대상에 없으면 Null에서 시작), (c) 대상이 객체 아님 + 패치 객체 → 대상 폐기 후 빈 객체에서 시작(중첩 null은 무시됨: `{} + {"a":{"bb":{"ccc":null}}}` → `{"a":{"bb":{}}}`), (d) 패치가 배열/스칼라/null → 통째 치환, (e) 배열은 절대 병합 안 함.
- **정직한 스코프**: RFC 7386과 정확히 일치. 34차 JSON 모델·파서·직렬화기 재사용(경로 의존 금지 → 같은 크레이트 내 확장).

### 3. Micro-PoC 실측 결과 (research/round35/jsonmergepatch/)
- 오라클: `probe.js`가 RFC 부록 15 + 랜덤 4000(작은 키공간 {a,b,c,d}·중첩·배열·null 편중)을 npm `json-merge-patch`로 적용해 `out.json` 생성. `gen.py`가 `crates/jsonpatch/tests/merge_corpus.rs`(4015 케이스) 생성.
- `make verify.jsonpatch`: merge 4015 케이스 **0 불일치** + 34차 RFC6902 108 케이스 0 불일치 동시 유지.
- 속성: null-free 패치 멱등, 비객체 패치 통째 치환, 배열 비병합(문서화 테스트).
- 이터레이션: 재귀 정의를 그대로 옮겨 **첫 실행에서 4015/4015 0 불일치**. 레퍼런스가 RFC 부록과 일치함을 probe 단계에서 선검증.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: RFC 7386 부록 + 레퍼런스 차분 4015 케이스 0 불일치. ✓
3. oracle: 기존 RFC 6902 108 케이스 0 불일치 유지. ✓
4. documented: 멱등·통째 치환·배열 비병합. ✓
5. verify-full: RFC6902 스위트 + RFC7386 레퍼런스(node) 재취득 후 코퍼스 재생성.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
레퍼런스 차분 케이스별 → 규칙 수정 → 4015 코퍼스 재검. 타입 변화 시 대상 폐기, 중첩 null 제거, 배열 비병합이 토큰을 가장 많이 먹는 경계. 종료: 부록+차분 0 불일치 유지.

---

## 발굴 광맥 메모 (35차)
- JSON Patch(6902)에 **자매 표준 Merge Patch(7386)**를 한 크레이트로 결합 — HTTP PATCH 두 미디어 타입을 모두 커버. RFC 부록을 레퍼런스로 고정한 뒤 차분 생성하는 "표준-고정 차분" 패턴.
- 인접 광맥: relative JSON Pointer, JSONPath(RFC 9535 CTS — 대형, 필터/함수/I-Regexp 필요), JSON Schema(JSON-Schema-Test-Suite — 대형), JSON Canonicalization Scheme(RFC 8785, 공식 테스트 데이터).
- JSON 계열(파서 jsonguard·포인터/패치/머지 jsonpatch)이 한 레이어로 성숙 — 다음은 쿼리(JSONPath)나 정규화(JCS).
