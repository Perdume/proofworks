# CANDIDATES-22 — Phase 0 22차 발굴 (percent-decoding) + 구현

2026-12-09. 생존 1개: pctguard(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/pctguard, make verify 통과). 근거는 `research/round22/`.

입력-값 파싱 툴킷(hexguard=hex 디코딩)과 보안 스위트(urlguard=호스트 추출) 사이에 **percent-decoding(`%XX`)** 레이어가 비어 있었다. URL 경로·쿼리·폼 값을 디코딩하는 일은 모든 웹 스택에서 일어나고, Python/Node/Go 표준 디코더는 **세 가지 철학**으로 갈린다. 경로 순회·이중 인코딩·WAF 우회가 바로 이 레이어의 불일치에서 나온다.

---

## ① pctguard — 무의존 strict percent 디코더 + 3자 불일치 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
percent-인코딩(`%XX`)을 **모호하면 거부**하는 무의존 strict 바이트 디코더(엄밀한 `%` + 2 hex만 수용, `+`는 리터럴, 디코드 결과는 raw 바이트)와, "Python/Node/Go가 같은 `%`-문자열을 다른 바이트/다른 성패로 디코딩한다"를 잡는 3자 불일치 탐지기. 난제(세 디코더의 동치/불일치 판정)가 곧 도구 가치(필터와 백엔드가 같은 입력을 다르게 디코딩해 생기는 경로 순회·이중 인코딩·오버롱 UTF-8 우회 차단).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **세 철학**: Python `urllib.parse.unquote`=**관대**(불완전 `%`는 리터럴 유지, 잘못된 UTF-8은 U+FFFD로 치환), Node `decodeURIComponent`=**엄격**(불완전/비-UTF-8은 `URIError` throw), Go `url.QueryUnescape/PathUnescape`=**raw 바이트**(불완전은 거부하되 `%ff`·오버롱 `%C0%80`은 **원시 바이트 그대로** 반환).
- **MalformedPercent** `%2`·`%`·`%gg`·`%2G`·`100%`·`%%20`: Python은 **리터럴 유지**(`%2`→`%2`), Node는 **throw**, Go는 **에러**. 같은 입력이 한 쪽에선 통과·한 쪽에선 거부 → 필터 우회.
- **InvalidUtf8** `%ff`·오버롱 `%C0%80`: Python→U+FFFD(치환), Node→throw, Go→**raw 바이트 유지**. 오버롱/비정규 인코딩이 Go 백엔드엔 `\xc0\x80`로, Python엔 `�`로 도달 → `%C0%AF`(오버롱 `/`) 류 경로 순회 우회의 뿌리.
- **PlusChar** `a+b`: Go `QueryUnescape`만 `+`→space, Python/Node/Go `PathUnescape`는 `+` 유지. 쿼리 vs 경로 컨텍스트 혼동.
- 수렴 확인: `a%20b`(a b)·`%E2%82%AC`(€)·`a%2fb`(a/b)·`%2e%2e%2f`(../)·`abc`·`%41`(A) → 전원 일치, 무플래그. 9/15 불일치만 플래그.
- 6일 루프 적합: 3개 레퍼런스가 정밀 오라클. 수요 5년+ 확실(모든 URL/폼/경로 디코딩). AI 불필요.
- **정직한 스코프**: qsguard(파라미터 분해)·urlguard(호스트 추출)의 형제지만 초점이 다름 — **바이트 수준 `%XX` 디코딩**의 3자 불일치 + no_std. 보편 불변식: `decode_strict`가 성공 ⟺ `hazards()`에 `MalformedPercent`가 없음(불완전 `%` 없음).

### 3. Micro-PoC 실측 결과 (research/round22/pct/LOG.txt)
- 레퍼런스: Python unquote, Node decodeURIComponent, Go QueryUnescape/PathUnescape. 15개 입력.
- 불일치 3클래스(MalformedPercent·InvalidUtf8·PlusChar), 수렴 6케이스. `make verify.pctguard`로 9/15 불일치 정확 플래그.
- 강건성: 무작위 20만 무패닉 + `decode_strict` 성공 ⟺ `MalformedPercent` 부재 불변식 + `%XX` 인코딩 바이트 5만 라운드트립.
- 병목: 불완전 `%`(문자열 끝·non-hex) 판정, raw 바이트 vs UTF-8 치환 경계, `+` 컨텍스트, 오버롱/비정규 UTF-8 탐지.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. strict 디코더: 정규 `%XX` 수용·불완전/non-hex `%` 거부·`+` 리터럴. ✓
3. 불일치 탐지: 3클래스 전수 플래그, 수렴 6케이스 무플래그. ✓
4. 강건성: 랜덤 20만 무패닉 + `decode_strict` 성공 ⟺ `MalformedPercent` 부재 + `%XX` 바이트 5만 라운드트립. ✓
5. verify-full: 오버롱 UTF-8·이중 인코딩(`%252e`)·대소문자 hex 경계 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
`%` 뒤 바이트 분류(2 hex·non-hex·끝) 및 디코드 결과 UTF-8 유효성별 3자 차분 → 최소 재현 → 규칙 수정 → 전 코퍼스 + 수렴 회귀 재검. raw 바이트 vs U+FFFD 치환 경계와 오버롱 UTF-8(`%C0%80`·`%C0%AF`) 판정이 토큰을 가장 많이 먹는다. 종료: 수렴 0 회귀 + 3클래스 전수 탐지 + 불변식 유지.

---

## 입력-값 파싱 불일치 툴킷(누적)
qsguard(쿼리 파라미터)·jsonguard(JSON 수치)·numguard(정수)·floatparse(실수)·hexguard(hex 디코딩)·**pctguard(percent 디코딩)**. "애플리케이션이 사용자 값을 실제 타입·바이트로 해석하는 지점"의 파서 불일치를 전수 커버. pctguard는 urlguard(호스트)·qsguard(파라미터)의 **아래 레이어**(바이트 디코딩)를 메워 HTTP 입력 디코딩 체인(바이트 %XX → 파라미터 → 호스트)을 완성한다.

## 23라운드 판단
- 다중 독립 오라클(3자) 디코딩 타깃이 연속 생존(hex·percent). 입력-값/디코딩 광맥의 크리스프 타깃(정수·실수·hex·percent)은 사실상 소진.
- 남은 후보(bool `"true"/"1"/"yes"`, 날짜, 기간, unicode 정규화)는 독립 오라클이 얇거나(bool) 이미 성숙(ICU/날짜)해 난제 축이 약하다 → 추가 발굴은 보류.
- 비중은 나머지 보안 스위트 `-core` 착지 + `httpguard` 통합으로 완전히 이동. 입력-값 파싱 툴킷(6종)은 이 라운드로 완결로 본다.
