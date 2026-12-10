# CANDIDATES-10 — Phase 0 10차 발굴 (IDNA / UTS-46 도메인 혼동)

2026-12-09. 생존 1개: idnaguard(①). 근거는 `research/round10/`.

---

## ① idnaguard — UTS-46(브라우저) 일치 무의존 IDNA 처리기 + 다표준 불일치 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
도메인 문자열을 **UTS-46(= 현재 브라우저가 쓰는 IDNA 처리)와 똑같이** toASCII/toUnicode 하는 무의존 Rust 처리기(매핑 테이블 내장). 그 위에 "이 도메인이 IDNA2003/IDNA2008/UTS-46에서 다르게 해석된다"를 잡는 다표준 불일치 탐지기를 올린다. 난제(UTS-46 동치)가 곧 도구 가치(호모글리프·허용목록 우회 차단).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **백엔드가 브라우저와 다른 도메인으로 정규화한다.** 공식 IdnaTestV2.txt(UTS #46 v19) 비전환 toASCII 기준 6396개에서 Python 내장 코덱(`.encode('idna')`, IDNA2003)이 **2812건 발산, 그중 1619건은 오류 없이 다른 ASCII 도메인**을 낸다:
  - `faß.de` → 브라우저 `xn--fa-hia.de`, Python `fass.de`(ß→ss). `FAẞ.de`도 서로 다름.
  - `βόλος.com`(그리스어 final sigma) → 브라우저 `xn--nxasmm1c.com`, Python `xn--nxasmq6b.com`.
  - `a‌b`(ZWNJ)·`a‍b`(ZWJ) → 브라우저 `xn--ab-j1t`/`xn--ab-m1t`, Python `ab`(제로폭 제거로 붕괴).
- Python `idna` 라이브러리(IDNA2008)는 반대로 **5478건 발산, 전부 UTS-46이 수용하는 이름을 거부**(더 엄격). 즉 두 Python 경로 모두 브라우저와 불일치 — 내장 코덱은 조용히 틀린 도메인, idna 라이브러리는 유효 도메인 거부.
- **영향**: 도메인을 Python 내장 코덱으로 정규화·검증하는 백엔드(매우 흔함)는 브라우저가 실제로 가는 등록 가능 도메인과 다른 값을 얻어, `fass.de` 허용목록을 `faß.de`로 우회하고 ZWNJ/ZWJ/시그마 호모글리프가 다르게 붕괴한다.
- 6일 루프 적합: UTS-46은 정밀 알고리즘 + 매핑 테이블, IdnaTestV2.txt가 공식 오라클. 수요 5년+ 확실(도메인 검증·피싱·허용목록). AI 불필요.
- **정직한 novelty 스코프**: Rust servo `idna` 크레이트는 이미 UTS-46 적합. 따라서 차별점은 (a) 무의존/no_std + 내장 테이블, (b) IDNA2003/2008/UTS-46 **불일치 탐지기**(기존 도구 없음), (c) 백엔드-브라우저 패리티 프레이밍이지 새 파서가 아니다. urlguard/ipresolve 보안 스위트의 호스트 정규화 엔진으로도 쓰인다.

### 3. Micro-PoC 실측 결과 (research/round10/idna/LOG.txt)
- 오라클: IdnaTestV2.txt 6396개. Python 내장 코덱 발산 2812(위험 1619), idna 라이브러리 발산 5478(전부 거부 방향).
- 병목: 매핑(대소문자·호환분해), ß/ς 전환 규칙, ZWNJ/ZWJ 문맥 규칙(virama), Bidi/라벨 검증, 퍼니코드.

- **정정 (구현 후 재측정, `crates/idnaguard/FINDINGS.md` §1)**: 위 PoC 수치는 IdnaTestV2의 toAsciiN 출력을 상태 열 없이 읽어, UTS-46이 *오류*로 끝나는 행의 출력까지 "브라우저 결과"로 셌다. 실제 수치(18.0.0, 고유 소스 6394개, 단독 서러게이트 2개 제외):
  - 현행 URL Standard 도메인 파서(ASCII는 소문자화 통과) 기준: 수용 2890. Python 내장 코덱과 **조용히 다른 도메인 145건**, 브라우저 수용·Python 거부 262, 브라우저 거부·Python 수용 2462.
  - 순수 UTS-46(URL 플래그) 기준: 수용 846, 조용히 다른 도메인 170(추가 25건은 `?` 등 금지 문자라 URL Standard가 거부).
  - Python `idna` 라이브러리: 조용히 다른 도메인 0, 브라우저 수용·idna 거부 2453, 반대 21(Bidi 규칙 범위 차이, 예 `0à.א`).
  - ZWNJ/ZWJ 예시 `a‌b`·`a‍b`는 브라우저도 거부한다(`[C1]`/`[C2]`). 실제 사례는 virama 뒤 ZWNJ/ZWJ: `a्‌b` → 브라우저 `xn--ab-fsf604u`, Python `xn--ab-fsf`.
  - 파일 버전은 v19가 아니라 18.0.0이다.
  - 결론(내장 코덱은 조용히 다른 도메인, idna 라이브러리는 유효 이름 거부)은 유지되며 규모만 작아졌다.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p idnaguard` 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드(매핑 테이블 내장).
2. UTS-46 적합성: 체크인한 IdnaTestV2 파생 코퍼스에서 toASCII(비전환)/toUnicode 결과가 Unicode 라벨과 100% 일치(실패는 실패로).
3. 불일치 탐지: IDNA2003/2008/UTS-46 결과가 다른 도메인(faß.de 등)을 전수 플래그.
4. 퍼니코드 왕복: toASCII→toUnicode 고정점.
5. verify-full: 전 Unicode 매핑 테이블 전수 + Bidi/virama 경계.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
처리 단계(매핑, 정규화, 라벨 검증, 퍼니코드)별로 IdnaTestV2 차분 → 최소 재현 축소 → 규칙/테이블 수정 → 전 코퍼스 재검. ß/ς 전환과 ZWNJ/ZWJ virama 문맥 규칙이 토큰을 가장 많이 먹는다. 종료: IdnaTestV2 0 불일치 + 호모글리프 불일치 도메인 전수 탐지.

---

## 보안 스위트(누적)
urlguard(브라우저 URL)·ipresolve(connect() IP)·mimeguard(Content-Type)·dataurlguard(data: URL)·idnaguard(IDNA/도메인)는 "레이어마다 파서가 같은 입력을 다르게 본다"를 겨냥한 무의존 보안 패리티 툴킷을 이룬다.

## 11라운드 씨앗
- 멀티파트 form-data 경계 파싱 차분 — 요청 스머글링.
- 쿠키 파싱(RFC 6265bis, `__Host-`/`__Secure-`).
- `.editorconfig` 글롭 매칭 차분(C 레퍼런스 코어 오라클).
- Punycode(RFC 3492) 단독 벡터 적합성.
