# CANDIDATES-9 — Phase 0 9차 발굴 (connect() 레이어 IP 파싱)

2026-12-09. 생존 1개: ipresolve(①). HTTP Structured Fields는 탈락(이미 해결). 근거는 `research/round9/`.

> 구현: `crates/ipresolve` (glibc 2.39·musl 64/32비트 모델, 실제 libc 차분 0 불일치, `make verify.ipresolve`). 기록은 `research/ipresolve/LOG.md`.

---

## ① ipresolve — OS connect()와 일치하는 무의존 IP/호스트 정규화기

### 1. 한 줄 정의 및 난제-도구 결합 구조
IP/호스트 문자열을 **OS `connect()`(glibc `inet_aton`/`getaddrinfo`)가 실제로 다이얼하는 것과 똑같이** 정규화하는 무의존 Rust 라이브러리. SSRF 필터가 "실제로 접속될 주소"를 기준으로 차단하게 해준다. 난제(glibc 레거시 IPv4 파싱 동치)가 곧 도구 가치(필터 우회 차단)다.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **언어 stdlib가 거부하는 것을 OS는 다이얼한다.** glibc `inet_aton`이 구체 IPv4로 해석하는 20개 문자열을 Python `ipaddress`·Go `net.ParseIP`/`netip`이 **전부 무효로 거부**:
  - 로컬호스트: `0177.0.0.1`(8진), `0x7f000001`(16진), `2130706433`(10진), `127.1`(단축), `017700000001`, `00000000000000000177.0.0.1`.
  - 공인/사설: `010.010.010.010`→8.8.8.8, `0300.0250.0.1`→192.168.0.1.
- **전형적 SSRF 우회**(CVE-2021-29921 일반화): 필터가 "호스트를 IP로 파싱 → 유효하고 사설이면 차단, 아니면 호스트명으로 보고 허용"을 하면, Python/Go가 "유효 IP 아님"이라 하는 `0177.0.0.1`을 **허용**하고, OS `connect()`는 127.0.0.1로 다이얼한다. stdlib가 레거시 폼을 거부하는(파서로선 안전한) 바로 그 설계가 필터 틈을 연다.
- **glibc 내부 불일치도 포착**: `127.0.0.1 `(끝 공백)·`127.0.0.1\n`은 `inet_aton`이 수용(127.0.0.1), `getaddrinfo`는 거부. 레거시 API 경로 차이.
- 6일 루프 적합: inet_aton 문법은 작고 완전 명세(8진/16진/10진, 1~4 파트), getaddrinfo numeric은 POSIX. 거의 전수. 수요 5년+ 확실(URL 가져오는 모든 백엔드). AI 불필요.
- **6차 urlguard와의 구분**: urlguard는 브라우저 URL 호스트 추출 레이어, ipresolve는 그 아래 소켓/리졸버 레이어(실제 다이얼). 둘을 함께 쓰면 "브라우저가 뽑은 호스트"를 "OS가 다이얼할 주소"로 환산해 끝까지 검증한다.

### 3. Micro-PoC 실측 결과 (research/round9/ip/LOG.txt)
- 오라클: glibc inet_aton + getaddrinfo(C). 37개 중 glibc 해석·stdlib 거부 20건.
- 병목: 8진(leading zero)·16진(0x)·단축(a.b, a.b.c)·dword(단일 정수) 파싱, 파트별 오버플로, 공백 처리.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p ipresolve` 1줄, no_std, `forbid(unsafe_code)`, wasm32 빌드.
2. connect() 패리티: 체크인한 코퍼스 + 퍼즈에서 ipresolve 정규화 결과가 glibc inet_aton 라벨과 100% 일치(거부는 거부로).
3. getaddrinfo 모드: numeric-host 규칙(공백 거부 등)을 별도 모드로 제공, getaddrinfo 라벨과 일치.
4. 전수 dword: 0..=0xffffffff 단일정수 및 8진/16진 표기를 canonical dotted와 일치.
5. verify-full: 1~4 파트 혼합·오버플로 경계 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
파싱 축(파트 분해, 진법 판정, 파트 폭 분배, 오버플로)별로 glibc 차분 → 최소 재현 축소 → 규칙 수정 → 전 코퍼스 재검. 8진/16진 판정과 단축 폼 폭 분배가 토큰을 가장 많이 먹는다. 종료: 코퍼스 0 불일치 + 우회 문자열(0177.0.0.1 등)을 ipresolve가 전부 127.0.0.1로 환산.

---

## 탈락 — HTTP Structured Field Values (RFC 8941/9651)
공식 httpwg 스위트 775개에서 python http_sfv 766/775 적합(9건은 8941↔9651 버전 드리프트·빈 구조 하네스 뉘앙스). rust `sfv`·go/js `httpsfv` 등 성숙한 적합 파서가 각 생태계에 이미 존재. 난제 축이 없어 탈락. 근거: `research/round9/rejected/sfv/LOG.txt`.

## 보안 스위트(누적)
urlguard(브라우저 URL)·mimeguard(Content-Type)·dataurlguard(data: URL)·ipresolve(connect() IP)는 "서로 다른 레이어의 파서가 같은 입력을 다르게 본다"를 겨냥한 무의존 보안 패리티 툴킷을 이룬다.

## 10라운드 씨앗
- 멀티파트 form-data 경계 파싱 차분(백엔드 프레임워크) — 요청 스머글링.
- 쿠키 파싱(RFC 6265bis, `__Host-`/`__Secure-`).
- `.editorconfig` 공식 스위트 적합성.
- Punycode/IDNA(UTS-46) 처리 차분 — 호모글리프 도메인 우회.
