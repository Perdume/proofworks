# CANDIDATES-17 — Phase 0 17차 발굴 (JSON 파서 상호운용 불일치 RFC 8259)

2026-12-09. 생존 1개: jsonguard(①). 근거는 `research/round17/`.

JSON은 모든 서비스 간 공용 포맷이지만, 같은 바이트열을 Go/Python/Node 표준 라이브러리가 **다른 값으로** 읽는 지점이 있다. 17차는 세 stdlib 파서를 20개 문서로 3자 차분해 **보안 직결 수치 불일치**를 실측.

---

## ① jsonguard — 무의존 무손실 JSON 수치 파서 + 파서 상호운용 불일치 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
JSON(RFC 8259)을 **무손실 수치 모델**로 파싱(정수 토큰을 float64로 깎지 않고 보존, float64-불안전 수치를 표시)하고, "Go/Node 서비스와 Python 서비스가 같은 JSON을 다른 값으로 읽는다"를 잡는 무의존 Rust 탐지기. 난제(세 stdlib의 수치/문자열 해석 동치·불일치 판정)가 곧 도구 가치(대형 id·금액·nonce 상호운용 버그, NaN/Infinity 주입, 서로게이트 정규화 우회 차단).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **A. 정수 정밀도(보안 치명적)**:
  - `2^53+1` = `9007199254740993` → Python **정확**, Go·Node → float64 `9007199254740992`(끝자리 소실).
  - `>u64` = `100000000000000000001` → Python **정확**, Node → `...000`, Go → `1e+20`. Python만 다름.
  - → Python 서비스와 Go/Node 서비스가 같은 id/금액/nonce를 **다른 수**로 읽음. 고전적 JSON 상호운용 인가·정산 버그.
- **B. 수치 오버플로** (`1e999`, `-1e999`): Go → **에러**, Python·Node → `±Infinity`. Go 거부, 나머지는 비유한값 생성.
- **C. NaN/Infinity 리터럴** (RFC 8259상 invalid): Python `json.loads`(`allow_nan=True` 기본값) → **수용**, Go·Node → 거부. Python만 비표준 토큰 수용.
- **D. 외톨이 서로게이트** (`"\ud800"`): Go → **U+FFFD로 치환**, Python·Node → `\ud800` 보존. 정규화·라운드트립 불일치(WAF/인코더 우회).
- **E. 음의 0** (`-0`): Go → `-0.0` 보존, Python·Node → `0`. 저영향, 실재.
- **수렴 확인(3자 일치)**: 중복키(세 파서 모두 last-wins), 타입혼합 중복키, 유효 서로게이트쌍(U+1F600), leading zero/`+`/trailing comma/trailing data/BOM(전원 거부), `0.1`·`1.0000000000000002`(동일 float), 빈 입력, top-level 스칼라 — 12개 수렴. 불일치는 수치·서로게이트에 집중, 크리스프.
- 6일 루프 적합: 세 stdlib가 정밀 오라클(초 단위 재현). 수요 5년+ 확실(모든 API·마이크로서비스 경계). AI 불필요.
- **정직한 스코프**: JSONTestSuite("Minefield")가 **적합성**을, Bishop Fox 2017이 상호운용 취약성을 **문서화**했다. 차별점은 그걸 **무의존 no_std 탐지기**로 구현 — float64-불안전 정수·NaN/Inf·외톨이 서로게이트를 전수 플래그하고, 정수 토큰을 무손실 보존하는 파서. 새 범용 JSON 파서(serde_json 등)가 아니라 "두 파서가 다르게 읽을 입력"을 거부하는 방어 도구.

### 3. Micro-PoC 실측 결과 (research/round17/json/LOG.txt)
- 레퍼런스: Go encoding/json(1.24), Python json.loads(3.13 기본값), Node JSON.parse(v22).
- 불일치 5클래스(A~E), 수렴 12케이스. surrogate_pair는 렌더 아티팩트로 제외(세 파서 U+1F600 동일).
- 병목: 수치 토큰 렉싱(정수/실수/지수 경계), float64 안전 범위 판정(|x|≤2^53), 오버플로·NaN/Inf 정책, `\uXXXX` 서로게이트 페어링·치환 정책.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p jsonguard` 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드.
2. RFC 8259 적합성: 체크인 코퍼스에서 well-formed 문서 파싱·거부가 스펙과 100% 일치(수렴 12케이스 포함).
3. 불일치 탐지: float64-불안전 정수·`1e999` 오버플로·NaN/Inf·외톨이 서로게이트를 전수 플래그 + 어느 파서군이 outlier인지 리포트.
4. 무손실 보존: 정수 토큰 라운드트립이 원문 자릿수를 보존(float64로 안 깎음).
5. verify-full: 큰 정수·깊은 중첩·`\uXXXX` 경계·수치 지수 극단 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
렉서 단계(수치 토큰, 문자열 이스케이프/서로게이트, 구조) 각각 3자 차분 → 최소 재현 축소 → 정책/규칙 수정 → 전 코퍼스 + 수렴 회귀 재검. 수치 토큰 분류(정수 vs float64-불안전)와 서로게이트 정책이 토큰을 가장 많이 먹는다. 종료: 수렴 코퍼스 0 회귀 + 5클래스 불일치 입력 전수 탐지 + outlier 지목 정확.

---

## 보안 스위트(누적, 페이로드 레이어 추가)
urlguard·ipresolve·idnaguard·mimeguard·dataurlguard·b64strict·cookieguard·multiguard(호스트~바디), qsguard(파라미터), **jsonguard**(JSON 페이로드 수치/문자열 해석). HTTP 입력 스택 전층 + 공용 페이로드 포맷 패리티.

## 18라운드 판단
- 파서-불일치 광맥의 "크리스프 stdlib 3자 오라클" 영역이 JSON으로 사실상 정점. 남은 씨앗(HTTP Range, Accept q-value, chunked)은 stdlib 독립 오라클이 1개뿐이라 차분 강도가 약함 → 발굴 가치 하락.
- 비중을 생존 후보 구현 완주·`httpguard` 통합으로 이동. 추가 발굴은 3자 이상 독립 오라클이 확보되는 크리스프 타깃에만.
