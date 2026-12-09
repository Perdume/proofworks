# CANDIDATES-37 — Phase 0 37차 발굴 (RFC 4648 strict base32/base32hex) + 구현

2026-12-09. 생존 1개: base32(①). 새 크레이트 `crates/base32`. `make verify.base32` 통과. 근거는 `research/round37/`.

**자율 선정** 타깃. 13차 `b64strict`(base64 정규형 코덱)의 자매 — **RFC 4648 strict base32 + base32hex**. 오라클은 **CPython `base64`(b32/b32hex) + Go `encoding/base32`**(인코드 일치) + **RFC 4648 §10 권위 벡터**. "난제"의 핵심은 **base32 malleability** — RFC 4648 §3.5가 부분 블록 마지막 문자의 잔여 비트를 0으로 요구하지만 두 대표 디코더가 이를 강제하지 않아 서로 다른 문자열이 같은 바이트로 디코딩된다. 정규형 전용 디코더로 이 비정규(malleable) 별칭을 전부 거부한다. 개발 가치: TOTP/2FA 시크릿·콘텐츠 주소·중복제거·서명 입력의 base32 검증.

---

## ① base32 — 무의존 RFC 4648 strict base32/base32hex 코덱

### 1. 한 줄 정의 및 난제-도구 결합 구조
RFC 4648 base32/base32hex를 인코딩(대문자·`=` 패딩)하고, **정규형만** 디코딩하는 무의존 코덱. 모든 바이트열에 정확히 하나의 수용 문자열이 대응하고 `decode`는 그 집합으로의 전단사. "난제"는 **base32 malleability 제거** — §3.5가 요구하는 "마지막 데이터 문자의 잔여 비트 = 0"을 CPython·Go 둘 다 강제하지 않아 `MY======`와 `MZ======`가 똑같이 `0x66`으로 디코딩된다(별칭). 이게 곧 도구 가치: 2FA 시크릿 비교/중복제거/서명에서 **유일 정규형**이 필요하다. `DecodeError`가 비정규 사유를 분류해 린트 역할.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 실제 런타임 디코더 + 권위 벡터**: CPython `base64.b32decode`/`b32hexdecode`와 Go `encoding/base32`가 인코드에서 완전 일치(신뢰 오라클). RFC 4648 §10 벡터로 고정. 디코드는 두 런타임이 **비정규 입력을 수용**함을 실측(probe)으로 규명해 "거부해야 할 집합"을 정의.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32 빌드되는 strict base32. 기존 Rust `base32`/`data-encoding` 크레이트는 malleability 거부가 기본이 아니거나 의존/빌더가 무겁다. 13차 b64strict(base64)와 짝을 이뤄 **RFC 4648 두 코덱을 공급망 표면 0으로** 제공.
- **malleability 난제(핵심 커널)**: 부분 블록(1·2·3·4바이트 = 2·4·5·7 데이터 문자)마다 잔여 비트 수(2·4·1·3)가 다르고, 그 비트가 0이 아니면 거부. 차분 코퍼스에서 **CPython이 base32 9547/26383·base32hex 2471/6767 비정규 문자열을 수용**(우리는 전부 거부). 추가로 패딩 개수(0·1·3·4·6만 유효)·`=` 위치·대문자 전용·길이 8배수를 강제.
- **정직한 스코프**: RFC 4648와 정확히 일치. 소문자 수용·관대 디코딩은 비제공(strict 전용). base64는 13차 b64strict가 담당.

### 3. Micro-PoC 실측 결과 (research/round37/base32/)
- probe.py: §10 벡터 통과, `b32decode("MZ======")==b32decode("MY======")==0x66`, 랜덤 부분블록 **152712/200000가 비정규인데 CPython 수용**. probe.go: Go도 동일(`MZ======`→`0x66`→재인코딩 `MY======`).
- gen.py → `crates/base32/tests/corpus.rs`: ENC 2507 + DEC_STD 26383 + DEC_HEX 6767.
- `make verify.base32`: 인코드 2507/2507 · 디코드 26383/26383·6767/6767 **0 불일치**(정규 왕복 13421+3411, 비정규 거부 9547+2471) + **전수 증명**(0..=3바이트 꼬리 전단사 + 32개 마지막 심볼 전수 잔여비트 거부) + 강건성(랜덤 텍스트 200만 무패닉·수용=정규, 랜덤 바이트 100만 왕복).
- 이터레이션: 첫 빌드에서 RFC 벡터·양 차분 0 불일치. 전수 꼬리 테스트가 각 부분블록 유형의 잔여비트 결정을 전 심볼에 대해 확정.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle(encode): CPython base64 + RFC §10, 0 불일치. ✓
3. oracle(decode): CPython 차분에서 정규 집합 완전 일치·비정규 전부 거부, 0 불일치. ✓
4. oracle(exhaustive): 부분블록 전단사 + 마지막 심볼 전수 잔여비트 거부. ✓
5. robustness: 200만 텍스트 수용=정규 + 100만 바이트 왕복. ✓
6. verify-full: gen.py 재실행으로 CPython 오라클 재생성(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분/전수 케이스별 → 잔여비트·패딩 규칙 수정 → 26383+6767 코퍼스 + 전수 꼬리 재검. 부분블록별 잔여비트 수, 패딩 개수 유효집합(0·1·3·4·6), `=` 위치, 길이 8배수가 토큰을 가장 많이 먹는 경계. 종료: 권위 벡터 + 양 차분 + 전수 0 불일치 유지.

---

## 발굴 광맥 메모 (37차)
- 13차 b64strict(base64)에 **자매 base32**를 더해 RFC 4648 코덱 계열 완성. "실제 런타임 디코더가 비정규를 수용 → strict 정규형이 가치"라는 b64strict 패턴의 재현(이번엔 malleability가 trailing-bit에 집중).
- 전이 가능 커널: "정규형 전단사 + 잔여비트/패딩 강제"는 base64url·base16(hexguard는 소유)·Crockford base32·z-base-32 등으로 확장 가능.
- 인접 광맥: relative JSON Pointer, JSONPath(RFC 9535 CTS), JSON Schema(JSON-Schema-Test-Suite), dCBOR/CDE(RFC 8949 §4.2.2, 33차 cbor 확장), COSE(RFC 9052), RFC 3986 URI 참조 분해·정규화, RFC 7239 Forwarded, RFC 8288 Link.
