# CANDIDATES-45 — Phase 0 45차 발굴 (base-85 코덱) + 구현

2026-12-09. 생존 1개: base85(①). 새 크레이트 `crates/base85`. `make verify.base85` 통과. 근거는 `research/round45/`.

**자율 선정** 타깃. 코덱 계열(13차 b64strict·37차 base32·38차 punycode)을 **base-85**로 확장 — **Ascii85**(Adobe/btoa; PostScript·PDF·git 바이너리 diff)와 **base85/RFC 1924**(base64.b85). 4바이트→5문자로 base-64(3→4)보다 조밀. 오라클은 **Python `base64.a85`/`b85`**(골드)와 **Go `encoding/ascii85`**(인코드·유효 디코드 일치, 오버롱만 Go가 오버플로 → Python이 정답). "난제"는 `z` 숏컷·오버롱 거부·공백 스킵(\f 제외)·lone-char 규칙을 레퍼런스와 바이트 단위 일치.

---

## ① base85 — 무의존 Ascii85 + base85/RFC 1924 코덱

### 1. 한 줄 정의 및 난제-도구 결합 구조
4바이트↔5문자 base-85 두 변종을 제공하는 무의존 함수(`ascii85_encode`/`ascii85_decode`·`base85_encode`/`base85_decode`). "난제"는 (a) 전-0 그룹의 `z` 숏컷(그룹 경계에서만), (b) 오버롱 그룹(>0xFFFFFFFF) 거부 — 부분 그룹도 'u' 패딩 후 검사("!"→빈값·"t"→거부), (c) 디코드 공백 스킵 {\t \n \v \r space}(단 \f 제외), (d) partial k문자→k-1바이트, (e) b85의 별도 85문자 알파벳·숏컷/공백 없음을 레퍼런스와 바이트 단위 일치시키는 것. 도구 가치: PDF/PostScript·git diff·ZeroMQ 인접 인코딩을 공급망 표면 0·no_std·wasm으로.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 선정의 엄밀성**: Ascii85는 Python a85와 Go ascii85 **두 레퍼런스**를 프로브 — 인코드·유효 디코드는 동형이나 **오버롱에서 Go는 침묵 오버플로**("uuuuu"→0x08780ec4), Python은 거부. 정확성 기준 Python을 골드로, Go는 인코더 교차검증(269/269 동일). b85는 Python b85 골드.
- **코덱 계열 공백 메움**: 기존 Rust `ascii85`/`base85` 크레이트 대비 의존성 0·no_std·`forbid(unsafe_code)`·wasm32, 그리고 Ascii85+RFC1924를 한 크레이트로. b64strict(13차)·base32(37차) 계열의 "정규형 전단사+엄격 거부" 패턴을 base-85로 확장.
- **엄격성 난제(규명)**: `z` 경계 제약("!z"→거부)·오버롱 거부(full·partial 모두)·lone-char가 패딩 후 오버플로면 거부("t")·공백 집합의 \f 제외·Adobe `<~ ~>`와 btoa `y`는 기본 모드 미수용. 안전한 코덱(오버플로 침묵 금지)이 곧 도구 경쟁력.
- **정직한 스코프**: 기본 모드(비-Adobe·비-foldspaces)만 — Adobe 프레이밍·`y` 숏컷은 옵션으로 명시 제외. ASCII 입력(디코드는 &str).

### 3. Micro-PoC 실측 결과 (research/round45/base85/)
- 프로브: Python(엄격)·Go(오버롱 오버플로) 차이 규명 → Python 골드 선정. `z`·`y`·공백·lone-char·overlong 경계 전부 핀.
- gen.py → `crates/base85/tests/corpus.rs`: ENC 269 + DEC_A85 1669(143 거부) + DEC_B85 1440(187 거부). 구조 엣지 + 공백 주입 왕복 + 랜덤/malformed ~3000(거부 패리티 포함).
- `make verify.base85`: **269 인코드 + 3109 디코드 0 불일치** + 강건성(바이트열 20만 양 코덱 왕복·랜덤 ASCII 40만 무패닉·전-0 그룹 'z'런).
- Go 교차검증(verify-full): **269/269 Ascii85 인코드 Go와 동일**.
- 이터레이션: 인코드 즉시 일치. 디코드 2건 수정 — (1) partial 오버롱 검사를 lone-char에도 적용("t" 거부·"!" 빈값), (2) 테스트 자체 길이 바운드가 'z'런에 과엄격 → 4*len.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: Python a85/b85 차분 269 인코드 + 3109 디코드 완전 일치, 0 불일치. ✓
3. robustness: 바이트열 20만 왕복 + 랜덤 40만 무패닉 + 'z'런. ✓
4. documented: z 숏컷·오버롱·공백(\f 제외)·lone-char·b85 알파벳. ✓
5. verify-full: gen.py(+python3) 재실행 + Go ascii85 인코더 교차검증(+go).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
디코드 케이스별 → `z` 경계·오버롱(full/partial)·공백 집합·partial 패딩 수정 → 269+3109 재검. lone-char 패딩 오버플로, `z` 그룹 경계, 공백 \f 경계, b85 알파벳 역룩업이 토큰을 가장 많이 먹는 지점. 종료: Python 차분 + 왕복 유지.

---

## 발굴 광맥 메모 (45차)
- 코덱 계열을 base-85로 확장. "골드 오라클(엄격한 쪽) + 2차 구현 교차검증(Go 인코드) + 왕복 + malformed 거부 패리티" 패턴. 전-0 'z' 숏컷·오버롱 거부·공백 스킵 커널은 다른 base-85 변종으로 전이.
- 인접 광맥: **Z85(ZeroMQ RFC 32)**(별도 알파벳, 4→5 고정, 공백/숏컷 없음; libsodium/CurveZMQ, 레퍼런스 벡터 "HelloWorld"), Ascii85 Adobe 프레이밍/foldspaces 모드, base64url 변종(b64strict 재사용), Base58/Base58Check(암호화폐; stdlib 오라클 부재 → 레퍼런스 벡터), yEnc/quoted-printable(RFC 2045, Python quopri 오라클).
