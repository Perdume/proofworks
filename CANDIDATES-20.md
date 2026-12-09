# CANDIDATES-20 — Phase 0 20차 발굴 (float 문자열 파싱) + 구현

2026-12-09. 생존 1개: floatparse(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/floatparse, make verify 통과). 근거는 `research/round20/`.

numguard(정수 문자열) 옆에는 **float 문자열 파싱** 레이어가 있다. 가격·수량·좌표·설정값을 실수로 파싱하는 일은 어디에나 있고, Go/Python/Node/C의 실수 파서는 크게 어긋난다. 20차는 4자 차분으로 그 불일치를 실측.

---

## ① floatparse — 무의존 strict float 문자열 파서 + 4자 불일치 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
사용자 입력 실수 문자열을 **모호하면 거부**하는 무의존 strict `f64` 파서(정규 10진 실수만, hex/inf/nan/구분자/공백/절삭/오버플로 거부)와, "Go/Python/Node/C가 같은 문자열을 다른 실수로 읽는다"를 잡는 4자 불일치 탐지기. 난제(네 레퍼런스의 동치/불일치 판정)가 곧 도구 가치(실수 입력 검증 우회·hex-float 스머글링·0b 혼동·`Number("")==0` 차단).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **hex float** `0x1p4`: Go `ParseFloat`·C `strtod`=**16**, Python·Node 거부. (Go가 hex float를 받는 건 잘 안 알려짐.)
- **inf/nan 철자** `inf`·`Inf`·`nan`·`NaN`: Node `Number`가 **거부(NaN)**, Go·Python·C 수용. 단 정확히 `Infinity`만은 넷 다 수용(수렴, 무플래그).
- **공백** ` 1.5 `: Python·Node·C 수용, Go `ParseFloat` 거부.
- **관대한 절삭** `1.5abc`·`1,5`·`1.5e`: C `strtod`·JS `parseFloat` **절삭**, Go·Python 거부, `Number`→NaN.
- **구분자** `1_000.5`: Python·Go 수용(=1000.5), JS `parseFloat`=1·C=1(절삭), `Number`→NaN.
- **radix** `0b101`: Node `Number()`=**5**(!), 나머지 거부/절삭.
- **오버플로** `1e999`: Go가 **range 에러** 신호, Python·Node·C는 `+Inf`.
- **빈 문자열** ``: `Number("")`=**0**, Go·Python·C 거부, `parseFloat`→NaN.
- 수렴 확인: `1.5`·`1e5`·`1.`·`.5`·`0.1`·`-0.0`·`00.5`(전원 동일)·`Infinity`(전원 +inf)·`abc`(전원 거부) → 무플래그. 13/22 불일치만 플래그.
- 6일 루프 적합: 4개 레퍼런스가 정밀 오라클. 수요 5년+ 확실(모든 설정·API·CSV·폼의 실수 파싱). AI 불필요.
- **정직한 스코프**: Rust `str::parse::<f64>`가 있으나 그건 inf/nan/대소문자까지 받는다. 차별점은 **정규 유한 실수만 받는 strict 파서 + 4자 불일치 탐지기 + no_std**. floatproof(최단 실수 **포맷팅**)·numguard(**정수**)와 다른 **실수 파싱** 레이어.

### 3. Micro-PoC 실측 결과 (research/round20/floatparse/LOG.txt)
- 레퍼런스: Go `ParseFloat`, Python `float()`, Node `Number`/`parseFloat`, C `strtod`. 22개 입력.
- 불일치 8클래스, 수렴 9케이스. `make verify.floatparse`로 탐지기가 13/22 불일치를 정확히 플래그.
- 병목: hex/inf/nan 토큰 판정, 10진 실수 문법 스캔(선행/후행 점·지수), 절삭 경계, 오버플로(→inf) 판정.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p floatparse` 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드. ✓
2. strict 파서: 정규 10진 실수 수용·hex/inf/nan/junk 거부·오버플로 거부. ✓
3. 불일치 탐지: 8클래스 전수 플래그, 수렴(+`Infinity`) 무플래그. ✓
4. 강건성: 랜덤 20만 무패닉 + Rust 포매터로 유한 f64 10만 라운드트립 일치. ✓
5. verify-full: hex/지수/오버플로 경계 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
토큰 분기(공백·부호·inf/nan·hex·radix·구분자·문법 스캔·오버플로)별 4자 차분 → 최소 재현 → 규칙 수정 → 전 코퍼스 + 수렴 회귀 재검. inf/nan 철자 경계와 절삭/문법 스캔이 토큰을 가장 많이 먹는다. 종료: 수렴 0 회귀 + 8클래스 전수 탐지 + 유한 f64 라운드트립 일치.

---

## 입력 파싱 불일치 툴킷(누적)
qsguard(쿼리 파라미터)·jsonguard(JSON 수치)·numguard(정수 문자열)·**floatparse(실수 문자열)**는 "애플리케이션이 사용자 값을 실제로 해석하는 지점"의 파서 불일치를 겨냥한 무의존 그룹을 이룬다. 보안 스위트(호스트~바디)와 함께 HTTP 입력부터 값 해석까지 전 구간 패리티.

## 21라운드 판단
- "3자 이상 독립 오라클" 조건을 만족하는 값-파싱 타깃(정수·실수)이 연속 생존. 다음 후보는 bool/날짜/기간 문자열이나 독립 오라클이 얇아 보류. hex/base 디코딩은 b64strict 인접.
- 추가 발굴은 다중 독립 오라클 크리스프 타깃에만. 비중은 나머지 보안 스위트 `-core` 착지 + `httpguard` 통합.
