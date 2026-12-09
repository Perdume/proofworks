# CANDIDATES-13 — Phase 0 13차 발굴 (Base64 가변성 / 정규형)

2026-12-09. 생존 1개: b64strict(①, 모던). 근거는 `research/round13/`.

---

## ① b64strict — RFC 4648 정규형 강제 무의존 base64 코덱 + 가변성 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
RFC 4648 §3.5(정규 인코딩: 미사용 트레일링 비트는 0이어야 함)를 **기본으로 강제**하는 무의존 Rust base64 코덱. 알파벳 명시(std/url 혼동 없음), 선택적 상수시간. 그 위에 "Python 기본값·Node가 조용히 받아들이는 가변 base64"를 잡는 탐지기를 올린다. 난제(정규형 강제)가 곧 도구 가치(토큰/서명 검증 시 가변성=취약점 제거).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **가변성(malleability)**: 서로 다른 인코딩이 같은 바이트로 디코딩되는 것을 **Go StdEncoding.Strict()만 거부**. `aGVsbG8=`와 `aGVsbG9=`가 둘 다 "hello", `Zg==`와 `Zh==`가 둘 다 "f"로 디코딩되는 것을 Python 기본값(validate=False)·Go 기본 StdEncoding·Node가 전부 수용 → base64/JWT 서명 우회 클래스.
- **Node `Buffer.from(x,'base64')`는 극단적으로 관용**: 공백 제거, 알파벳 외 문자 건너뜀, 중간 `=`에서 잘라냄, url-safe와 standard 알파벳을 한 호출에서 동시 수용, 불가능한 길이도 디코딩. 쓰레기를 넣어도 바이트가 나온다 — 알려진 인증 버그 원천.
- **Python 기본값(validate=False)**이 공백·비정규 입력을 조용히 수용하고, 안전한 validate=True가 기본이 아니다.
- 6일 루프 적합: 알고리즘이 작고 RFC 벡터가 오라클. 수요 5년+ 확실(토큰·서명 검증). AI 불필요.
- **정직한 스코프**: Rust `base64` 크레이트는 이미 strict/정규 설정을 제공. 차별점은 무의존/no_std + 정규형 **기본** + 가변성 탐지기 + Node/Python-기본이 가변임을 보인 교차 증거이지 새 알고리즘이 아니다.

### 3. Micro-PoC 실측 결과 (research/round13/base64/LOG.txt)
- 오라클: RFC 4648 §3.5/§3.3. 20개 케이스. Go Strict만 비정규 트레일링/패드 비트 거부. Python 기본·Go 기본·Node는 가변. Node는 거의 모든 쓰레기 수용.
- 병목: 트레일링 비트 0 검증, 알파벳 선택(std/url), 패딩 규칙, 비알파벳 문자 거부.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p b64strict` 1줄, no_std, `forbid(unsafe_code)`, wasm32 빌드.
2. 정규형: 전수 트레일링-비트 벡터에서 비정규 입력을 전부 거부, 정규 입력만 수용.
3. 왕복: encode→decode 항등, decode→encode가 입력과 바이트 동일(정규).
4. 가변성 탐지: Python-기본/Node가 수용하지만 정규형이 아닌 입력을 전수 플래그.
5. verify-full: std/url 알파벳·패딩 유무·상수시간 경로 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
디코더 상태(쿼드 누적, 트레일링 비트 검증, 패딩)별로 RFC 벡터 + 가변성 코퍼스 차분 → 최소 재현 → 규칙 수정 → 왕복/정규 재검. 트레일링 비트 검증과 알파벳 처리가 토큰을 가장 많이 먹는다. 종료: 정규 코퍼스 0 오수용 + 가변 입력(aGVsbG9=, Zh==) 전수 탐지.

---

## 14라운드 씨앗
- 쿠키 파싱(RFC 6265bis) — 오라클 확보 검토.
- 멀티파트 form-data 경계 — 요청 스머글링.
- Punycode(RFC 3492) 단독 벡터(idnaguard 하위 추출).
- 발굴 성숙도 저하 시 구현 지원·통합으로 비중 이동.
