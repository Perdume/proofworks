# CANDIDATES-21 — Phase 0 21차 발굴 (hex 디코딩) + 구현

2026-12-09. 생존 1개: hexguard(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/hexguard, make verify 통과). 근거는 `research/round21/`.

입력-값 파싱 툴킷(numguard·floatparse)과 보안 스위트의 b64strict(base64) 사이에 **hex 디코딩** 레이어가 비어 있었다. hex 토큰·해시·키·서명을 디코딩하는 일은 흔하고, Go/Python/Node 표준 디코더는 **세 가지 철학**으로 갈린다.

---

## ① hexguard — 무의존 strict hex 디코더 + 3자 불일치 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
hex 문자열을 **모호하면 거부**하는 무의존 strict 디코더(짝수 길이·ASCII hex만·공백/접두사 거부)와, "Go/Python/Node가 같은 hex를 다른 바이트로 디코딩한다"를 잡는 3자 불일치 탐지기. 난제(세 디코더의 동치/불일치 판정)가 곧 도구 가치(서명/키/토큰 디코딩 불일치·절삭으로 인한 인증 우회 차단).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **세 철학**: Go `hex.DecodeString`=**strict**, Python `bytes.fromhex`=**ASCII 공백 스킵**, Node `Buffer.from(_,'hex')`=**첫 문제 지점에서 절삭**.
- **공백** `dead beef`·`de ad`·`  dead`·`dead  `·`d e a d`·`ab\tcd`: Python 공백 스킵(=deadbeef/dead), Go 거부, Node 절삭. (Python도 바이트쌍 **내부** 공백 `d e a d`는 거부.)
- **홀수 길이** `dea`: Go·Python 거부, Node 마지막 니블 버리고 `de`.
- **잘못된 문자** `xy`·`de_ad`·`deadg`·`0xdead`: Go·Python 거부, Node 첫 비-hex에서 절삭(`de_ad`→de, `deadg`→dead).
- 수렴 확인: `deadbeef`·`DEADBEEF`(전원 deadbeef)·``(전원 empty) → 무플래그. 11/14 불일치만 플래그.
- 6일 루프 적합: 3개 레퍼런스가 정밀 오라클. 수요 5년+ 확실(모든 토큰·해시·서명·키 디코딩). AI 불필요.
- **정직한 스코프**: b64strict(base64)의 형제. 차별점은 **strict 디코더 + 3자 불일치 탐지 + no_std**. 보편 불변식: `decode_strict`가 성공 ⟺ `hazards()`가 빈 집합(짝수·전부 hex·공백 없음).

### 3. Micro-PoC 실측 결과 (research/round21/hex/LOG.txt)
- 레퍼런스: Go hex, Python bytes.fromhex, Node Buffer.from. 14개 입력.
- 불일치 3클래스(공백·홀수·잘못된 문자), 수렴 3케이스. `make verify.hexguard`로 11/14 불일치 정확 플래그.
- 병목: 공백 처리 정책, 홀수 길이 판정, 유효 문자 집합, 절삭 vs 거부 경계.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. strict 디코더: 정규 hex 수용·홀수/잘못된 문자/공백 거부. ✓
3. 불일치 탐지: 3클래스 전수 플래그, 수렴 무플래그. ✓
4. 강건성: 랜덤 20만 무패닉 + `decode_strict` 성공 ⟺ `hazards()` 빈 집합 + 랜덤 바이트 5만 라운드트립. ✓
5. verify-full: 공백/절삭/대소문자 경계 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
문자 분류(hex·공백·기타)와 길이 판정별 3자 차분 → 최소 재현 → 규칙 수정 → 전 코퍼스 + 수렴 회귀 재검. 공백 정책(바이트쌍 내부 vs 사이)과 절삭 경계가 토큰을 가장 많이 먹는다. 종료: 수렴 0 회귀 + 3클래스 전수 탐지 + 불변식 유지.

---

## 입력-값 파싱 불일치 툴킷(누적)
qsguard(쿼리 파라미터)·jsonguard(JSON 수치)·numguard(정수)·floatparse(실수)·**hexguard(hex 디코딩)**. b64strict(base64, -core 스레드)와 함께 "애플리케이션이 사용자 값을 실제 타입·바이트로 해석하는 지점"의 파서 불일치를 전수 커버.

## 22라운드 판단
- 다중 독립 오라클(3~4자) 값-파싱/디코딩 타깃이 연속 생존(정수·실수·hex). 남은 후보(bool·날짜·기간)는 독립 오라클이 얇아 보류.
- 비중은 나머지 보안 스위트 `-core` 착지 + `httpguard` 통합. 추가 발굴은 다중 독립 오라클 크리스프 타깃에만.
