# CANDIDATES-34 — Phase 0 34차 발굴 (RFC 6902 JSON Patch + RFC 6901 JSON Pointer) + 구현

2026-12-09. 생존 1개: jsonpatch(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/jsonpatch, `make verify.jsonpatch` 통과). 근거는 `research/round34/`.

**자율 선정** 타깃. 33차(CBOR)까지 "포맷 파싱·직렬화"였던 축을 **문서 변환 의미론(semantics)**으로 확장. JSON Patch는 JSON 문서에 대한 변경 시퀀스를 표현하는 표준(k8s·설정 관리·HTTP `PATCH` API)이고, `json-patch/json-patch-tests`는 모든 구현이 쓰는 **크로스 구현 공식 스위트**(doc·patch·expected/error를 JSON으로 공개)다. 난제-도구 결합이 선명하다(Track D: 공식 적합성 스위트 + 레퍼런스 구현).

---

## ① jsonpatch — 무의존 RFC 6902 JSON Patch 엔진 (+ RFC 6901 Pointer, 자체 JSON 파서)

### 1. 한 줄 정의 및 난제-도구 결합 구조
JSON 문서와 패치를 파싱해 6개 연산(add·remove·replace·move·copy·test)을 순서대로·원자적으로 적용하고 결과 문서 또는 명확한 오류를 돌려주는 무의존 코어. RFC 6901 JSON Pointer 해석(`~0`/`~1` 이스케이프, 배열 인덱스·`-`)과 RFC 8259 JSON 파서를 자체 포함. "난제"는 **공식 스위트의 모든 성공/오류 케이스를 정확히 재현** — 특히 오류 분기(존재하지 않는 대상, 배열 인덱스 규칙, 재귀 미생성, test 불일치)와 객체 순서 무관 심층 동치. 이게 곧 도구 가치(설정·k8s·API 패치에 쓸 드롭인 no_std/wasm 엔진). 공식 스위트 108 케이스 **0 불일치**.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 크로스 구현 공식 스위트**: `json-patch/json-patch-tests`는 언어·구현 간 적합성을 맞추려 유지되는 스위트. 각 케이스가 doc·patch·expected 또는 error를 JSON으로 **공개** → 적용 결과를 심층 동치(객체 순서 무관)로 비교, 오류 케이스는 실패 확인. 제3자가 `gen.py` 재실행으로 수 초 내 재검증.
- **의미론 재현 난제**: 성공 경로뿐 아니라 **오류 경계**가 핵심 — add는 부모가 존재해야(재귀 생성 금지), 배열 인덱스는 `0`|`[1-9][0-9]*`|`-`만(선행 0·`1e0`·음수 거부), replace/remove/test/move/copy는 대상/위치 존재 필수, missing path/value/from·null path·슬래시 없는 포인터 거부. 구현마다 갈리는 바로 그 지점을 공식 스위트가 못박는다.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32 빌드되는 JSON Patch 엔진이 공식 스위트 전부를 통과하면서 의존성 0(자체 JSON 파서 포함). 설정 파이프라인·엣지·WASM에 공급망 표면 없이 투입. JSON Patch는 k8s·HTTP API 표준이라 수요 5년+ 확실. AI 불필요.
- **핵심 재현 난제**: (a) JSON Pointer 두 단계 이스케이프(`~1`→`/` 후 `~0`→`~`, `~01`→`~1`), (b) 배열 인덱스 엄격 파싱(선행 0 거부·`-`는 add append 전용), (c) add 부모 존재 필수·객체 키 생성/치환·배열 삽입 shift, (d) move는 remove 후 add(배열 인덱스 영향)·from이 path의 진부분 접두사면 거부, (e) test 심층 동치(타입 구분: `"10"`≠`10`), (f) 객체 순서 무관 동치("rearrangements OK"), (g) 오버플로 수(1e999→inf) 거부.
- **정직한 스코프**: 공식 스위트와 정확히 일치(disabled 4건 제외 — 최상위 스칼라·"" 전체 문서 test·foreign-member-as-error의 구현 정의 케이스). 수 모델은 f64(RFC 8259 상호운용 범위; 패치 스위트에 부동소수·빅넘 값 없음).

### 3. Micro-PoC 실측 결과 (research/round34/jsonpatch/)
- 오라클: 공식 `tests.json`·`spec_tests.json`을 `suite/`에 벤더링. `gen.py`가 doc·patch·expected/error로 `crates/jsonpatch/tests/corpus.rs`(108 케이스, disabled 4 제외) 생성.
- `make verify.jsonpatch`: 108 케이스(성공 74·오류 34)가 공식 스위트와 일치, **0 불일치**.
- 강건성: 랜덤 텍스트 50만 파서 무패닉·결정론·직렬화 왕복 멱등; 랜덤 패치 30만을 랜덤 문서에 적용해 무패닉(8.4만 성공 적용은 모두 재파싱 가능 JSON 산출).
- 이터레이션: `1e999`가 `Ok(inf)`로 파싱돼 직렬화 불가 → 비유한수 거부로 수정 → 파서 왕복 멱등 달성. 오라클은 첫 실행부터 108/108.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: 공식 json-patch-tests 108 케이스 0 불일치. ✓
3. robustness: 랜덤 텍스트 50만 무패닉·멱등 + 랜덤 패치 30만 무패닉. ✓
4. documented: RFC 6901 포인터 이스케이프·RFC 6902 move/test. ✓
5. verify-full: 공식 스위트 재취득(`fetch.sh`) 후 `gen.py`로 코퍼스 재생성.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
공식 스위트 케이스별 차분 → 규칙 수정 → 108 코퍼스 + 50만/30만 강건성 재검. 배열 인덱스 규칙, add 부모 존재/재귀 금지, move remove-후-add 인덱스, 포인터 이스케이프, 심층 동치 타입 구분이 토큰을 가장 많이 먹는다. 종료: 전 스위트 0 불일치 + 파서 왕복 멱등 유지.

---

## 발굴 광맥 메모 (34차)
- "포맷 파싱"(URI Template·HTTP SF·CBOR)에서 **문서 변환 의미론**(JSON Patch)으로 확장. 크로스 구현 공식 스위트 = 성공과 **오류 경계**를 동시에 못박는 오라클.
- 인접 광맥(공식 스위트/예제 보유): JSON Merge Patch(RFC 7386, 자체 예제), JSON Pointer 단독(RFC 6901, 이미 포함)·relative JSON Pointer, JSONPath(RFC 9535, CTS 공식 적합성 스위트 — 대형), JSON Schema(JSON-Schema-Test-Suite — 대형), I-JSON(RFC 7493).
- 자체 JSON 파서는 jsonguard(엄격 파서+상호운용 결함 탐지)와 상보적 — 여기선 Patch 의미론의 토대로만 쓴다(경로 의존 금지 규칙 때문에 재구현).
