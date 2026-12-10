# CANDIDATES-46 — Phase 0 46차 발굴 (quoted-printable) + 구현

2026-12-09. 생존 1개: qprint(①). 새 크레이트 `crates/qprint`. `make verify.qprint` 통과. 근거는 `research/round46/`.

**자율 선정** 타깃. 코덱 계열(45차 base85 등)과 이메일 계열(44차 maildate)을 잇는 **quoted-printable(RFC 2045 §6.7)** — 메일 본문·MIME 파트의 Content-Transfer-Encoding. 오라클은 **Python `binascii.b2a_qp`/`a2b_qp`**(quopri·Python 이메일 스택이 실제로 쓰는 C 구현). "난제"는 이 레퍼런스의 CRLF 자동 감지·76열 소프트 랩·행말 공백 인코딩·whole-line `.`·헤더 `_` 모드·관용적 디코드를 **바이트 단위** 포팅. 권위 C 소스(binascii.c)를 받아 b2a_qp/a2b_qp를 그대로 포팅.

---

## ① qprint — 무의존 quoted-printable 코덱 (Python binascii 패리티)

### 1. 한 줄 정의 및 난제-도구 결합 구조
QP 인코드/디코드 무의존 함수(`encode(quotetabs,istext,header)`·`decode(header)` + 기본값 래퍼). "난제"는 (a) istext에서 \n·\r\n이 행 구분(인코딩 안 함)·lone \r 그대로, (b) 입력 첫 \n으로 CRLF 감지해 추가 줄바꿈을 CRLF/LF로 정규화, (c) 행말 공백/탭 제자리 인코딩("end "→"end=20"), (d) 76열 소프트 랩(`=` 포함 계산), (e) whole-line `.`→=2E, (f) header 모드 space↔`_`·`_`→=5F, (g) 관용 디코드(대/소문자 hex·`=`+개행 소프트브레이크·`==`→`=`·무효 `=`시퀀스 리터럴 유지·말미 `=` 제거)를 레퍼런스와 바이트 단위 일치시키는 것. 도구 가치: 메일/MIME QP 처리를 공급망 표면 0·no_std·wasm으로.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **de-facto 레퍼런스 = C 구현**: quopri.encodestring/decodestring은 가용 시 binascii.b2a_qp/a2b_qp로 위임하므로 C 구현이 사실상 표준. 권위 C 소스를 받아 포팅 → 바이트 단위 일치. (pure-Python quopri는 \r 처리가 b2a_qp와 달라, 더 유용한 b2a_qp를 타깃.)
- **무의존 공백**: 기존 Rust `quoted_printable` 크레이트 대비 의존성 0·no_std·`forbid(unsafe_code)`·wasm32, 그리고 text/binary/header 세 모드를 binascii 플래그와 동형으로.
- **엄격·관용의 정밀 재현**: 인코드는 엄격(행말 공백·76 랩·CRLF 정규화), 디코드는 관용(절대 실패 없음). 이 비대칭이 상호운용성의 핵심 — 깨진 QP도 깨지지 않게 디코드.
- **정직한 스코프**: istext/quotetabs/header 세 플래그 모두 지원. Go mime/quotedprintable(다른 구현)은 2차 오라클 광맥으로 명시(스코프 밖).

### 3. Micro-PoC 실측 결과 (research/round46/qprint/)
- 프로브: b2a_qp/a2b_qp의 CRLF 감지·dot·행말 공백·랩·관용 디코드 전부 핀. 권위 C 소스(binascii.c) 획득.
- gen.py → `crates/qprint/tests/corpus.rs`(전부 hex): ENC 807(입력 + 4 플래그 조합 인코딩) + DEC 1669(입력 + decode·decode-header). 구조 엣지 + 랜덤 바이트(0..130) + 텍스트풍 + `=`-laden + 왕복.
- `make verify.qprint`: **807×4 인코드 + 1669×2 디코드 0 불일치** + 강건성(바이트열 30만 decode(encode(x))==x·랜덤 QP풍 50만 무패닉·무확장).
- 이터레이션: C 포팅으로 첫 빌드 전건 일치. 유일 설계 작업은 CRLF 자동 감지 + 개행 전 공백 제자리 재작성.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: binascii 차분 807×4 + 1669×2 완전 일치, 0 불일치. ✓
3. robustness: 바이트열 30만 왕복 + 랜덤 50만 무패닉. ✓
4. documented: 행말 공백·dot·CRLF·binary/header 모드·관용 디코드. ✓
5. verify-full: gen.py(+python3) 재실행(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
인코드 차분 케이스별 → CRLF 감지·행말 공백·76 랩 경계·dot·needs 조건 수정 → 807×4 재검. CRLF 정규화, 랩 경계의 `=` 카운트, 개행 전 공백 제자리 인코딩, 관용 디코드의 `=` 재처리가 토큰을 가장 많이 먹는 지점. 종료: binascii 차분 + 왕복 유지.

---

## 발굴 광맥 메모 (46차)
- 코덱(base85)과 이메일(maildate)을 QP로 연결. "de-facto C 레퍼런스(binascii) 바이트 단위 포팅 + 왕복 + malformed 관용" 패턴. CRLF 감지·행말 공백·소프트 랩 커널은 다른 MIME 인코딩으로 전이.
- 인접 광맥: RFC 2047 encoded-word(`=?charset?Q?...?=`·`?B?`; qprint header 모드 + b64strict 재사용), Go mime/quotedprintable 2차 오라클, uuencode/xxencode(binascii), yEnc, Content-Type 파라미터 파싱(mimeguard 인접), RFC 5322 주소(parseaddr).
