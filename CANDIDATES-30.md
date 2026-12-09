# CANDIDATES-30 — Phase 0 30차 발굴 (SPDX 라이선스 만족 판정) + 구현

2026-12-09. 생존 1개: spdx `satisfies`(①, 29차 spdx 크레이트 확장). 발굴과 동시에 이 스레드에서 구현 완료(crates/spdx에 `satisfies` 추가, `make verify.spdx` 통과). 근거는 `research/round30/`.

**자율 선정** 타깃. 29차(SPDX 표현식 파싱) 위에 쌓는 **라이선스 만족 판정** — "이 의존성의 라이선스 표현식이 우리 정책(승인 라이선스 목록)을 충족하는가". 모든 라이선스 컴플라이언스 게이트가 수행하는 핵심 질의다. 29차 파서를 재사용하므로 **별도 크레이트가 아니라 crates/spdx에 추가**(별도 크레이트는 spdx에 의존해야 해서 무의존 하이진 위반). 실행 가능한 레퍼런스(npm `spdx-satisfies` v6.0.1)가 오라클이라 제3자가 `gen.py` 재실행으로 수 초 내 진위 판별 가능(Track D).

---

## ① spdx::satisfies — 무의존 SPDX 라이선스 만족 판정

### 1. 한 줄 정의 및 난제-도구 결합 구조
라이선스 표현식이 승인 라이선스 집합을 충족하는지(`satisfies(expr, &approved)`)를 npm `spdx-satisfies`와 **정확히 동일하게** 판정하는 무의존 함수. `-or-later`/`+` GPL 계열 버전 범위, 예외(WITH) 일치, AND/OR 집합 논리(표현식을 DNF로 전개 후 승인 집합과 대조)를 재현. 난제(spdx-satisfies 알고리즘 + spdx-ranges 데이터 정확 재현)가 곧 도구 가치(라이선스 정책 게이트·SCA·모노레포 린터가 쓸 드롭인 no_std/wasm 함수). 8028 케이스 **0 불일치**.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **오라클 = 표준 만족 검사**: `spdx-satisfies`는 라이선스 정책 검사의 사실상 표준(spdx-expression-parse 3.0.1 + spdx-compare 1.0.0 + spdx-ranges 2.1.1 의존). 이 트리에서 29차 크레이트가 임베드한 spdx-license-ids 3.0.24 / spdx-exceptions 2.5.0과 동일 버전으로 해석되고, parse 3.0.1과 이식한 5.0.0이 정상 표현식에서 동일 AST 산출을 확인 → 공통·안정 ID로 코퍼스 구성.
- **무의존·재사용 공백**: npm 생태계의 `spdx-satisfies`에 해당하는 **의존성 0** no_std/wasm Rust 함수가 없었다. 29차 파서 위에 바로 쌓아 라이선스 정책 게이트를 오프라인·무의존으로 제공. 수요 5년+ 확실(모든 SCA·컴플라이언스). AI 불필요.
- **핵심 재현 난제**: (a) `replace_gpl` — `X-or-later`→`X`+plus, `X-only`→`X`(plus 제거), (b) DNF 전개 — OR는 AND-그룹 연결, AND는 데카르트곱, (c) 호환성 규칙 — 예외 일치 후 (first.plus, second.plus) 4-케이스로 분기, (d) 범위 비교 — spdx-ranges의 원소 인덱스로 gt/eq(동치 부분배열은 같은 랭크, 예: AGPL-3.0==AGPL-3.0-only), (e) 승인 라이선스가 AND/OR이면 throw.
- **정직한 스코프**: spdx-satisfies와 그 spdx-ranges 테이블을 정확히 일치. 만족 판정만 하고 두 표현식의 합·교 계산은 범위 외.

### 3. Micro-PoC 실측 결과 (research/round30/spdxsat/)
- 오라클: `probe.js`가 spdx-satisfies v6.0.1을 JSON 배치로 노출(throw→valid:false). `gen.py`가 spdx-ranges를 `crates/spdx/src/ranges.rs`로 임베드(36 범위), 수제(README 예시·GPL 범위·예외·throw) + 퍼즈 (expr, 승인목록) 케이스를 만들어 결과를 기록 → `crates/spdx/tests/satisfies_corpus.rs`.
- `make verify.spdx`(satisfies 부분): 8028 케이스(8023 유효, 923 만족)가 spdx-satisfies와 일치, **0 불일치**.
- 확인된 의미: GPL-3.0⊨[GPL-2.0-or-later] 참 / GPL-2.0⊨[GPL-3.0-or-later] 거짓; AGPL-3.0⊨[AGPL-3.0-only] 참(동일 랭크); `GPL-2.0 WITH …`는 [GPL-2.0]에 불충족(예외 불일치); 승인 라이선스가 AND/OR이면 throw.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓ (29차와 동일 크레이트)
2. oracle: 파싱(29차 11471) + **satisfies(8028)** 모두 오라클과 0 불일치. ✓
3. robustness: 29차 전 ID + 40만 퍼즈 무패닉 유지. ✓
4. verify-full: node + spdx-* 설치 시 `gen.py`로 코퍼스·ID·범위 테이블 재캡처.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
오라클 소스(satisfies/compare/ranges) 역참조 → 결과 차분 → 퍼즈 최소 재현 → 규칙 수정 → 8028 코퍼스 재검. replace_gpl 접미 규칙, DNF 전개, 4-케이스 호환성, spdx-ranges 인덱스 비교가 토큰을 가장 많이 먹는다. 종료: 전 코퍼스 0 불일치 유지.

---

## 발굴 광맥 메모 (30차)
- 라이선스 레이어를 파싱(29차)→**만족 판정**(30차)으로 심화. 단일 캐노니컬 레퍼런스(npm 자체 도구) 정확 재현 + 기존 크레이트 확장 = 비용 최소·가치 최대.
- 한 크레이트(spdx)가 파서·검증기·정책 게이트를 모두 제공 → npm의 spdx-expression-parse+spdx-satisfies 조합을 의존성 0 Rust로 대체.
- 다음 인접 광맥: CPE(cpe:2.3) 파싱·URI↔formatted-string 바인딩(NVD 취약점 매칭), VERS 버전 범위 스펙, CycloneDX↔SPDX 식별자 매핑 — 모두 실행 가능 레퍼런스 보유.
