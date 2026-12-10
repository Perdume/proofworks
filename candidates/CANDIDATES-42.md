# CANDIDATES-42 — Phase 0 42차 발굴 (RFC 9110 HTTP-date) + 구현

2026-12-09. 생존 1개: httpdate(①). 새 크레이트 `crates/httpdate`. `make verify.httpdate` 통과. 근거는 `research/round42/`.

**자율 선정** 타깃. 웹/API 인프라 계열에 **HTTP 날짜(RFC 9110 §5.6.7)** 추가 — `Date`·`Expires`·`Last-Modified`·`If-Modified-Since` 헤더의 세 날짜 포맷 파싱 + 표준 IMF-fixdate 생성. 오라클은 **Go `net/http.ParseTime` + `http.TimeFormat`**(세 포맷·엄격성의 사실상 표준). "난제"는 세 포맷(IMF-fixdate·RFC 850·asctime)의 엄격 파싱, 그레고리력 캘린더 검증, 2자리 연도 피벗, Hinnant epoch 변환을 레퍼런스와 바이트 단위로 일치시키는 것. 개발 가치: 의존성 0의 HTTP 캐시/날짜 처리.

---

## ① httpdate — 무의존 RFC 9110 HTTP-date 파서/포매터

### 1. 한 줄 정의 및 난제-도구 결합 구조
세 HTTP 날짜 포맷을 Unix 타임스탬프로 파싱하고 IMF-fixdate를 생성하는 무의존 함수(`parse`/`format`/`canonical`). "난제"는 (a) IMF-fixdate·RFC 850·asctime의 고정 필드폭 엄격 파싱, (b) 그레고리력 윤년 포함 캘린더 검증, (c) RFC 850 2자리 연도 피벗(69), (d) Hinnant days_from_civil/civil_from_days로 전 범위(연 0000~9999, 음수 unix 포함) epoch 변환을 `net/http`와 일치시키는 것. 이게 곧 도구 가치: HTTP 캐시·조건부 요청의 날짜 처리를 공급망 표면 0으로.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 사실상 표준 레퍼런스**: Go `net/http.ParseTime`가 세 포맷을 파싱하고 `http.TimeFormat`이 IMF-fixdate를 낸다. 엄격성(GMT 전용·고정폭·캘린더·피벗·요일 미검증)을 프로브로 규명해 차분.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32. 기존 Rust `httpdate`/`chrono`/`time` 크레이트 대비 의존성 0·세 포맷 모두 지원. fastdate(3차 RFC3339)와 날짜 계열을 보완(HTTP 포맷은 요일/월 이름·2자리 연도로 RFC3339와 별개).
- **엄격성 난제(규명)**: GMT 전용(RFC 9110), 2자리 day/hour/min/sec·4자리 year 고정, 캘린더 검증(30 Feb·29 Feb 1900 거부, 29 Feb 2000 수용), leap second(:60) 거부, 요일 이름은 유효하되 날짜와 불일치해도 수용(net/http 동형), RFC 850 2자리 연도 피벗(00–68→2000s, 69–99→1900s), asctime day의 1–2칸 공백 유연성.
- **정직한 스코프**: RFC 9110 세 포맷 + GMT. net/http의 RFC 850 비-GMT zone 수용(MST 레이아웃 유연성)은 RFC 9110 밖이라 **미생성**(명시).

### 3. Micro-PoC 실측 결과 (research/round42/httpdate/)
- 프로브: net/http 세 포맷·GMT 전용·캘린더·피벗·요일 미검증 규명.
- gen.go → cases.tsv → gen.py → `crates/httpdate/tests/corpus.rs`: 56984 케이스(세 포맷 랜덤 인스턴트 + 구조적 invalid + junk).
- `make verify.httpdate`: **56984/56984 0 불일치**(7518 거부) + 강건성(랜덤 텍스트 300만 무패닉, 연 0000–9999 인스턴트 200만 format↔parse 왕복 정확).
- 이터레이션: 세 포맷·전 차분 첫 빌드 일치(Hinnant epoch + 피벗 정확).

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: net/http 차분 56984 완전 일치, 0 불일치. ✓
3. robustness: 랜덤 텍스트 300만 무패닉 + 200만 인스턴트 왕복. ✓
4. documented: 세 포맷·GMT·캘린더·피벗. ✓
5. verify-full: gen.go(+go)·gen.py 재실행(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분 케이스별 → 포맷 파서/캘린더/피벗/epoch 수정 → 56984 재검. 고정 필드폭, 캘린더 윤년 경계, 2자리 연도 피벗, asctime 공백 유연성, Hinnant 음수 연도가 토큰을 가장 많이 먹는 경계. 종료: net/http 차분 + 왕복 일치 유지.

---

## 발굴 광맥 메모 (42차)
- 웹/API 인프라에 **HTTP 날짜** 추가(uriref·sfield·ipcanon 계열). "사실상 표준 레퍼런스(net/http) 차분 + 라운드트립 속성"의 날짜 축. Hinnant epoch 커널은 다른 날짜 포맷(RFC 5322 email date, cookie expires)에 전이 가능.
- 인접 광맥: RFC 5322 email date, Cookie `Expires`/`Max-Age`(cookieguard 10차 보류와 연계), relative JSON Pointer, JSONPath(RFC 9535 CTS), UTS-46 IDNA(punycode 재사용), RFC 3986 §6 정규화(uriref 재사용).
