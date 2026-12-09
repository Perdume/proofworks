# CANDIDATES-41 — Phase 0 41차 발굴 (RFC 3986 URI reference resolution) + 구현

2026-12-09. 생존 1개: uriref(①). 새 크레이트 `crates/uriref`. `make verify.uriref` 통과. 근거는 `research/round41/`.

**자율 선정** 타깃. 포맷/주소 정규화 계열에 이어 **URI 참조 해석(RFC 3986 §5)** — 상대 참조를 base에 대해 절대 URI로 해석(`<a href>`·HTTP 리다이렉트·링크 재작성의 핵심). 오라클은 **RFC 3986 §5.4 권위 예제표(정상+비정상 42개) + Go `net/url` ResolveReference 차분**(§5.4 전표 일치 확인). "난제"는 §5.2.2 Transform References + §5.2.3 Merge + §5.2.4 remove_dot_segments + §5.3 recompose를 순수 구문적으로 정확히 구현하는 것. 개발 가치: 의존성 0의 URI 해석기(브라우저·HTTP 클라이언트·크롤러).

---

## ① uriref — 무의존 RFC 3986 URI 참조 해석기

### 1. 한 줄 정의 및 난제-도구 결합 구조
base와 reference를 받아 RFC 3986 §5.2(strict)로 해석해 절대 URI를 내는 무의존 함수. 순수 구문적(퍼센트 디코드/인코드·대소문자·authority 검증 안 함). "난제"는 Transform References(scheme/authority/path/query의 상속·대체 분기), Merge Paths, remove_dot_segments(`.`/`..` 세그먼트 제거의 정확한 상태기계), recompose를 §5.4 권위표와 바이트 단위로 일치시키는 것. strict = scheme 있는 참조는 scheme 유지(`http:g`→`http:g`). 이게 곧 도구 가치: 무거운 `url` 크레이트 없이 링크 해석.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 권위 예제표 + 충실 레퍼런스**: RFC 3986 §5.4는 (정상 23 + 비정상 19) base에 대한 참조 해석의 권위 표. Go `net/url`이 이 전표에 완전 일치(프로브 확인)하고 authority 있는 base에서 순수 §5.2와 동치 → 대규모 차분 오라클. §5.4 표는 테스트에 직접 하드코딩(권위값 대조).
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·wasm32. Rust `url` 크레이트는 `idna`·`percent-encoding`·`form_urlencoded` 등 무거운 트리. uriref는 **§5 해석만** 의존성 0으로 제공.
- **Go 특이점 스코프(발견)**: Go `net/url`은 순수 §5.2에서 벗어나는 지점이 있다 — (a) scheme 있는 상대 참조를 opaque로 보고 dot 제거 안 함, (b) 빈 authority/query/fragment·빈 경로 세그먼트(`//`)를 정규화로 제거, (c) 빈 참조에 base fragment 유지(§5.2.1은 base fragment 무관). 이들을 차분 코퍼스에서 **정직하게 제외**(§5.4 표가 직접 커버). 크레이트 자체는 RFC 충실(빈 query/fragment 유지, scheme-ful 참조도 dot 제거).
- **정직한 스코프**: §5 해석 + remove_dot_segments. §6 정규화(대소문자·퍼센트)·파싱 검증은 스코프 밖(명시, 순수 구문적).

### 3. Micro-PoC 실측 결과 (research/round41/uriref/)
- 프로브: Go net/url §5.4 전표 misses 0/31, strict 확인.
- gen.go → cases.tsv → gen.py → `crates/uriref/tests/corpus.rs`: 27816 케이스(authority-ful base, clean 참조 서브셋).
- `make verify.uriref`: §5.4 **42/42** + Go 차분 **27816/27816 0 불일치** + 강건성(랜덤 텍스트 200만 parse/recompose 항등·remove_dot_segments 멱등·dot 세그먼트 없음·무패닉, 절대 참조 20만 자기해석).
- 이터레이션: §5.4 표 첫 빌드 통과. 차분 첫 실행 1801 발산(전부 Go 특이점) → clean 서브셋으로 좁혀 0 불일치.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: §5.4 42 + Go 차분 27816 완전 일치, 0 불일치. ✓
3. robustness: parse/recompose 항등 + remove_dot_segments 멱등·dot-free + resolve 무패닉. ✓
4. documented: remove_dot_segments 작업 예제. ✓
5. verify-full: gen.go(+go)·gen.py 재실행(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분 케이스별 → Transform/Merge/remove_dot_segments 수정 → 27816+§5.4 재검. remove_dot_segments 상태기계(`/../` 경계·output pop), merge 경로(authority+빈 경로), strict scheme 분기가 토큰을 가장 많이 먹는 경계. 종료: §5.4 + Go 차분 일치 유지.

---

## 발굴 광맥 메모 (41차)
- 포맷 정규화 테마(JCS·base32·punycode·ipcanon)에 **URI 해석** 추가. "권위 예제표를 하드코딩 + 충실 레퍼런스의 교집합 서브셋으로 대규모 차분"이라는 오라클 패턴(Go 특이점은 정직하게 스코프 아웃).
- 전이: §6 syntax-based normalization(대소문자·퍼센트·dot)·IP-literal 호스트(ipcanon 재사용)·IRI(RFC 3987); uriref는 그 토대.
- 인접 광맥: relative JSON Pointer, JSONPath(RFC 9535 CTS), JSON Schema, dCBOR/CDE, UTS-46 IDNA(punycode 재사용), RFC 3986 §6 정규화.
