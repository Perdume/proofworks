# CANDIDATES-40 — Phase 0 40차 발굴 (RFC 4632 CIDR prefix) + 구현

2026-12-09. 생존 1개: ipcanon::prefix(①). 39차 `crates/ipcanon` 확장(새 크레이트 아님 — 파서 재사용, 경로 의존 금지; 30차 spdx+satisfies·35차 jsonpatch+merge와 동일 패턴). `make verify.ipcanon` 통과. 근거는 `research/round40/`.

**자율 선정** 타깃. 39차 IP 주소 정규화의 자연스러운 상위 — **CIDR 프리픽스(RFC 4632) 파싱·정규화·포함 판정**. 오라클은 **CPython `ipaddress.ip_network`(strict + strict=False) + Go `net/netip`(일치)**. "난제"는 strict(호스트 비트 0 강제) vs lenient(마스킹) 의미론, 프리픽스 길이 검증·선행 0 수용, 포함 판정을 두 레퍼런스와 완전히 일치시키는 것. 개발 가치: 방화벽/라우트/허용목록의 CIDR 정규화·서브넷 포함 검사(SSRF 범위 차단).

---

## ① ipcanon::prefix — 무의존 RFC 4632 CIDR 프리픽스 (39차 ipcanon 확장)

### 1. 한 줄 정의 및 난제-도구 결합 구조
`addr/len`(및 bare addr)을 파싱해 정준 네트워크 텍스트(`network/len`)로 바꾸고 포함을 판정하는 무의존 함수군. strict는 프리픽스 길이 밖 호스트 비트가 0이어야 하고(아니면 거부), lenient는 네트워크로 마스킹, bare는 /32·/128. "난제"는 이 strict/lenient 의미론 + 길이 범위·선행 0 수용 + 포함 판정을 `ip_network`·`netip`와 **바이트 단위 일치**시키는 것. 이게 곧 도구 가치: CIDR 허용목록·서브넷 검사에서 정준 네트워크와 정확한 포함이 없으면 범위 우회가 된다.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 두 독립 레퍼런스 일치**: Python `ip_network`(strict·strict=False)와 Go `netip`(ParsePrefix+Masked)이 일치. ip_network를 단일 오라클로 고정.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32. 39차 ipcanon 안에 프리픽스 API를 더해 **주소+CIDR를 한 크레이트**로 공급(경로 의존 금지 → 파서 재사용). 기존 Rust는 `ipnet`/`cidr` 크레이트를 끌어온다.
- **의미론 난제(발견)**: strict는 호스트 비트 0 강제(`192.168.1.5/24` 거부), lenient는 `192.168.1.0/24`로 마스킹. 프리픽스 길이는 선행 0 수용(`/08`→8, `/0128`→128 — 여전히 비정준). 범위 초과(`/33`·`/129`) 거부. **발견/스코프**: `ip_network`는 bare 주소에 zone(`8d::%zone`→/128)을 허용하나 CIDR에선 비정상 — netmask 문자열과 함께 **스코프 밖**으로 정직하게 제외.
- **정직한 스코프**: `/n`·bare 형식만. netmask/hostmask 문자열·프리픽스 zone은 명시적 제외.

### 3. Micro-PoC 실측 결과 (research/round40/ipprefix/)
- 프로브: ip_network strict/lenient/containment = netip 일치 확인, 선행 0·zone 규명.
- gen.py → `crates/ipcanon/tests/prefix_corpus.rs`: PREFIX 17749(9153 strict 거부·1640 비정준) + CONTAINS 6002.
- `make verify.ipcanon`: 프리픽스 **17749/17749** + 포함 **6002/6002 0 불일치** + 39차 주소 28285/28285 유지 + 강건성(랜덤 프리픽스 텍스트 200만 무패닉·멱등, 네트워크 자기포함).
- 이터레이션: 첫 차분에서 zone-bearing bare 프리픽스만 불일치 → zone 스코프 제외 → 0 불일치.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: ip_network strict+lenient 17749 + 포함 6002 완전 일치, 0 불일치. ✓
3. oracle: 39차 주소 28285 유지. ✓
4. robustness: 프리픽스 텍스트 200만 무패닉·멱등·자기포함. ✓
5. documented: strict/lenient·선행 0·bare·포함. ✓
6. verify-full: round39+round40 gen.py 재실행(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분 케이스별 → 마스킹/길이/포함 규칙 수정 → 17749+6002 재검. 호스트 비트 마스킹 경계(바이트 중간 비트), strict 거부 판정, 길이 범위·선행 0, 교차 패밀리 포함이 토큰을 가장 많이 먹는 경계. 종료: ip_network+netip 일치 유지.

---

## 발굴 광맥 메모 (40차)
- IP 레이어가 주소(39차 ipcanon)·CIDR(40차)로 성숙 — 한 무의존 크레이트로 로깅/dedup/allowlist/서브넷 검사 공급. 포맷 정규화 테마의 네트워크 축.
- 전이: IP 집합/범위 연산(병합·차집합), RFC 3986 URI 호스트에 ipcanon 재사용(IP-literal 정규화), SSRF 범위 차단에 prefix_contains 직접 활용.
- 인접 광맥: relative JSON Pointer, JSONPath(RFC 9535 CTS), JSON Schema, dCBOR/CDE, RFC 3986 URI 참조 분해·정규화, UTS-46 IDNA(punycode 재사용).
