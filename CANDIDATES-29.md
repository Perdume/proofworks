# CANDIDATES-29 — Phase 0 29차 발굴 (SPDX 라이선스 표현식 파싱) + 구현

2026-12-09. 생존 1개: spdx(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/spdx, `make verify.spdx` 통과). 근거는 `research/round29/`.

**자율 선정** 타깃. 28차(purl)로 복귀한 공급망/라이선스 컴플라이언스 레이어의 핵심 필드인 **SPDX 라이선스 표현식**으로 이동. 라이선스 표현식은 모든 패키지 매니페스트(npm/Cargo/Composer/Gem)의 `license` 필드이자 모든 SBOM(CycloneDX·SPDX)의 라이선스 필드다. 컴플라이언스 게이트가 수용한 표현식을 다음 도구가 거부하거나, 두 도구가 `A OR B AND C`를 서로 다른 트리로 파싱하면 라이선스 정책이 조용히 어긋난다. 실행 가능한 레퍼런스(npm `spdx-expression-parse` v5.0.0, **npm이 package.json 검증에 직접 사용**)가 오라클이라 제3자가 `gen.py` 재실행으로 수 초 내 진위 판별 가능(Track B/D).

---

## ① spdx — 무의존 SPDX 라이선스 표현식 파서/검증기

### 1. 한 줄 정의 및 난제-도구 결합 구조
SPDX 라이선스 표현식을 토큰화·파싱해 AST로 만들고 유효성을 판정하는 무의존 코어. 스캐너(연산자 우선 매칭·비앵커 idstring 정규식 재현·`+` 공백 규칙·케이스 규칙)와 연산자 우선순위 문법(`AND` > `OR`, 우결합, 괄호는 구조만)을 **npm `spdx-expression-parse` v5.0.0과 바이트 단위로 동일하게** 재현. 난제(npm 자체 검증기의 정확 재현 + 라이선스/예외 ID 집합 임베드)가 곧 도구 가치(스캐너·WASM 정책 샌드박스·오프라인 컴플라이언스 게이트가 쓸 드롭인 no_std/wasm 라이브러리). 11471 케이스 **0 불일치**.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = npm 자체 검증기**: `spdx-expression-parse`는 npm이 `package.json`의 `license` 필드 검증에 쓰는 바로 그 구현(spdx-license-ids 3.0.24 + spdx-exceptions 2.5.0). `npm install`로 재실행 가능 → 제3자가 `gen.py`로 재검증하고 ID 테이블도 고정.
- **기존 Rust `spdx` 크레이트와의 차이**: cargo-deny가 쓰는 crates.io `spdx`는 `smallvec`에 의존한다. ID 테이블(734+66)을 임베드한 **의존성 0** no_std/wasm 검증기가 없었다. 공급망 도구가 공급망 표면을 가지는 모순을 제거.
- **핵심 재현 난제**: (a) 연산자 `AND`/`OR`/`WITH`는 대소문자 무시 **접두** 매칭, 라이선스 ID는 대소문자 민감 멤버십, (b) idstring 정규식이 비앵커라 남은 소스 어디서든 첫 id-문자 런을 찾아 **그 길이만큼** 커서를 전진(스캐너 함정) 그대로 재현, (c) `+`는 라이선스에만·바로 앞이 공백이면 거부, (d) `WITH`는 예외 ID만 결합, (e) `AND`가 `OR`보다 강하게 묶이고 우결합·괄호는 노드 없음, (f) `LicenseRef-`/`DocumentRef-…:LicenseRef-` 참조(대소문자 민감 접두).
- **무의존 공백**: no_std·외부 의존 0·`forbid(unsafe)`·wasm32 빌드되는 Rust SPDX 표현식 검증기가 부재(ID 테이블 포함). 수요 5년+ 확실(모든 SBOM/SCA·패키지 매니페스트 린터). AI 불필요.
- **정직한 스코프**: npm 오라클과 그 ID 테이블을 정확히 일치. 파싱·검증만 하고, 라이선스 **호환성** 판정이나 두 표현식의 합·교는 범위 외(차기 레이어).

### 3. Micro-PoC 실측 결과 (research/round29/spdx/)
- 오라클: `probe.js`가 spdx-expression-parse v5.0.0의 파서를 JSON 배치로 노출(AST를 캐노니컬 S-식으로 직렬화). `gen.py`가 수제 엣지(케이스·`+`/공백·우선순위·괄호·WITH·LicenseRef/DocumentRef·스캐너 정크) + 퍼즈 + 문법 생성 표현식을 만들어 유효성 + AST를 기록 → `crates/spdx/tests/corpus.rs`. 동시에 ID 집합을 `crates/spdx/src/data.rs`로 임베드.
- `make verify.spdx`: 파싱 유효성 + 캐노니컬 AST가 11471 케이스(3785 유효) 전부에서 spdx-expression-parse와 일치, **0 불일치**.
- 강건성: 734개 라이선스 ID + 66개 예외 ID가 모두 올바르게 동작(ID 단독 유효·예외는 WITH 뒤에서만 유효). 랜덤 40만 문자열 무패닉·결정론(6745 유효).
- 확인된 상호운용 함정: `mit` 거부/`MIT or Apache-2.0` 수용(ID 민감·연산자 무시), `GPL-2.0 +` 거부/`GPL-2.0+` 수용, `LicenseRef-x+` 거부, `NOASSERTION`/`NONE`은 표현식-파서 입력으로 무효.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: 파싱 유효성 + 캐노니컬 AST가 11471 케이스 전부에서 spdx-expression-parse v5.0.0과 일치. ✓
3. robustness: 전 734+66 ID 정상 동작 + 랜덤 40만 무패닉·결정론. ✓
4. verify-full: node + spdx-expression-parse 설치 시 `gen.py`로 코퍼스·ID 테이블 재캡처(오라클/ID 드리프트 감지).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
오라클 소스(scan.js/parse.js) 역참조 → 유효성→AST 차분 → 퍼즈 최소 재현 → 규칙 수정 → 11471 코퍼스 + 전 ID + 40만 강건성 재검. 비앵커 idstring 전진, 연산자 우선 매칭, `+`/공백 규칙, WITH/참조 파싱, 우선순위·우결합이 토큰을 가장 많이 먹는다. 종료: 전 코퍼스 0 불일치 + 무패닉 유지.

---

## 발굴 광맥 메모 (29차)
- 공급망 레이어(28차 purl: 패키지 식별자)에서 **라이선스 컴플라이언스**(SPDX 표현식)로 인접 확장. 단일 캐노니컬 레퍼런스(npm 자체 검증기) 정확 재현 = ecfg·imgref·semverreq·purl과 동형(Track D).
- "공급망 도구가 공급망 표면을 가진다"는 모순을 ID 테이블 임베드 + 의존성 0으로 해소.
- 다음 인접 광맥: 라이선스 표현식 **호환성/정규화**(합·교·포함), CPE(cpe:2.3) 파싱·바인딩, VEX/CSAF 상태, CycloneDX↔SPDX 식별자 매핑 — 모두 실행 가능 레퍼런스 보유.
