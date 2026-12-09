# CANDIDATES-32 — Phase 0 32차 발굴 (RFC 8941 HTTP Structured Fields) + 구현

2026-12-09. 생존 1개: sfield(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/sfield, `make verify.sfield` 통과). 근거는 `research/round32/`.

**자율 선정** 타깃. 31차에서 "공식 적합성 스위트 = 가장 크리스프한 오라클"을 재확인했고, 그 광맥을 웹/API 인프라 레이어에서 한 단계 더 밀어붙임. HTTP 워킹그룹이 직접 관리하는 `httpwg/structured-field-tests`는 기대 파싱값과 **정규 직렬화 문자열**을 JSON으로 공개하므로, 파서와 직렬화기를 **한 번에** 검증할 수 있다(수용 입력은 정규형으로 재직렬화, 거부 입력은 실패). 제3자가 `gen.py` 재실행으로 수 초 내 진위 판별 가능(Track B: 형식 문법 파서 + 공식 적합성).

---

## ① sfield — 무의존 RFC 8941 HTTP Structured Fields 파서·직렬화기

### 1. 한 줄 정의 및 난제-도구 결합 구조
HTTP Structured Field Values(RFC 8941)의 세 최상위 타입(Item·List·Dictionary)과 그 하위 bare item(Integer·Decimal·String·Token·Byte Sequence·Boolean)·파라미터·inner list를 파싱하고, 임의의 파싱 결과를 RFC가 규정한 **정규형**으로 재직렬화하는 무의존 코어. `Cache-Status`·`Priority`·`Accept-CH`·`Client-Hint`·`Signature`/`Signature-Input` 등 현대 HTTP 헤더의 데이터 모델이다. 난제(공식 스위트 완전 통과)가 곧 도구 가치(프록시·CDN·게이트웨이·엣지 워커가 쓸 드롭인 no_std/wasm 라이브러리). 공식 스위트 807 케이스(거부 538·can-fail 5·정규형 왕복 264) **0 불일치**.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = HTTP WG 공식 스위트**: `httpwg/structured-field-tests`는 스펙을 관리하는 바로 그 워킹그룹의 스위트로, 모든 구현이 자가 인증에 쓴다. 각 케이스가 `raw`(와이어 값)·`header_type`·`expected`(파싱값)·`canonical`(정규 직렬화)·`must_fail`/`can_fail`을 JSON으로 **공개** → 기대값 자체가 오라클, 별도 프로세스 불필요. 제3자가 `gen.py`로 재검증.
- **파서·직렬화기 동시 검증**: `canonical`은 파싱값에서 유도되므로 "파싱 → 재직렬화 == canonical"이 둘 다를 한 번에 조인다. 잘못 파싱하면 다른 문자열로 재직렬화돼 즉시 걸린다. 그래서 807 케이스가 단순 수용/거부가 아니라 **왕복 동치**까지 못 박는다.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32 빌드되는 Rust SF 구현이 공식 스위트 전체를 통과하면서 의존성 0. 프록시·게이트웨이·WASM 샌드박스에 공급망 표면 없이 투입. HTTP 헤더가 구조화 필드로 이행 중이라 수요 5년+ 확실. AI 불필요.
- **핵심 재현 난제**: (a) 최상위 래퍼는 **SP만** 스트립하지만 list/dict 구분자는 OWS(SP+HTAB) 스트립(`" \t 1"` item은 실패, `"1\t,\t42"` list는 통과), (b) Decimal은 정수부 ≤12·소수부 ≤3자리, **이진 부동소수 금지** → 천분의 1 단위 i64로 정확 저장·trailing zero 트림(`1.20`→`1.2`, `1.0` 최소 1자리 유지), (c) Integer ≤15자리 범위, (d) Token 첫 글자 ALPHA/`*`·이후 tchar∪`:`∪`/`, (e) Byte Sequence는 **엄격 표준 base64**(길이 4배수·패딩은 말미에만·패딩 비트 0 강제 → `:iZ==:` 같은 비정규 수용 시 재직렬화 불일치하므로 거부해야 통과), (f) Dictionary 중복 키는 **첫 위치 유지·마지막 값 승리**(`a=1,b=2,a=3`→`a=3, b=2`), (g) Boolean-true 축약 직렬화(dict `b=?1`→`b`, 파라미터 `;a`), (h) inner list 멤버 간 SP 구분.
- **정직한 스코프**: 공식 스위트와 정확히 일치. 파싱+직렬화만(HTTP 메시지 I/O·헤더 조합은 호출자 몫; 다만 다중 필드 라인은 `", "` 조합 입력으로 스위트가 검증).

