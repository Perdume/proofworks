# CANDIDATES-28 — Phase 0 28차 발굴 (Package URL 파싱/정규화) + 구현

2026-12-09. 생존 1개: purl(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/purl, `make verify.purl` 통과). 근거는 `research/round28/`.

**자율 선정** 타깃. 23차(imgref, 컨테이너 이미지 레퍼런스)로 시작한 공급망 레이어의 핵심 식별자인 **Package URL(purl)**로 이동. purl은 CycloneDX·SPDX(SBOM)와 OSV·GHSA(취약점 피드)의 공통 패키지 식별자다. 파이프라인의 두 도구가 같은 purl 문자열을 서로 다르게 파싱·재직렬화하면(스코프 `@` 미인코딩, 쿼리파이어 순서, `pypi` 이름 소문자화 누락) 같은 패키지에 다른 식별자가 생겨 취약점 매칭이 조용히 누락된다 — 공급망 정확성 문제. 실행 가능한 레퍼런스(packageurl-go v0.1.7, **Syft/Grype 내장**)가 오라클이라 제3자가 `gen.py` 재실행으로 수 초 내 진위 판별 가능(Track B/D: 표준 포맷의 정확 재현 + 레퍼런스 대조).

---

## ① purl — 무의존 Package URL 파서/정규화기/캐노니컬 인코더

