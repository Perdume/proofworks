# CANDIDATES-36 — Phase 0 36차 발굴 (RFC 8785 JSON Canonicalization Scheme) + 구현

2026-12-09. 생존 1개: jcs(①). 새 크레이트 `crates/jcs`. `make verify.jcs` 통과. 근거는 `research/round36/`.

**자율 선정** 타깃. JSON 계열(파서 jsonguard·포인터/패치/머지 jsonpatch)이 성숙한 뒤의 다음 레이어인 **정규화** — **JSON Canonicalization Scheme(RFC 8785, JCS)**. JSON 값을 단일 정준 바이트열로 바꿔 서명·해시의 입력으로 삼는다(서명 JSON·검증가능 자격증명의 기반). 오라클은 **cyberphone/json-canonicalization 공식 테스트 데이터(스펙 저자 관리) + ECMAScript `JSON.stringify` 숫자 포맷 차분**. "난제"의 핵심은 **ECMAScript `Number::toString`과 비트 단위로 일치하는 숫자 포맷** — 특히 정확한 등거리(halfway tie)에서 Rust 최단-부동소수 포매터가 ECMAScript와 갈리는 지점을 **정확한 big-integer tie 판정기**로 메운 것.

---

## ① jcs — 무의존 RFC 8785 JSON Canonicalization Scheme

### 1. 한 줄 정의 및 난제-도구 결합 구조
JSON 텍스트를 RFC 8785 정준형으로 바꾸는 무의존 함수: 파싱 → (공백 제거·객체 키 UTF-16 코드유닛 정렬·숫자 ECMAScript 포맷·문자열 최소 이스케이프)로 재직렬화. "난제"는 **ECMAScript `Number::toString`(= `JSON.stringify` 숫자 출력)과 완전히 같은 부동소수 포맷** — 최단 왕복 자릿수 선택에서 Rust 표준 포매터와 ECMAScript가 **정확한 등거리에서 서로 다른 방향으로 반올림**(ECMAScript는 짝수로, Rust는 홀수로)하는 지점을 정확히 재현해야 한다. 이게 곧 도구 가치: 같은 데이터에서 양쪽이 **같은 바이트열**을 내야 서명/해시가 상호검증된다(JWS·검증가능 자격증명·결정론 로그). 공식 파일 벡터 6건 + 숫자 차분 30032건 **0 불일치**.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 공식 테스트 데이터 + 레퍼런스 차분**: cyberphone/json-canonicalization(RFC 8785 스펙 저자 관리)의 input/output 쌍 6건이 권위 벡터. 추가로 node `JSON.stringify`로 랜덤·엣지 더블 30026건을 포맷해 **ECMAScript 레퍼런스에 직접 고정**(0.002/4.5e-7/큰 지수/서브노멀/최대·최소 더블·정확 등거리 편중). 제3자가 `gen.py`(+node) 재실행으로 재검증.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32 빌드되는 RFC 8785 구현. 기존 Rust JCS 크레이트는 `serde_json`·`ryu`·`itoa` 등에 의존한다 — 서명/정규화 코어에 공급망 표면이 붙는다. jcs는 자체 JSON 파서(34차 설계 재사용)와 자체 숫자 포매터로 **의존성 0**.
- **ECMAScript 숫자 난제(핵심 커널)**: Rust의 최단-부동소수 포매터는 "최단이면서 왕복하는 10진 표현"을 고르지만, **정확히 두 10진 표현에서 등거리인 더블**에서는 ECMAScript(round-half-to-even)와 Rust(홀수 택)가 마지막 자릿수에서 갈린다. 30032건 차분에서 실제로 4건이 이 경계로 드러났고(python `Fraction`으로 정확 등거리임을 확인), **정확 big-integer 판정기**(`halfway_partner`/`eq_scaled`/base-2³² `Big`)로 `2a == C·10^p` 형태 등거리를 무오차 검출해 짝수로 보정 → 30032/30032 0 불일치.
- **정직한 스코프**: RFC 8785와 정확히 일치. I-JSON 수 범위(비유한수 거부)·UTF-16 키 정렬·제어문자 `\u00xx` 이스케이프. serde 플러그인·숫자 외 로케일 등은 스코프 밖(명시).

### 3. Micro-PoC 실측 결과 (research/round36/jcs/)
- 오라클: `fetch.sh`가 cyberphone 저장소 input/output 6쌍을 받고, `numbers.js`(node)가 랜덤+엣지 더블 30026개를 `JSON.stringify`로 포맷해 `numbers.tsv`(비트, 기대문자열) 생성. `gen.py`가 `crates/jcs/tests/corpus.rs`(6 파일케이스 + 30032 숫자) 생성.
- 프로토타입 선검증: 숫자 커널을 std 프로토타입으로 먼저 깎아 ~20만 node-차분 더블 0 불일치 확인 후 크레이트로 이식(하드 커널 디리스킹).
- `make verify.jcs`: 공식 파일 벡터 **6/6 0 불일치** + ECMAScript 숫자 차분 **30032/30032 0 불일치**.
- 강건성: 랜덤 텍스트 500,000건 파서 무패닉·결정론·정규화 멱등(6,026건이 정규화로 변형됨) + 랜덤 더블 1,000,000건 포맷 무패닉·유한값 정확 왕복.
- 이터레이션: 숫자 포맷에서 4/30032 불일치 → 정확 등거리임을 `Fraction`으로 규명 → big-integer tie 판정기 구현 → 0 불일치. 가장 토큰 많이 먹은 경계.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: cyberphone 공식 파일 벡터 6/6 0 불일치. ✓
3. oracle: ECMAScript `JSON.stringify` 숫자 차분 30032/30032 0 불일치. ✓
4. documented: 공백 제거·키 정렬·숫자/문자열 정규화. ✓
5. robustness: 50만 텍스트 멱등 + 100만 더블 왕복. ✓
6. verify-full: cyberphone 벡터 + node 숫자 레퍼런스 재취득 후 코퍼스 재생성(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
node 차분 케이스별 → 숫자 포매터/등거리 판정 수정 → 30032 코퍼스 재검. 정확 등거리(round-half-to-even), 지수/고정 표기 경계(k≤n≤21·0<n≤21·-6<n≤0·그 외 지수), 서브노멀·최대 더블이 토큰을 가장 많이 먹는 경계. 종료: 공식 벡터 + 차분 0 불일치 유지.

---

## 발굴 광맥 메모 (36차)
- JSON 레이어가 **파싱(jsonguard) → 포인터/패치/머지(jsonpatch) → 정규화(jcs)**로 성숙. JCS는 "표준-고정 차분"에 더해 **ECMAScript 레퍼런스 고정 숫자 차분**이라는 새 오라클 유형 — 부동소수 정준화는 big-integer 정확 산술이 코어가 되는 드문 케이스.
- 재사용된 "최단-부동소수 vs 명세 반올림" 커널은 다른 정준화(예: dCBOR 숫자, 서명 입력)에도 전이 가능.
- 인접 광맥: relative JSON Pointer, JSONPath(RFC 9535 CTS — 대형, 필터/함수/I-Regexp 필요), JSON Schema(JSON-Schema-Test-Suite — 대형), dCBOR/CDE(RFC 8949 §4.2.2, 33차 cbor 확장 가능), COSE(RFC 9052), RFC 3986 URI 참조 분해·정규화, RFC 7239 Forwarded, RFC 8288 Link.