### 3. Micro-PoC 실측 결과 (research/round32/sfield/)
- 오라클: 공식 JSON 11종(item·number·string·token·binary·boolean·list·dictionary·examples·key-generated 640·large-generated 11)을 `suite/`에 벤더링. `gen.py`가 `raw`를 `", "`로 조합한 입력·`header_type`·`must_fail`/`can_fail`·`canonical`로 `crates/sfield/tests/corpus.rs`(807 케이스) 생성.
- `make verify.sfield`: 807 케이스(거부 538·can-fail 5·정규형 왕복 264)가 공식 스위트와 일치, **0 불일치**.
- 강건성: 랜덤 입력 40만, 무패닉·결정론·정규형 **멱등**(파싱→직렬화→재파싱이 동일 값; 고정점). 파싱 성공 통계: item 5,898·list 16,279·dict 11,545.
- 처리량: 현실 헤더(Cache-Status·Priority·inner-list·byte-seq) 파싱+직렬화 **2.70 M ops/s**(단일 코어, release; `cargo test -p sfield bench_throughput -- --ignored` 재현).
- 이터레이션: 설계 단계에서 base64 패딩 비트 0 강제·최상위 SP-only vs OWS 구분·Decimal 천분위 저장을 스위트 포맷 분석으로 못박아 **첫 빌드에서 807/807 0 불일치** 달성.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: 공식 structured-field-tests 807 케이스 전부 통과(0 불일치). ✓
3. robustness: 랜덤 40만 무패닉·결정론·정규형 멱등. ✓
4. documented: RFC 8941 dict·inner-list·byte-seq 예제가 공개 API로 왕복. ✓
5. verify-full: 공식 스위트 JSON 재취득(`fetch.sh`) 후 `gen.py`로 코퍼스 재생성.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
공식 스위트 케이스별 차분 → 규칙 수정 → 807 코퍼스 + 40만 강건성 재검. base64 엄격성(패딩·비트), Decimal 정규화(trailing zero·범위), 최상위 SP vs 내부 OWS, 중복 키 위치/승리 규칙, Boolean 축약 직렬화, token/key 문법 경계가 토큰을 가장 많이 먹는다. 종료: 전 스위트 0 불일치 유지.

---

## 발굴 광맥 메모 (32차)
- 웹/API 인프라 레이어를 URI Template(31차)에서 **HTTP 헤더 데이터 모델**(RFC 8941)로 확장. HTTP WG 공식 스위트는 기대 파싱값 **더하기** 정규 직렬화를 공개 → 파서·직렬화기를 한 스위트로 동시 검증(지금까지 중 가장 엄밀한 오라클 형태).
- 다음 인접 광맥(모두 공식 예제/스위트 보유): RFC 9651(SF 개정 — Date·Display String 추가, 동일 스위트 확장), RFC 3986 URI 참조 분해·정규화, RFC 6901 JSON Pointer, JSON Patch(RFC 6902, json-patch-tests), RFC 7239 Forwarded, structured `Link` 헤더(RFC 8288).
- CPE는 여전히 오라클 부적합으로 보류(신뢰할 유지보수 라이브러리 확보 시 복귀).