### 1. 한 줄 정의 및 난제-도구 결합 구조
purl 문자열을 파싱·정규화해 캐노니컬 형태로 재직렬화하는 무의존 코어. `FromString`(스킴 검사·슬래시 스트립·서브패스/쿼리 분리·우측-우선 `@`/`/` 분할·세그먼트별 percent 디코딩) → `Normalize`(타입별 정규화·쿼리파이어 정렬/소문자화/빈값 제거/중복 거부·서브패스 `.`/`..` 규칙·타입별 커스텀 규칙) → `ToString`(세그먼트별 percent 인코딩·대문자 hex) 파이프라인을 **packageurl-go v0.1.7과 바이트 단위로 동일하게** 재현. 난제(SBOM 레퍼런스 구현의 정확 재현)가 곧 도구 가치(스캐너·WASM 정책 샌드박스·레지스트리 미러가 쓸 드롭인 no_std/wasm 라이브러리). 6989 케이스 **0 불일치**.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 실행 가능한 레퍼런스**: packageurl-go v0.1.7은 Syft·Grype(가장 널리 배포된 SBOM/스캔 도구)에 내장된 purl 구현. `go get`로 재실행 가능 → 제3자가 `gen.py`로 재검증.
- **기존 Rust `packageurl` 크레이트와의 결정적 차이**: crates.io의 `packageurl`은 `percent-encoding`·`phf`에 의존한다. 스캐너·WASM 정책 샌드박스·no-allocator-churn 문맥에 넣을 **의존성 0** purl 파서가 없었다. 공급망 도구가 공급망 표면(트랜지티브 의존성)을 가지는 모순을 제거.
- **핵심 재현 난제**: (a) percent 디코딩 = Go `url.PathUnescape`(`%`는 2 hex 필수, `+`는 리터럴), (b) 우측-우선 `@`(버전)·`/`(이름) 분할 + 네임스페이스 세그먼트별 디코딩, (c) npm 스코프 규칙(`@babel/core`), (d) 쿼리파이어 소문자 키·빈값 제거·정렬·중복 거부, (e) 서브패스 `.`/`..`는 **인덱스 0에서만** 허용(트림 전 원문 기준), (f) 타입별 규칙 전체 — pypi `_`→`-`+소문자, huggingface 버전 소문자, mlflow databricks 소문자, chrome-extension(32 소문자·버전 1~4 정수), cpan(대문자 네임스페이스·`::` 금지), julia/otp/vcpkg(네임스페이스 금지)·swift/vscode-extension(네임스페이스 필수).
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe)`·wasm32 빌드되는 Rust purl 파서가 부재. 수요 5년+ 확실(모든 SBOM/SCA 도구·공급망 파이프라인). AI 불필요.
- **정직한 스코프**: purl 스펙은 컴포넌트를 UTF-8로 규정한다. packageurl-go는 원시 **바이트**를 저장하고 Go의 JSON 인코더가 무효 UTF-8을 U+FFFD로 손실 치환하지만, 이 크레이트는 percent 디코딩 후 UTF-8이 아닌 컴포넌트를 거부한다(스펙상 더 정확). 케이스 정규화는 ASCII(스펙의 모든 예시가 ASCII). 차분은 양쪽이 합의하는 UTF-8 유효 부분집합으로 한정.

### 3. Micro-PoC 실측 결과 (research/round28/purl/)
- 오라클: `probe.go`가 packageurl-go v0.1.7의 `FromString`→`ToString`을 JSON 배치로 노출. `gen.py`가 수제 엣지(스킴 케이싱·percent·타입별 정규화·쿼리파이어·서브패스·멀티바이트·슬래시 흡수·모든 커스텀 규칙) + 퍼즈 ~7000개를 생성, 유효성 + 캐노니컬 + 6개 컴포넌트를 기록 → `crates/purl/tests/corpus.rs`.
- `make verify.purl`: 파싱 유효성·캐노니컬 문자열·6개 디코딩 컴포넌트가 6989 케이스(1441 유효) 전부에서 packageurl-go와 일치, **0 불일치**.
- 강건성: 랜덤 30만 + 구조화 퍼즈 20만 = 50만 문자열, 무패닉·결정론. 유효 purl의 캐노니컬 형태는 순수 ASCII이며 `parse`의 고정점(멱등 정규화, 구조화 퍼즈 121,874 유효에서 재파싱=자기자신 확인).
- 퍼즈 발견(포팅 함정): (a) **쿼리파이어 값**의 무효-UTF8 디코딩(`%AB`) — Go는 원시 바이트 저장 후 재인코딩해 유효, 초기 필터가 ns/name/version/subpath만 검사해 누락 → `utf8_ok` 플래그로 쿼리파이어 값 포함 전 컴포넌트 검사. (b) Go `strings.ToLower`(타입별 소문자화)가 무효 바이트를 **U+FFFD로 "복구"**해 유효-UTF8 문자열을 만들지만 ASCII 전용 소문자화는 그러지 못함 → U+FFFD(`%EF%BF%BD`) 검출 필터 추가. 둘을 합쳐 범위-외 50건 제거.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: 파싱 유효성+캐노니컬+6컴포넌트가 6989 케이스 전부에서 packageurl-go v0.1.7과 일치. ✓
3. robustness: 랜덤·구조화 50만 문자열 무패닉 + 결정론 + 캐노니컬 ASCII + 멱등성. ✓
4. verify-full: go + packageurl-go 설치 시 `gen.py`로 코퍼스 재캡처(오라클 드리프트 감지).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
오라클 소스(packageurl.go 998줄) 역참조 → 컴포넌트별 차분(유효성→캐노니컬→각 컴포넌트) → 퍼즈 최소 재현 → 규칙 수정 → 6989 코퍼스 + 50만 강건성 재검. percent 인·디코딩, 우측-우선 분할, 타입별 커스텀 규칙, 쿼리파이어 정규화, 서브패스 `.`/`..`, 그리고 **UTF-8 경계(Go 바이트 vs 스펙 UTF-8)** 가 토큰을 가장 많이 먹는다. 종료: 전 코퍼스 0 불일치 + 무패닉·멱등 유지.

---

## 발굴 광맥 메모 (28차)
- 공급망 레이어(23차 imgref: 이미지 레퍼런스)의 **상위 식별자**인 purl로 복귀. 단일 캐노니컬 레퍼런스(packageurl-go) 정확 재현 = ecfg·imgref·semverreq와 동형의 생존 유형(Track D).
- "공급망 도구가 공급망 표면을 가진다"는 모순을 의존성 0으로 해소하는 각도 — SBOM/SCA 생태계가 5년+ 쓸 드롭인 코어.
- 다음 인접 광맥: SPDX license-expression 파싱(SBOM 라이선스 필드), CycloneDX/CPE ↔ purl 매핑, VERS(버전 범위 스펙) — 모두 실행 가능 레퍼런스 보유.
