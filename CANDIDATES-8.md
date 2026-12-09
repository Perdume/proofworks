# CANDIDATES-8 — Phase 0 8차 발굴 (data: URL 파서 혼동)

2026-12-09. 생존 1개: dataurlguard(①). 근거는 `research/round8/`. urlguard(6차)·mimeguard(7차)와 함께 "브라우저 vs 백엔드 파서 패리티" 보안 스위트를 이룬다.

---

## ① dataurlguard — WHATWG 일치 무의존 data: URL 파서 + 디코딩 혼동 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
WHATWG "data: URL processor"(= 브라우저와 `fetch`가 실제로 디코딩하는 그 알고리즘)와 **MIME 타입·본문 디코딩이 일치**하는 무의존 Rust data: URL 파서. 그 위에 "이 data: URL의 타입/본문을 백엔드 파서(Python urllib DataHandler 등)와 브라우저가 다르게 본다"를 잡는 탐지기를 올린다. 난제(data: URL processor 동치)가 곧 도구 가치(새니타이저·스캐너가 브라우저와 같은 바이트/타입을 검증).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **같은 data: URL이 다른 본문으로 디코딩된다**(가장 위험). WPT 72개 중 디코딩된 **본문 바이트가 7건 다름**:
  - `data:; base64,WA` → WHATWG 본문 `"X"`(base64 디코딩), Python `"WA"`(디코딩 안 함). WHATWG는 `base64` 앞뒤 공백을 트리밍하고 대소문자 무시(`;BASe64`)하지만 Python은 정확히 `;base64`만 인정.
  - `data:  ;charset=x   ;  base64,WA`, `data:;base64 ,WA` 등 동일. **브라우저는 디코딩된 페이로드를 실행**하는데 백엔드는 raw base64 텍스트로 본다.
  - `data:,X#X` → WHATWG 본문 `"X"`(프래그먼트 제거), Python `"X#X"`(프래그먼트 포함).
- **MIME 타입 혼동**: Content-Type가 68개 중 38개(essence 32개) 다름. `data:x/x;base64;charset=x,WA` → WHATWG `x/x;charset=x`(base64 마커 제거), Python `x/x;base64;charset=x`. `data:†/†,X` → WHATWG `%e2%80%a0/%e2%80%a0`, Python `†/†`. `data:;x=x,X` → WHATWG `text/plain;x=x`(기본 타입), Python `;x=x`(기본 타입 없음).
- 즉 data: URL의 타입/본문을 Python 파서로 검증하는 새니타이저는 브라우저가 렌더링하는 것과 다른 타입·바이트를 본다 → inert base64로 보이는 것이 브라우저에선 active text/html(CSP/XSS 우회).
- 6일 루프 적합: 작고 정밀한 알고리즘, WPT `data-urls.json` 공식 오라클. 수요 5년+ 확실(data: URL은 상시 XSS/CSP 우회 표면). AI 불필요.

### 3. Micro-PoC 실측 결과 (research/round8/dataurl/LOG.txt)
- 오라클: WPT 72개(실패 4). Python DataHandler 대비: 본문 바이트 7건, Content-Type 38건(essence 32), py-수용-whatwg-거부 1, py-거부-whatwg-수용 8.
- 병목: `;base64` 마커 트리밍·대소문자, 프래그먼트 제거, 기본 타입 `text/plain;charset=US-ASCII`, 타입 퍼센트 인코딩.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p dataurlguard` 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드.
2. WHATWG 적합성: 체크인한 WPT 코퍼스에서 dataurlguard의 MIME 타입·디코딩 본문이 WHATWG와 100% 일치(실패는 실패로).
3. 혼동 탐지: Python/기타 파서와 타입·본문이 다른 입력을 전수 플래그.
4. base64 전수: 공백·대소문자·패딩 변형 퍼즈 무불일치.
5. verify-full: 퍼센트 디코딩·프래그먼트·charset 경계 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
파싱 단계(스킴 제거, MIME 추출, `;base64` 판정, 본문 디코딩)별로 WPT+퍼즈 차분 → 최소 재현 축소 → 규칙 수정 → 전 코퍼스 + 디코딩 혼동 재검. base64 마커 트리밍과 퍼센트 디코딩이 토큰을 가장 많이 먹는다. 종료: WPT 0 불일치 + 디코딩 혼동 입력을 전부 탐지.

---

## 보안 스위트 노트
urlguard(6차, SSRF)·mimeguard(7차, Content-Type/XSS)·dataurlguard(8차, data: URL/XSS)는 모두 "브라우저가 실제로 하는 파싱 vs 백엔드가 검증에 쓰는 파싱"의 불일치를 겨냥한다. 한 크레이트군으로 묶으면 "브라우저 패리티" 보안 검증 툴킷이 된다(각각 독립 크레이트, 공용 오라클 하네스 공유).

## 9라운드 씨앗
- 멀티파트 form-data 경계 파싱 차분(백엔드 프레임워크) — 요청 스머글링.
- 쿠키 파싱(RFC 6265bis, `__Host-`/`__Secure-`) 브라우저 vs 백엔드.
- `.editorconfig` 공식 스위트 적합성.
- HTTP Structured Field Values(RFC 8941) 공식 스위트 적합성.
