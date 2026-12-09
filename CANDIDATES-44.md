# CANDIDATES-44 — Phase 0 44차 발굴 (RFC 5322 email Date:) + 구현

2026-12-09. 생존 1개: maildate(①). 새 크레이트 `crates/maildate`. `make verify.maildate` 통과. 근거는 `research/round44/`.

**자율 선정** 타깃. 날짜 계열(42차 httpdate)을 **이메일 `Date:` 헤더(RFC 5322 §3.3/§4.3)**로 확장 — 모든 메일·MIME·알림이 지니는 날짜 필드의 엄격 파싱. 오라클은 **CPython `email.utils.parsedate_to_datetime`**: Python 메일 생태계 전체가 쓰며, Go `net/mail`과 달리 RFC 5322 §4.3 obs-zone 표(EST=-0500·MST=-0700…)에 **충실**하다. "난제"는 이 레퍼런스의 토큰 파싱 알고리즘(`email._parseaddr._parsedate_tz`) + `datetime` 범위·캘린더 검증을 **바이트 단위** 포팅해, Python이 받는 것만 받고 같은 인스턴트를 내는 것.

---

## ① maildate — 무의존 RFC 5322 email Date: 파서 (Python email.utils 패리티)

### 1. 한 줄 정의 및 난제-도구 결합 구조
이메일 `Date:` 값을 Unix 타임스탬프로 파싱하는 무의존 함수(`parse`/`parse_tz`/`format`). "난제"는 (a) 선택적 요일·2/4자리 연도·숫자 오프셋 + 명명 존·RFC 850 `DD-Mon-YY`·초 생략·트레일링 주석을 레퍼런스와 동형으로 받고, (b) 68/69 POSIX 연도 피벗(정수값 기준, "0001"→2001), (c) 숫자 존의 ±HHMM 정수 스케일링("+05"=5분·"+0575"=6h15m), (d) `-0000`/미인식 존은 "UTC·존 미상"(offset None), (e) 연 1~9999·캘린더·±24h 오프셋 검증을 CPython email.utils와 바이트 단위 일치시키는 것. 도구 가치: 메일/MIME의 날짜 처리를 공급망 표면 0·no_std·wasm으로.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 선정의 엄밀성**: 두 레퍼런스를 프로브해 Python email.utils가 **RFC 5322 §4.3 obs-zone 표에 충실**함을 확인(EST=-0500 등). Go `net/mail`은 명명 NA 존을 **0으로 처리**(EST·PDT·MST 모두 +0000)·`Z` 거부·잘못된 요일 거부로 **불충실** → Go는 보조 교차검증(숫자 오프셋+유효 요일 서브셋)으로만 사용.
- **de-facto 레퍼런스 패리티**: Python email 스택 전체가 쓰는 동작을 무의존 Rust로 재현 — 기존 Rust `mailparse`/`httpdate`/`chrono`는 §4.3 obs-zone·2자리 피벗·토큰 특이점을 Python과 동형으로 재현하지 않음. no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32.
- **특이점 충실 재현**: 68/69 피벗(49/50 아님)·±HHMM 분 해석·`-0000` 존-미상 플래그·요일 미검증·주석의 "앞 5토큰 슬라이스" 부수효과. 이는 레퍼런스 알고리즘의 **충실 포팅의 귀결**이지 임의 해석이 아님.
- **정직한 스코프**: `format∘parse` 항등은 연 ≥100에서 성립(정수 피벗으로 "0001"↔2001 모호 → 연 100부터, 실무 메일 전 범위 포함). ASCII 공백 분해 기준(이메일 헤더).

### 3. Micro-PoC 실측 결과 (research/round44/maildate/)
- 프로브: Python(§4.3 충실)·Go(명명 존 0 처리) 차이 규명 → Python을 골드 오라클로 선정.
- gen.py → `crates/maildate/tests/corpus.rs`: 6150 케이스(전 월·전 존·2/3/4자리 연도·RFC850·'.' 구분·주석·병합 time+tz·캘린더 엣지 + 랜덤 6000). 인스턴트는 tz-독립 계산(naive -0000→UTC, offset None).
- `make verify.maildate`: **6150/6150 0 불일치**(550 거부·704 존-미상) + 강건성(랜덤 토큰열 50만 무패닉·연 0100~9999 인스턴트 100만 format↔parse 왕복 정확).
- Go 교차검증(verify-full): Go가 파싱하는 서브셋 **665/665 인스턴트 일치**(Go는 더 엄격해 나머지를 거부, 충돌값 없음).
- 이터레이션: `_parsedate_tz` 충실 포팅으로 첫 빌드 6150 전건 일치. 유일 설계 결정은 왕복 범위(정수 피벗 → 연 ≥100).

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: email.utils 차분 6150 완전 일치, 0 불일치. ✓
3. robustness: 랜덤 토큰열 50만 무패닉 + 연 0100~9999 왕복 100만. ✓
4. documented: obs-zone 표·68/69 피벗·HHMM 오프셋·-0000. ✓
5. verify-full: gen.py(+python3) 재실행 + Go net/mail 교차검증(+go).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분 케이스별 → 토큰 munging(요일 제거·dd/mm 스왑·yy/tm·yy/tz 스왑·RFC850 dash·병합 time+tz)·존 표·피벗·캘린더 수정 → 6150 재검. 토큰 스왑 순서, ±HHMM 스케일, `-0000` 플래그, 캘린더/오프셋 경계가 토큰을 가장 많이 먹는 지점. 종료: email.utils 차분 + 왕복 유지.

---

## 발굴 광맥 메모 (44차)
- 날짜 축을 HTTP(42차)→email(44차)로 확장. "de-facto 레퍼런스(여러 레퍼런스 중 **충실한 쪽**을 프로브로 선정) 패리티 + 라운드트립 속성"은 cookie `Expires`, Netnews, HTTP `Retry-After`로 전이. Hinnant epoch 커널은 날짜 계열 공용.
- 인접 광맥: RFC 5322 주소(mailbox/addr-spec, parseaddr) 파싱, Cookie `Expires`/`Max-Age`, FNV·CRC-16(43차 체크섬 인접), 체크 문자(Luhn·Verhoeff·ISO 7064), RFC 3986 §6 정규화(uriref 재사용), RFC 9535 JSONPath CTS(대형).
