# CANDIDATES-38 — Phase 0 38차 발굴 (RFC 3492 Punycode) + 구현

2026-12-09. 생존 1개: punycode(①). 새 크레이트 `crates/punycode`. `make verify.punycode` 통과. 근거는 `research/round38/`.

**자율 선정** 타깃. 37차까지 RFC 4648 코덱 계열(base64/base32)을 마친 뒤의 인접 — **RFC 3492 Punycode(Bootstring) 트랜스코딩**. IDN(`xn--`)의 ASCII 호환 인코딩 변환 계층(UTS-46 매핑/검증은 별도). 오라클은 **CPython `punycode` 코덱 + node `punycode.js`(인코드 일치) + RFC 3492 §7.1 권위 예제**. "난제"의 핵심은 **가변길이 정수·bias 적응·코드포인트 삽입 정렬로 이뤄진 Bootstring 알고리즘을 CPython/punycode.js와 완전히 일치시키되, 오버플로를 전수 체크하고 비-스칼라(서로게이트) 출력을 거부**하는 것. 개발 가치: `idna`/`unicode-*` 크레이트 의존 없이 IDN 레이블 변환.

---

## ① punycode — 무의존 RFC 3492 Punycode 트랜스코딩

### 1. 한 줄 정의 및 난제-도구 결합 구조
유니코드 문자열 ↔ Punycode를 변환하는 무의존 코덱(`encode`/`decode`, 왕복=항등). "난제"는 Bootstring(base 36·tmin 1·tmax 26·skew 38·damp 700·bias 72·n0 0x80)의 **가변길이 정수 인코딩 + bias 적응 + 삽입 정렬**을 레퍼런스(CPython/punycode.js)와 바이트 단위로 일치시키는 것. 여기에 **모든 산술 오버플로 체크**(적대적 입력 → `Overflow`, 패닉 없음)와 **비-스칼라 거부**(디코드가 서로게이트를 내지 않음)를 더한다. 이게 곧 도구 가치: 공급망 표면 0으로 IDN 변환.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 두 독립 레퍼런스 + 권위 예제**: CPython `str.encode("punycode")`와 node `punycode.js`가 랜덤 코드포인트 4000(ASCII+BMP+astral)에서 완전 일치(두 독립 오라클). RFC 3492 §7.1 순수 스크립트 예제(Arabic A·Chinese B)로 고정 — RFC의 혼합 대소문자 예제는 **선택적 case-flag 기능**에 의존해 주류 구현 어디도 재현하지 않으므로(= 변환 변종) 제외.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32 빌드되는 RFC 3492 변환기. 기존 Rust는 `idna`+`unicode-normalization`+`unicode-bidi` 등 무거운 트리를 끌어온다. 이 크레이트는 변환 계층만 **의존성 0**으로 제공(UTS-46은 별도 명시).
- **하드닝 난제(발견)**: CPython 디코드는 일부 입력에서 **lone surrogate**(Python str엔 합법, 유니코드 스칼라·도메인·Rust `char`엔 불법)를 생성한다. 이 크레이트는 이를 `InvalidCodePoint`로 거부 — 디코드 코퍼스에서 3건. 즉 **엄격히 더 안전**(비-스칼라를 절대 생성하지 않음). 오버플로도 u32 전수 체크로 패닉/오답 대신 `Overflow`.
- **정직한 스코프**: RFC 3492 변환과 정확히 일치. case-flag·UTS-46 매핑/검증은 스코프 밖(명시). 디코드는 대문자 숫자도 수용(RFC).

### 3. Micro-PoC 실측 결과 (research/round38/punycode/)
- probe.py + node: 랜덤 4000 코드포인트에서 CPython=node (0 불일치), §7.1 A·B 재현.
- gen.py → `crates/punycode/tests/corpus.rs`: ENC 8002(왕복 검증) + DEC 14937(3068 거부).
- `make verify.punycode`: 인코드 **8002/8002** · 디코드 **14937/14937 0 불일치**(3068 무효 거부 + 서로게이트 생성 입력 3건 비-스칼라 거부) + 강건성(랜덤 유니코드 100만 왕복, 랜덤 ASCII 100만 디코더 무패닉).
- 이터레이션: 인코드는 첫 빌드에서 8002/8002. 유일한 디코드 발산은 CPython의 서로게이트 생성 — 우리의 `InvalidCodePoint` 거부가 올바른(더 엄격한) 동작임을 확정.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle(encode): CPython + §7.1 A·B, 왕복 검증, 0 불일치. ✓
3. oracle(decode): CPython 차분 14937 완전 일치(무효·비-스칼라 거부 포함), 0 불일치. ✓
4. robustness: 유니코드 100만 왕복 + ASCII 100만 무패닉. ✓
5. documented: 왕복·전-ASCII 구분자·빈 문자열·오류 케이스. ✓
6. verify-full: gen.py 재실행으로 CPython 오라클 재생성(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분 케이스별 → Bootstring 파라미터/삽입·bias 로직 수정 → 8002+14937 코퍼스 재검. bias 적응(`adapt`), threshold `t=k-bias` 경계, 가변길이 정수 자릿수, 오버플로 체크, 비-스칼라 거부가 토큰을 가장 많이 먹는 경계. 종료: 두 레퍼런스 + §7.1 + 왕복 0 불일치 유지.

---

## 발굴 광맥 메모 (38차)
- 코덱 계열(base64/base32)에서 **국제화(IDN) 변환**으로 인접 확장. "두 독립 레퍼런스 완전 일치 + 권위 예제 고정 + 하드닝(오버플로/비-스칼라 거부)" 패턴. case-flag 같은 선택적 스펙 기능을 주류 구현 기준으로 정직하게 제외.
- 전이: punycode는 full IDNA(UTS-46 ToASCII/ToUnicode, 10차 idnaguard)의 핵심 부품 — UTS-46 매핑/검증을 얹으면 호모글리프 판정까지 확장 가능.
- 인접 광맥: relative JSON Pointer, JSONPath(RFC 9535 CTS), JSON Schema(JSON-Schema-Test-Suite), dCBOR/CDE(RFC 8949 §4.2.2), COSE(RFC 9052), RFC 3986 URI 참조 분해·정규화, RFC 7239 Forwarded, RFC 8288 Link, UTS-46 IDNA 매핑.
