# CANDIDATES-43 — Phase 0 43차 발굴 (데이터 체크섬 4종) + 구현

2026-12-09. 생존 1개: checksum(①). 새 크레이트 `crates/checksum`. `make verify.checksum` 통과. 근거는 `research/round43/`.

**자율 선정** 타깃. 파서·정규화 계열에서 벗어나 **무결성 체크섬 4종**을 한 크레이트로: **CRC-32**(IEEE 802.3; gzip·zlib·PNG), **CRC-32C**(Castagnoli; iSCSI·ext4·Btrfs), **Adler-32**(zlib 스트림 헤더), **CRC-64/XZ**(ECMA-182; `.xz`). 오라클은 **Go `hash/crc32`·`hash/adler32`·`hash/crc64`**(crc32c·crc64/xz의 정식 레퍼런스)와 **Python `zlib`**(crc32·adler32의 독립 2차 오라클). "난제"는 반사(reflected) 다항식·init/xorout, Adler-32의 NMAX=5552 블록 지연 모듈로, 전 범위에서 레퍼런스와 **비트 단위** 일치. 검증은 RevEng 카탈로그 체크값으로 제3자가 수 초 내 확인.

---

## ① checksum — 무의존 CRC-32 / CRC-32C / Adler-32 / CRC-64/XZ

### 1. 한 줄 정의 및 난제-도구 결합 구조
네 가지 표준 데이터 체크섬을 일괄/증분 두 형태로 제공하는 무의존 크레이트(일괄 `crc32`/`crc32c`/`adler32`/`crc64_xz` + 증분 `Crc32`/`Crc32c`/`Adler32`/`Crc64Xz`). "난제"는 (a) 반사 다항식 테이블·init 0xFFFF…·최종 xorout을 네 알고리즘 각각 정확히, (b) Adler-32의 NMAX=5552 블록 지연 모듈로(오버플로 없이), (c) 입력을 임의 청크로 쪼개도 일괄과 동일(증분 불변식), (d) 1 MB까지 전 범위에서 Go·zlib과 바이트 단위 일치시키는 것. 이게 곧 도구 가치: gzip/zlib/PNG·ext4/Btrfs·`.xz`의 무결성 검사를 공급망 표면 0·no_std·wasm으로.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 정식 레퍼런스 두 종**: Go stdlib가 네 알고리즘 모두의 정식 레퍼런스(특히 Python stdlib에 없는 crc32c·crc64/xz). 추가로 Python `zlib`가 crc32·adler32의 독립 2차 오라클 — gen.py가 **모든 행**(명시 입력 + 시드 재구성 대용량 입력)에서 `zlib.crc32`/`zlib.adler32`를 재도출해 Go와 일치 검증 후에만 코퍼스 방출. 2201+64행 전부 일치.
- **카탈로그 체크값으로 즉시 검증**: `"123456789"`의 체크값 crc32=0xcbf43926·crc32c=0xe3069283·adler32=0x091e01de·crc64xz=0x995dc9bbdf1939fa는 RevEng CRC 카탈로그 공개값. 제3자가 수 초 내 진위 판별.
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe_code)`·힙 할당 0·wasm32. 테이블은 `const fn`으로 컴파일 타임 생성(런타임 초기화 없음). 기존 `crc32fast`/`crc`/`adler` 대비 네 알고리즘을 의존성 0·동일 API로 묶음.
- **흔한 버그 규명(문서화)**: 빈 입력이 전부 0이 아님 — Adler-32는 1(a=1, b=0). CRC-32와 CRC-32C는 **다항식만 다른** 동형 구조라 혼동 시 침묵 손상 미검출. 둘 다 앵커로 고정.

### 3. Micro-PoC 실측 결과 (research/round43/checksum/)
- 오라클 확인: Go에서 네 체크값·빈 입력값 확인(crc32=0xcbf43926, crc32c=0xe3069283, adler32=0x091e01de, crc64xz=0x995dc9bbdf1939fa; 빈 입력 0/0/1/0).
- gen.go → cases.tsv → gen.py → `crates/checksum/tests/corpus.rs`: 명시 2201 케이스(구조 앵커 + 256 단일 바이트 + 랜덤 길이 0..=160) + 시드 64행(공유 xorshift64* 스트림, 길이 5551/5552/5553·11103/11104/11105 NMAX 경계 포함, 최대 1 MB).
- `make verify.checksum`: **2201+64 0 불일치**(crc32·adler32는 zlib와도 일치) + 강건성(청크 4000회 분할 = 일괄, NMAX 경계 바이트 단위 투입, 빈 update no-op, 랜덤 20만 무패닉).
- 이터레이션: 양 오라클 첫 빌드 일치(반사 테이블법 표준 + 체크값으로 고정). 유일 설계 결정은 대용량 코퍼스 표현 — 공유 스트림으로 1 MB를 TSV 1행에 담고 gen.py가 독립 재구성·zlib 검증.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std, `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: Go 차분 2201+64 완전 일치, 0 불일치(crc32·adler32 zlib 교차검증). ✓
3. robustness: 청크 불변식 4000회 + NMAX 경계 바이트 투입 + 랜덤 20만 무패닉. ✓
4. documented: 카탈로그 체크값·빈 입력 (0,0,1,0)·세 다항식. ✓
5. verify-full: gen.go(+go)·gen.py(+zlib) 재실행(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분/강건성 실패 → 테이블·init/xorout·NMAX 모듈로·증분 상태 수정 → 2201+64 + 청크 불변식 재검. Adler-32 블록 경계, 증분/일괄 등가, 음수 없는 u32/u64 경계가 토큰을 가장 많이 먹는 지점. 종료: Go·zlib 차분 + 청크 불변식 유지.

---

## 발굴 광맥 메모 (43차)
- 파서 계열에서 **알고리즘 커널**(무결성 체크섬)로 축을 확장. "정식 레퍼런스(Go)+2차 오라클(zlib) 차분 + 증분=일괄 속성 + 카탈로그 체크값"은 다른 해시/체크섬에 그대로 전이. 공유 xorshift64* 스트림으로 대용량 케이스를 1행에 담는 코퍼스 기법도 재사용 가능.
- 인접 광맥: FNV-1/FNV-1a·CRC-16 계열(모뎀/USB), base-N 체크 문자(Luhn·Verhoeff·ISO 7064 — IBAN/신용카드), zlib/gzip **헤더** 파서(Adler-32 재사용), CRC 파라미터 일반화(RevEng 모델 테이블), RFC 3986 §6 정규화(uriref 재사용), RFC 5322 email date(httpdate Hinnant 재사용).
