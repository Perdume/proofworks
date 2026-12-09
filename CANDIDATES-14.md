# CANDIDATES-14 — Phase 0 14차 발굴 (쿠키 파싱 RFC 6265bis)

2026-12-09. 생존 1개: cookieguard(①). 근거는 `research/round14/`.

---

## ① cookieguard — RFC 6265bis 정확 무의존 쿠키 파서 + 접두사 강제 + 불일치 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
Cookie 요청 헤더(§5.4)와 Set-Cookie(§5.5/§5.2) 알고리즘을 **스펙 그대로** 파싱하고 `__Host-`/`__Secure-` 접두사 불변식(§5.6)을 **강제**하는 무의존 Rust 쿠키 파서. 그 위에 "Go/Python 백엔드가 같은 헤더를 다르게 쪼갠다"를 잡는 불일치 탐지기를 올린다. 난제(6265bis 알고리즘 동치)가 곧 도구 가치(세션 고정·쿠키 주입·접두사 우회 차단).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **같은 헤더가 다른 쿠키 집합을 낸다.**
  - `a=b; ; c=d` → Python이 빈 쌍에서 **멈추고 c=d를 버림**({a:b}). RFC §5.4는 빈 조각을 건너뛰고 계속(Go는 {a:b,c:d}로 정확). `; ;`를 주입해 뒤 쿠키를 Python 백엔드에서 사라지게 하는 쿠키-하이딩.
  - `a="b; c"`(따옴표) → Python은 쿠키 유지, **Go는 통째로 버림**({}). 둘 다 스펙과 다르게, 서로 다르게.
  - `a= b ` → Go는 값에 **앞 공백 유지**(' b'), Python은 트림.
  - `a=b c=d`(Set-Cookie) → Python 2개, Go 1개.
- **공유 보안 공백(§5.6 접두사 미강제)**: `__Host-a=b; Domain=x.com; Secure`를 Python·Go **둘 다 Domain 유지**. 브라우저는 거부하는데 백엔드는 수용 → `__Host-` 보장이 깨짐. `__Secure-`도 Secure 없이 수용.
- 6일 루프 적합: 6265bis 알고리즘이 정밀한 오라클. 수요 5년+ 확실(모든 웹 백엔드·세션 보안). AI 불필요.
- **정직한 스코프**: Rust `cookie` 크레이트 존재. 차별점은 요청측 §5.4 알고리즘 정확 구현 + 접두사 강제 + 불일치 탐지 + no_std이지 새 쿠키 저장소가 아니다.

### 3. Micro-PoC 실측 결과 (research/round14/cookie/LOG.txt)
- 레퍼런스: Go net/http, Python http.cookies. 요청측 빈쌍·따옴표·공백 불일치, Set-Cookie 분리 불일치, 접두사 둘 다 미강제.
- 병목: `;` 분리 + 빈 조각 처리, OWS 트림, 따옴표, 접두사 불변식, Max-Age/Expires 검증.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p cookieguard` 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드.
2. 6265bis 적합성: 체크인 코퍼스에서 Cookie/Set-Cookie 파싱이 스펙 알고리즘과 100% 일치.
3. 접두사 강제: `__Host-`(Domain 금지·Path=/·Secure)·`__Secure-`(Secure) 위반을 전수 거부/플래그.
4. 불일치 탐지: Go/Python이 다르게 쪼개는 헤더(빈쌍·따옴표·공백)를 전수 플래그.
5. verify-full: OWS·제어문자·Max-Age/Expires 경계 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
파싱 단계(`;` 분리, 조각별 `=`/트림, 속성 파싱, 접두사 검증)별로 스펙 차분 → 최소 재현 → 규칙 수정 → 전 코퍼스 + 접두사 재검. 빈 조각 처리와 접두사 불변식이 토큰을 가장 많이 먹는다. 종료: 코퍼스 0 불일치 + 쿠키-하이딩/접두사-우회 입력 전수 탐지.

---

## 보안 스위트(누적)
urlguard·ipresolve·idnaguard·mimeguard·dataurlguard·b64strict·cookieguard는 "레이어마다 파서가 같은 입력을 다르게 본다"를 겨냥한 무의존 보안 패리티 툴킷을 이룬다(URL·IP·도메인·MIME·data:·base64·쿠키).

## 15라운드 씨앗
- 멀티파트 form-data 경계 — 요청 스머글링(오라클 설계 필요).
- HTTP Range/If-Range 헤더 파싱 차분.
- 발굴 성숙도 저하 — 구현 지원·통합으로 비중 이동 검토.
