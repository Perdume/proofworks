# CANDIDATES-19 — Phase 0 19차 발굴 (정수 문자열 파싱) + 구현

2026-12-09. 생존 1개: numguard(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/numguard, make verify 통과). 근거는 `research/round19/`.

qsguard(쿼리스트링)는 파라미터 문자열 `"10"`을 꺼내고, 그 위에서 앱은 그 문자열을 **정수로 파싱**한다. 이 "정수 문자열 파싱" 레이어가 비어 있었다. 19차는 Go/Python/Node/**C** 4자 차분으로 그 레이어의 불일치를 실측.

---

## ① numguard — 무의존 strict 정수 문자열 파서 + 4자 불일치(검증 우회) 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
사용자 입력 문자열을 **모호하면 거부**하는 무의존 strict `i64` 파서(정규 base-10, 선행 0/공백/radix 접두사/구분자/오버플로 전부 거부)와, "검증기와 백엔드가 같은 필드를 다른 정수로 읽는다"를 잡는 4자 불일치 탐지기. 난제(Go `strconv`·Python `int`·Node `parseInt`/`Number`·C `strtol`의 동치/불일치 판정)가 곧 도구 가치(숫자 입력 검증 우회·유니코드 숫자 스머글링·8진수 혼동 차단).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **선행 0 8진수 혼동** `010`: C·Go `ParseInt(_,0)`는 **8진수(=8)**, Python·Node는 10진수(=10).
- **관대한 절삭** `10abc`: C `strtol`·JS `parseInt`가 **10으로 절삭**, Go `Atoi`·Python `int` 거부, `Number`→NaN. 검증기(parseInt)와 백엔드(거부)가 갈림.
- **공백 허용** ` 10 `·`  -5  `: Python·Node·C 수용, Go `Atoi` 거부.
- **유니코드 숫자** `١٢٣`(아랍-인도)·`１２３`(전각): Python `int()`가 **=123으로 수용**, Go·Node·C 거부. 호모글리프 숫자 스머글링.
- **오버플로 4갈래** `9999999999999999999999`: Python 정확 bigint / Go 에러 / Node `1e22`(손실 float) / C `LONG_MAX` 포화. 한 입력에 **네 가지 결과**.
- **빈 문자열** ``: `Number("")`=**0**(!), Go·Python·C 거부, `parseInt`→NaN.
- **구분자** `1_000`: Python·Go base-0 `=1000`, Node `parseInt`=1(절삭)·`Number`→NaN, C `strtol`=1.
- 수렴(전원 동일) 확인: `10`·`+10`·`-10`·`-0`·`0000`·`abc`(전원 거부) → 탐지기 무플래그. 불일치는 좁고 크리스프.
- 6일 루프 적합: 4개 레퍼런스가 정밀 오라클(초 단위 재현). 수요 5년+ 확실(모든 API·폼·헤더·CLI·env의 정수 파싱). AI 불필요.
- **정직한 스코프**: 모든 언어가 정수 파싱을 갖고 Rust엔 `str::parse`가 있다. 차별점은 **4자 불일치 탐지기 + 단일 정규 답 + no_std**이지 새 정수 파서가 아니다. qsguard 위의 파라미터-값 레이어를 채움.

### 3. Micro-PoC 실측 결과 (research/round19/intparse/LOG.txt)
- 레퍼런스: Go `strconv.Atoi`/`ParseInt(_,0)`, Python `int()`/`int(_,0)`, Node `parseInt(_,10)`/`parseInt()`/`Number()`, C `strtol(_,0)`/`strtol(_,10)`. 22개 입력.
- 불일치 8클래스(2절), 수렴 6케이스. `make verify.numguard`로 탐지기가 16/22 불일치를 정확히 플래그.
- 병목: 부호/공백/선행 0/radix 접두사/유니코드 숫자/절삭/오버플로 분기 판정.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p numguard` 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드. ✓
2. strict 파서: 정규 i64 수용·모호 거부·오버플로 체크. ✓
3. 불일치 탐지: Go/Python/Node/C가 다르게 읽는 입력(8클래스)을 전수 플래그, 수렴은 무플래그. ✓
4. 강건성: 랜덤 20만 무패닉 + Rust i64와 정규정수 5만 일치. ✓
5. verify-full: radix·유니코드 숫자·오버플로 경계 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
분기 판정(부호·공백·선행 0·radix·유니코드·절삭·오버플로)별 4자 차분 → 최소 재현 → 규칙 수정 → 전 코퍼스 + 수렴 회귀 재검. 유니코드 숫자 범위와 radix/절삭 경계가 토큰을 가장 많이 먹는다. 종료: 수렴 코퍼스 0 회귀 + 8클래스 전수 탐지 + strict 파서 Rust i64 동치.

---

## 보안 스위트(누적, 파라미터-값 레이어 추가)
호스트~바디(urlguard·ipresolve·idnaguard·mimeguard·dataurlguard·b64strict·cookieguard·multiguard), 파라미터 추출(qsguard), JSON 페이로드(jsonguard), **정수 값 파싱(numguard)**. 요청 라인부터 애플리케이션이 실제로 값을 해석하는 지점까지 전 레이어 패리티.

## 20라운드 판단
- numguard는 "4자(+C) 독립 오라클"이라는 강한 조건을 만족해 발굴 종료 선언 이후 예외적으로 생존. 이런 다중 독립 오라클 크리스프 타깃이 추가로 나오면 1회성 발굴 지속.
- 그 외 비중은 나머지 스위트 `-core` 스레드 착지 + `httpguard` 통합(코디네이터).
