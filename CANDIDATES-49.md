# CANDIDATES-49 — Phase 0 49차 발굴 (FNV 해시) + 구현

2026-12-09. 생존 1개: fnv(①). 새 크레이트 `crates/fnv`. `make verify.fnv` 통과. 근거는 `research/round49/`.

**자율 선정** 타깃. 코덱 계열에서 **해시 축**으로 다각화 — **FNV-1 / FNV-1a**(32·64·128비트). 오라클은 **Go `hash/fnv`**(New32/New32a/New64/New64a/New128/New128a). "난제"는 세 폭의 offset basis·prime, FNV-1 vs FNV-1a 순서, 128비트 prime(2^88+2^8+0x3b), Go `Sum(nil)`의 16바이트 big-endian 출력을 바이트 단위로 재현하는 것. 라운드 시작 전 크레이트 인벤토리 확인(48차 교훈)으로 중복 없음 검증.

---

## ① fnv — 무의존 FNV-1/FNV-1a 해시 (Go hash/fnv 패리티, 32·64·128비트)

### 1. 한 줄 정의 및 난제-도구 결합 구조
FNV-1·FNV-1a를 32·64·128비트로 제공하는 무의존·무할당 크레이트. 증분(`Fnv32`…`Fnv128a`)+원샷(`fnv1_32`…`fnv1a_128`)+`core::hash::Hasher` 통합(+`FnvBuildHasher`로 `HashMap` 드롭인). "난제"는 Go hash/fnv와 바이트 단위 일치: (a) 세 폭 offset/prime 상수, (b) FNV-1(`h=h*prime; h^=b`) vs FNV-1a(`h^=b; h=h*prime`) 순서, (c) 128비트 prime=2^88+2^8+0x3b·네이티브 u128 wrapping, (d) `Fnv128::finish_bytes`=`to_be_bytes`로 Go `Sum(nil)` 16바이트 big-endian 일치. 도구 가치: 해시테이블·블룸필터·캐시·콘텐츠 주소화의 기본 해시를 공급망 표면 0·no_std·무할당·wasm으로.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **de-facto stdlib 레퍼런스 = Go hash/fnv**: 6변형 × 1825 입력 0 불일치. 공개 FNV 벡터(offset basis·"a"·"foobar")와도 일치.
- **코덱 편중 다각화**: 43차 checksum(CRC/Adler) 이후 처음으로 비-CRC 해시. 널리 쓰이지만 Rust 생태계의 `fnv` 크레이트는 외부 의존일 때가 많음 → 의존성 0·무할당·no_std·128비트까지 한 크레이트.
- **무할당 no_std**: FNV는 순수 정수 폴드라 `alloc` 불필요. wasm 빌드도 `--no-default-features` 무할당.
- **Hasher 통합**: `core::hash::Hasher`(32·64)+`FnvBuildHasher`(Fnv64a)로 실제 `HashMap` 드롭인 — 작은 키 맵에 FNV가 흔한 선택.

### 3. Micro-PoC 실측 결과 (research/round49/fnv/)
- 상수 검증: 빈 입력=offset basis(세 폭 모두) 확인.
- gen.go → `crates/fnv/tests/corpus.rs`: 1825 케이스(빈·정준 문자열·단일 바이트 256·랜덤 1600, 길이 0..95). 해시는 hex(u32 `0x%08x`·u64 `0x%016x`·128 32-hex).
- `make verify.fnv`: **6변형 × 1825 = 0 불일치** + 강건성(청크 스트리밍=원샷 100만, 6변형 전부). 전체 게이트 ~1초.
- 이터레이션: 매크로로 6변형 생성, 첫 빌드 전건 일치. 유일 수정은 `[u8;16]` try_into 타입 명시와 Hasher 경로 명시 호출.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(무할당), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: Go hash/fnv 6변형 1825 차분 완전 일치, 0 불일치. ✓
3. robustness: 청크 스트리밍=원샷 100만(6변형). ✓
4. documented: offset basis·공개 벡터·FNV-1≠FNV-1a·스트리밍=원샷·Hasher. ✓
5. verify-full: gen.go(+go) 재실행(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분 케이스별 → offset/prime 상수·FNV-1/1a 순서·128 big-endian 출력 검증 → 1825×6 재검. 128비트 prime·wrapping·`Sum(nil)` 바이트 순서가 유일한 미묘점(나머지는 자명). 종료: 6변형 차분 + 스트리밍 불변식 유지. (자명한 알고리즘이라 토큰 소모는 작음 — 이 라운드는 "빠른 승리".)

---

## 발굴 광맥 메모 (49차)
- "Go stdlib(hash/fnv) 바이트 단위 포팅 + 무할당 no_std + core::hash 통합" 패턴. 해시 축을 처음 열었고, Hasher/BuildHasher 통합은 다른 해시로 재사용.
- 라운드 선행 규칙화: **크레이트 인벤토리 확인**(48차 punycode 충돌 교훈) — 이번엔 fnv/hash 부재 확인 후 진행.
- 인접 광맥: base32hex/base16(RFC 4648; Go encoding/base32.HexEncoding·Python base64.b32hexencode — base32 크레이트 미포함 확인), 일반화 CRC(RevEng 카탈로그), binascii BinHex. stdlib 오라클이 없는 해시(xxHash·Murmur3·SipHash)는 공개 벡터+자작 레퍼런스가 필요해 라이브 오라클 대비 약함.
