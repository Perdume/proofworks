# CANDIDATES-47 — Phase 0 47차 발굴 (RFC 2047 encoded-word) + 구현

2026-12-09. 생존 1개: mimeword(①). 새 크레이트 `crates/mimeword`. `make verify.mimeword` 통과. 근거는 `research/round47/`.

**자율 선정** 타깃. 이메일 3부작(44차 maildate·46차 qprint)의 완결편 **RFC 2047 encoded-word**(`=?charset?B?…?=`·`=?charset?Q?…?=`) — `Subject`·`From` 등 헤더의 비-ASCII 텍스트를 (bytes, charset) 세그먼트로 디코드. 오라클은 **Python `email.header.decode_header`**. "난제"는 ecre 정규식 분해·Q 디코드·관용 base64(`a2b_base64` strict=False)·인접어 공백 제거·동일 charset 병합을 **바이트 단위** 포팅(권위 C 소스 binascii.c 참조). Q는 qprint, B는 b64strict 개념을 재사용.

---

## ① mimeword — 무의존 RFC 2047 encoded-word 디코더 (Python decode_header 패리티)

### 1. 한 줄 정의 및 난제-도구 결합 구조
이메일 헤더 값을 (decoded bytes, charset) 세그먼트 리스트로 디코드하는 무의존 함수(`decode_header`). charset 변환은 하지 않고 선언된 charset 이름을 돌려줌(decode_header 동형). "난제"는 (a) ecre `=\?([^?]*?)\?([qQbB])\?(.*?)\?=`를 비-regex 결정적 스캔으로 재현, (b) Q 디코드(`_`→space·`=XX`→byte·그 외 리터럴), (c) B 디코드(raw 길이 4배수 패딩 후 관용 a2b_base64 — 비알파벳 스킵·`=` 패딩·끝에서 quad_pos!=0이면 오류), (d) 줄 단위 처리·첫 비인코딩 run lstrip·두 인코딩어 사이 공백 제거, (e) 동일 charset run 병합(None run은 공백으로 join)을 decode_header와 바이트 단위 일치시키는 것. 도구 가치: 이메일 헤더 디코딩을 공급망 표면 0·no_std·wasm으로.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **de-facto 레퍼런스 = CPython**: decode_header는 Python 이메일 스택 전체가 쓰는 헤더 디코더. 알고리즘 + quoprimime.header_decode + 관용 a2b_base64를 권위 C 소스에서 포팅 → 바이트 단위 일치.
- **이메일 3부작 완결**: maildate(날짜)·qprint(QP)·b64strict(base64)와 결합해 이메일 처리 스택을 의존성 0으로. 기존 Rust `rfc2047`/`charset` 크레이트 대비 의존성 0·no_std·decode_header 특이점 동형.
- **관용·엄격의 정밀 재현**: B는 관용(깨진 base64도 디코드: "bad***"→`m\xa7`), 미지 인코딩·malformed `=?…?=`는 리터럴, 인접어 공백 제거·동일 charset 병합까지. 상호운용성의 핵심은 이 관용성.
- **정직한 스코프**: charset→UTF-8 변환은 호출자 몫(decode_header와 동일). ASCII/latin1 헤더 기준. str.splitlines ASCII 경계 집합 구현.

### 3. Micro-PoC 실측 결과 (research/round47/mimeword/)
- 소스 분석: decode_header·header_decode·a2b_base64(strict=False) 전부 핀(binascii.c 참조).
- gen.py → `crates/mimeword/tests/corpus.rs`(전부 hex): 6832 케이스(구조 엣지 + 랜덤 헤더 6000 + `=?`-laden junk 2000). charset None/Some 구분은 Option<&str>로.
- `make verify.mimeword`: **6832/6832 0 불일치**(6831 ok·1 raise) + 강건성(정상 B/Q 워드 20만 왕복·랜덤 `=?`-laden 50만 무패닉).
- 이터레이션: 3-요소 포팅으로 첫 빌드 전건 일치. 핵심은 비-regex 결정적 스캔·관용 a2b_base64·병합 규칙.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: decode_header 차분 6832 완전 일치, 0 불일치. ✓
3. robustness: 정상 워드 20만 왕복 + 랜덤 50만 무패닉. ✓
4. documented: B 관용 base64·Q `_`→space·동일 charset 병합·공백 규칙. ✓
5. verify-full: gen.py(+python3) 재실행(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분 케이스별 → ecre 스캔·Q/B 디코드·병합·공백 제거 수정 → 6832 재검. 비-greedy 스캔의 백트래킹, 관용 a2b_base64의 quad_pos/pads, 병합의 None-join vs concat, 줄 단위 lstrip이 토큰을 가장 많이 먹는 지점. 종료: decode_header 차분 + 왕복 유지.

---

## 발굴 광맥 메모 (47차)
- 이메일 3부작(maildate·qprint·mimeword) 완결 + b64strict 재사용. "de-facto C 레퍼런스(CPython) 바이트 단위 포팅 + 관용 디코드 + 세그먼트 병합" 패턴. ecre 스캔·관용 base64·병합 커널은 다른 헤더 파싱으로 전이.
- 인접 광맥: RFC 2047 encoded-word 인코더(email.header.Header/make_header), RFC 2231 파라미터 continuation/charset(mimeguard 인접), RFC 5322 주소(parseaddr), uuencode/xxencode(binascii), Content-Type/Disposition 파라미터, Go mime/encodedword 2차 오라클.
