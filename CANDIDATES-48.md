# CANDIDATES-48 — Phase 0 48차 발굴 (uuencode / binascii) + 구현

2026-12-09. 생존 1개: uucode(①). 새 크레이트 `crates/uucode`. `make verify.uucode` 통과. 근거는 `research/round48/`.

**자율 선정** 타깃. binascii 코덱 광맥(b64strict=base64·qprint=QP·mimeword=encoded-word)의 **남은 고전 = uuencode**. 오라클은 **CPython `binascii.b2a_uu`/`a2b_uu`**(uuencode 라인 코덱). "난제"는 길이 바이트·6비트 누산기·짧은 줄 제로 패딩·`` ` ``(0x60) 제로 대체·`Illegal char`/`Trailing garbage` 오류 조건을 바이트 단위로 재현하는 것. 라인 코덱 위에 `begin <mode> <name>`…`end` 파일 봉투(POSIX `uuencode(1)` 산출물)를 얹음.

> ⚠️ 라운드 시작 시 `crates/punycode`(38차)와 이름 충돌을 **발견·원복**함. 이후 크레이트 인벤토리를 확인하고 미발굴 타깃(uucode)으로 선정.

---

## ① uucode — 무의존 uuencode/uudecode (Python binascii.b2a_uu/a2b_uu 패리티)

### 1. 한 줄 정의 및 난제-도구 결합 구조
uuencode 라인 코덱(`b2a_uu`·`a2b_uu`)과 파일 봉투(`uuencode`·`uudecode`)를 제공하는 무의존 크레이트. 라인 코덱은 CPython binascii와 바이트 단위 일치. "난제"는 (a) 인코드: 길이 바이트(`backtick&&!len?'`':' '+len`)·8비트 입력/6비트 출력 누산기(`bin_len>0||leftbits!=0` 루프로 1바이트도 4자 그룹 생성)·제로 그룹을 backtick 모드서 `` ` ``로, (b) 디코드: 길이=`(c-' ')&077`·6비트 입력/8비트 출력로 정확히 len 바이트 생성·줄 끝/입력 소진 시 제로 패딩·합법 본문 0x20..=0x60(0x60은 제로)·그 외 `Illegal char`·len 바이트 후 비공백은 `Trailing garbage`·빈 줄은 `Missing length byte`를 재현. 도구 가치: `.uu` 파일·sharutils·구 메일/Usenet 디코딩을 공급망 표면 0·no_std·wasm으로.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **de-facto C 레퍼런스 = CPython binascii**: 인코드 556/556(양모드)·디코드 3182/3182(2365 ok·817 raise) 0 불일치. binascii.c 권위 소스 포팅.
- **코덱 광맥의 미발굴 고전**: base64(13차)·base32(37차)·base85(45차)·QP(46차)·encoded-word(47차)에 uuencode를 더해 binascii 코덱을 거의 완주. 기존 Rust uuencode 크레이트 대비 의존성 0·no_std·wasm·backtick/엄격 오류 동형.
- **관용·엄격의 정밀 재현**: 짧은 줄 제로 패딩(마지막 부분 그룹 포함 `#0V\n`→`C`\x00`)·작은 len의 잉여 본문=Trailing garbage·`` ` `` 제로 수용이 상호운용의 핵심.
- **버전 민감 오라클 처리**: Python 3.13에서 상위 `uu` 모듈은 **제거**됨 → 라이브 오라클은 binascii 라인 함수뿐. 파일 봉투는 라운드트립+구조 테스트로 규정. 코퍼스는 **실행 중 인터프리터**(3.13.18)에서 생성(캐시 C와의 차이는 코퍼스가 권위).

### 3. Micro-PoC 실측 결과 (research/round48/uucode/)
- 소스 분석: binascii.c b2a_uu/a2b_uu 전건 핀(길이 바이트·누산기·합법 문자 0x20..=0x60·trailing 공백 집합 ' '·`` ` ``·\n·\r).
- gen.py → `crates/uucode/tests/corpus.rs`(전부 hex): ENC 556(구조 + 길이 0..=45 + 0..255 스윕 + 랜덤 500) + DEC 3182(ENC 출력 양모드 ±개행 + 수제 엣지 + 랜덤 1200). 디코드 결과는 `Option<&str>`(None=raise).
- `make verify.uucode`: **인코드 556/556 + 디코드 3182/3182 0 불일치** + 강건성(라인 왕복 30만·파일 봉투 왕복 2만·랜덤 라인 50만 무패닉). 전체 게이트 ~1초.
- 이터레이션: 누산기 포팅으로 첫 빌드 전건 일치. 유일 수정은 no_std `String::from`(ToString 미임포트)과 documented 상수 재검(`\x00`→`!    `/`!`````).

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: b2a_uu 556×2 + a2b_uu 3182 차분 완전 일치, 0 불일치. ✓
3. robustness: 라인 왕복 30만 + 파일 봉투 왕복 2만 + 랜덤 라인 50만 무패닉. ✓
4. documented: 길이 바이트·backtick 제로·짧은 줄 패딩·오류·begin/end 봉투. ✓
5. verify-full: gen.py(+python3) 재실행(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분 케이스별 → `b2a_uu`(길이 바이트·누산기·backtick)·`a2b_uu`(패딩·합법 문자·trailing) 수정 → 556+3182 재검. 짧은 줄의 부분 그룹 처리, len 대비 잉여 본문의 trailing garbage 경계, backtick 제로, 빈 줄 Missing length가 토큰 집중 지점. 종료: 양방향 차분 + 라인/파일 왕복 유지.

---

## 발굴 광맥 메모 (48차)
- "binascii 코덱(CPython C) 바이트 단위 포팅 + 관용/엄격 재현" 패턴 지속. 누산기(6↔8비트) 커널은 BinHex·base 계열로 전이.
- 라운드 시작 전 **크레이트 인벤토리 확인**이 중복 방지에 필수(punycode 38차 충돌 원복 경험 반영).
- 인접 광맥: binascii BinHex(a2b_hqx/b2a_hqx + rlecode_hqx, crc_hqx), Go hash/fnv(FNV-1/1a 32·64·128), base32hex/base16(RFC 4648)·Crockford base32, Z85(ZeroMQ RFC 32), Base58/Base58Check, 체크 숫자(Luhn/Verhoeff/ISO 7064; 공식 벡터+자작 레퍼런스 필요).
