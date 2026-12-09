# CANDIDATES-39 — Phase 0 39차 발굴 (RFC 5952 IPv6/IPv4 canonicalization) + 구현

2026-12-09. 생존 1개: ipcanon(①). 새 크레이트 `crates/ipcanon`. `make verify.ipcanon` 통과. 근거는 `research/round39/`.

**자율 선정** 타깃. 코덱·국제화 계열에 이어 **네트워크 주소 텍스트 정규화** — **RFC 5952 IPv6(+IPv4) 캐노니컬 텍스트**. 하나의 IPv6 주소가 수많은 철자를 가지므로(대소문자·선행 0·`::` 위치·IPv4 임베드) RFC 5952가 유일 정준형을 고정한다. 오라클은 **CPython `ipaddress`(.compressed = RFC 5952) + Go `net/netip`(일치)**. "난제"의 핵심은 **최장 0-런 압축(동률 시 최좌) + IPv4-mapped `::ffff:0:0/96` 점표기 + 엄격 파싱**을 두 레퍼런스와 완전히 일치시키는 것. 개발 가치: 로깅·중복제거·허용목록 정규화(두 철자가 한 주소면 ACL/SSRF 우회).

---

## ① ipcanon — 무의존 RFC 5952 IP 주소 캐노니컬라이저

### 1. 한 줄 정의 및 난제-도구 결합 구조
IPv4/IPv6 텍스트를 파싱해 RFC 5952 정준 텍스트로 바꾸는 무의존 함수. "난제"는 (a) 최장 연속 0-그룹 런을 `::`로 압축(동률 최좌, 길이 1은 비압축), (b) IPv4-mapped 블록(`groups[0..=4]==0 && groups[5]==0xffff`)만 끝 32비트를 점표기, (c) 소문자·선행 0 제거, (d) 엄격 파싱(선행 0 octet·다중 `::`·빈 그룹·zone 규칙)을 **두 레퍼런스(ipaddress·netip)와 바이트 단위 일치**시키는 것. 이게 곧 도구 가치: 텍스트 기준 dedup/allowlist에서 **유일 정준형**이 없으면 한 주소의 두 철자가 둘로 새어 ACL/SSRF 우회가 된다. 수용 철자 28285 중 **13634가 비정준**.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 두 독립 레퍼런스 일치**: Python `ipaddress`(.compressed)와 Go `net/netip`(.String)이 RFC 5952 정준형에 완전 일치(프로브 확인). ipaddress를 수용·정준형 단일 오라클로 고정, netip 일치는 LOG에 기록.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32 빌드되는 RFC 5952 캐노니컬라이저. Rust std `Ipv6Addr::Display`는 RFC 5952를 **따르지 않는다**(예: 선행 0 없는 소문자이지만 단일 0 그룹·최장 런 규칙이 다를 수 있고 mapped 점표기 안 함). 이 크레이트는 RFC 5952를 정확히 재현하면서 의존성 0.
- **엄격·zone 난제(발견)**: ipaddress는 IPv4 octet 선행 0을 거부하고, zone id(`%zone`)를 IPv6에 한해 수용·원형 보존(대소문자·공백 포함, IPv4+zone 거부). 차분 과정에서 zone 수용을 규명해 정확히 반영. 최장-런 동률·IPv4-mapped 점표기가 가장 미묘한 경계.
- **정직한 스코프**: RFC 5952(+RFC 4007 zone 보존)와 일치. CIDR/프리픽스·범위 연산은 스코프 밖(명시).

### 3. Micro-PoC 실측 결과 (research/round39/ipcanon/)
- 프로브: ipaddress=netip 정준형 일치 확인(최장 런·mapped 점표기·대소문자). IPv4 선행 0 거부, zone 규칙 규명.
- gen.py → `crates/ipcanon/tests/corpus.rs`: 28285 케이스(주소당 다중 철자 + mapped + IPv4 + junk + 표적 invalid).
- `make verify.ipcanon`: **28285/28285 0 불일치**(7726 거부 + 13634 비정준 플래그) + 강건성(랜덤 텍스트 200만 무패닉·멱등, 랜덤 16바이트 주소 100만 왕복).
- 이터레이션: 첫 빌드에서 zone id 3건만 불일치(ipaddress가 `%zone` 수용) → zone 처리 추가 → 28285/28285.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: ipaddress 차분 28285 완전 일치(거부·비정준 포함), 0 불일치. ✓
3. robustness: 랜덤 텍스트 200만 무패닉·멱등 + 랜덤 주소 100만 왕복. ✓
4. documented: 압축·mapped 점표기·엄격 파싱·zone. ✓
5. verify-full: gen.py 재실행으로 ipaddress 오라클 재생성(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분 케이스별 → 압축/파싱/zone 규칙 수정 → 28285 코퍼스 재검. 최장-런 동률(최좌), IPv4-mapped 판정(`::ffff:0:0/96`), 선행 0·다중 `::`·빈 그룹·zone 수용이 토큰을 가장 많이 먹는 경계. 종료: ipaddress + netip 일치 유지.

---

## 발굴 광맥 메모 (39차)
- 포맷 정규화 테마(JCS 36차·base32 37차·punycode 38차)에 **IP 텍스트 정규화** 추가. "유일 정준형 부재 → 텍스트 dedup/allowlist 우회"는 urlguard·b64strict·base32와 동형(보안 가치).
- std `Ipv6Addr::Display`가 RFC 5952를 완전히 따르지 않는 공백을 무의존으로 메움.
- 인접 광맥: CIDR/프리픽스 파싱·정규화(RFC 4632), IP 범위/집합 연산, relative JSON Pointer, JSONPath(RFC 9535 CTS), dCBOR/CDE, RFC 3986 URI 참조 분해·정규화(호스트에 ipcanon 재사용 가능), UTS-46 IDNA(punycode 재사용).
