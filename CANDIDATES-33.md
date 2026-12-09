# CANDIDATES-33 — Phase 0 33차 발굴 (RFC 8949 CBOR 결정론적 인코딩) + 구현

2026-12-09. 생존 1개: cbor(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/cbor, `make verify.cbor` 통과). 근거는 `research/round33/`.

**자율 선정** 타깃. 32차(HTTP SF)까지 텍스트 포맷 중심이었던 흐름을 **바이너리 직렬화 + 결정론**으로 전환. CBOR는 COSE·WebAuthn/FIDO2·CoAP·임베디드의 표준 바이너리 포맷이고, RFC 8949가 **공식 테스트 벡터(Appendix A)**를 hex로 공개한다. 디코딩 정확성뿐 아니라 "**결정론적 재인코딩이 정확한 바이트를 재현하는가**"(§4.2.1 Core Deterministic)가 서명·캐노니컬라이제이션의 핵심이라 난제-도구 결합이 선명하다(Track C: 검증된 결정론적 코어 + Track D: 공식 벡터).

---

## ① cbor — 무의존 RFC 8949 CBOR 디코더 + Core Deterministic 인코더

### 1. 한 줄 정의 및 난제-도구 결합 구조
CBOR 아이템을 `Value` 트리로 디코딩하고, 임의의 값을 RFC 8949 §4.2.1 **결정론적 형식**(최단 정수·부동소수 인코딩, definite length, 맵 키의 바이트열 사전식 정렬)으로 재인코딩하는 무의존 코어. "난제"는 **같은 값이 항상 동일 바이트를 내는 캐노니컬 인코딩** — 특히 부동소수를 값을 보존하는 최단 폭(half/single/double)으로 고르는 규칙과 맵 키 결정론적 정렬. 이게 곧 도구 가치(COSE 서명·WebAuthn·CoAP·임베디드가 쓸 드롭인 no_std/wasm 코덱). 공식 Appendix A 벡터 82개 **0 불일치**.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = RFC 공식 벡터 + 결정론 재현**: RFC 8949 Appendix A는 hex↔값을 공개하는 표준 벡터다. 각 벡터를 디코딩하고 **결정론적 재인코딩이 선호 형식 바이트를 정확히 재현**하는지(비선호 입력은 캐노니컬 형식으로 수렴) 검사 → 디코더·인코더를 한 번에 조인다. 제3자가 `gen.py` 재실행으로 수 초 내 재검증.
- **결정론이 난제-도구 직결**: 최단 부동소수 선택(1.0→half `f93c00`, 1.1→double `fb3ff1...`, 100000.0→single `fa47c35000`, 2^-24 subnormal→`f90001`, ±0·Inf·NaN 처리)과 맵 키 바이트열 정렬은 COSE/dCBOR가 **의존하는 바로 그 캐노니컬 속성**. 잘못 고르면 서명이 깨진다.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32 빌드되는 결정론적 CBOR 코덱이 공식 벡터 전부를 통과하면서 의존성 0. WebAuthn 서버·임베디드 펌웨어·WASM에 공급망 표면 없이 투입. CBOR는 COSE·CWT·CoAP 표준의 토대라 수요 5년+ 확실. AI 불필요.
- **핵심 재현 난제**: (a) 정수 최소 폭(0..23 인라인·1/2/4/8바이트)과 major 0/1 음수 표현(-2^64까지 plain, 그 밖은 bignum 태그 유지), (b) half-float **정확 표현 판정**(f64→f16은 값을 정확히 담을 때만; subnormal/normal 경계·저비트 0 검사), (c) indefinite-length 문자열·배열·맵을 definite로 캐노니컬라이즈(청크 연결·break 처리), (d) 맵 키의 인코딩 바이트열 사전식 정렬(§4.2.1; length-first 아님), (e) simple value(f4~f7·f8xx)와 undefined, (f) 태그를 해석하지 않고 보존(bignum 태그 포함)해 바이트 왕복 보장, (g) trailing data·reserved ai(28~30)·오용 break 거부.
- **정직한 스코프**: 공식 Appendix A 벡터와 정확히 일치. 디코드+결정론 인코드만. half-float은 디코드 정확·인코드는 정확-표현 가능할 때만 선택(일반 반올림 불필요). bignum 태그는 보존(정수 자동 해석 안 함).

### 3. Micro-PoC 실측 결과 (research/round33/cbor/)
- 오라클: 공식 `appendix_a.json`(82 벡터, 비선호 17)을 `suite/`에 벤더링. `gen.py`가 각 벡터의 hex·canon(선호=자기 hex, 비선호=수렴 형식)·EDN(비교 가능할 때)으로 `crates/cbor/tests/corpus.rs` 생성.
- `make verify.cbor`: 82 벡터 디코드 + 결정론 재인코딩이 canon과 **바이트 일치**, EDN 60건 일치, **0 불일치**(비선호 17건 캐노니컬라이즈 확인).
- 강건성: 랜덤 바이트열 50만 디코더 무패닉·결정론·캐노니컬 인코딩 멱등; 구성 값 20만이 encode→decode→encode 불변.
- 이터레이션: half-float 정확-판정(subnormal `f90001`·normal 경계)과 맵 키 바이트열 정렬을 벡터 포맷 분석으로 못박아 **첫 통합 실행에서 82/82 0 불일치** 달성.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: 공식 Appendix A 82 벡터 디코드+결정론 재인코딩 0 불일치. ✓
3. robustness: 랜덤 50만 무패닉·결정론·멱등 + 구성 값 20만 왕복 불변. ✓
4. documented: 최단 부동소수·맵 정렬·중첩 왕복. ✓
5. verify-full: 공식 벡터 재취득(`fetch.sh`) 후 `gen.py`로 코퍼스 재생성.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
공식 벡터별 차분 → 규칙 수정 → 82 코퍼스 + 50만/20만 강건성 재검. half-float 정확 판정(지수/가수 경계), 정수 최소 폭, indefinite→definite 수렴, 맵 키 바이트열 정렬, bignum 태그 보존이 토큰을 가장 많이 먹는다. 종료: 전 벡터 0 불일치 + 결정론 멱등 유지.

---

## 발굴 광맥 메모 (33차)
- 텍스트 포맷(URI Template·HTTP SF)에서 **바이너리 직렬화 + 결정론**으로 확장. RFC 공식 벡터 + "결정론적 재인코딩 바이트 일치"가 디코더·인코더를 동시에 조이는 가장 엄밀한 오라클 형태.
- 인접 광맥(공식 벡터/스위트 보유): dCBOR(IETF draft, CDE/§4.2.2 preferred serialization 심화), COSE(RFC 9052) 구조 인코딩, CBOR 시퀀스(RFC 8742, `decode_prefix` 기 지원), base64/base32/base16(RFC 4648 §10 벡터), RFC 7049↔8949 호환.
- 결정론적 바이너리 코어는 Track C(검증된 결정론 코어)와 Track D(공식 적합성)를 동시에 만족 — 임베디드/서명 수요가 특히 크다.
