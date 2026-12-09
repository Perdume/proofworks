# CANDIDATES-6 — Phase 0 6차 발굴 (URL 파서 혼동 / SSRF)

2026-12-09. 생존 1개: urlguard(①). JSON Patch는 탈락(이미 해결). 근거는 `research/round6/`.

---

## ① urlguard — WHATWG 일치 무의존 URL 호스트 추출기 + 파서 불일치(SSRF) 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
WHATWG URL 표준(= 브라우저와 `fetch`/undici가 실제로 접속하는 그 파싱)과 **호스트 추출이 일치**하는 무의존 Rust URL 파서. 그 위에 "이 URL의 호스트를 백엔드 파서(Go net/url·Python urllib)와 WHATWG가 다르게 본다"를 잡아내는 불일치 탐지기를 올린다. 난제(WHATWG 상태기계 동치)가 곧 도구 가치(SSRF 허용목록 우회 차단)다.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **같은 URL에서 백엔드 파서와 브라우저가 다른 호스트로 간다.** SSRF 필터는 보통 Go net/url이나 Python urllib로 호스트를 뽑아 검사하는데, 실제 요청을 보내는 클라이언트(브라우저/fetch/undici=WHATWG)는 다른 호스트로 접속한다. WPT 성공 케이스 277건에서 Go 126 / Python 77이 WHATWG와 호스트 불일치, 그중 **양쪽 다 비어있지 않고 서로 다른 호스트**가 Go 50 / Py 59.
- 구체적 우회(양방향):
  - `http://evil.com\@127.0.0.1/` → WHATWG `evil.com`, **Python `127.0.0.1`**. 필터는 내부 IP로 보고 막지만 브라우저는 evil.com로 감(차단 우회).
  - `http://127.0.0.1:80\@evil.com/` → WHATWG `127.0.0.1`, **Python `evil.com`**. 필터는 evil.com(허용)로 보지만 브라우저는 내부 127.0.0.1로 감(내부 침투).
  - `http://2130706433/`(10진), `http://0x7f.0.0.1/`(16진), `http://０Ｘｃ０．０２５０．０１`(전각), `http://①②⑦.⓪.⓪.⓪/`(원문자) → WHATWG는 전부 127.0.0.1/192.168.0.1로 정규화, Go/Python은 **원문 그대로** 두어 필터가 로컬호스트로 인식 못 함.
  - `http://localhost%E3%80%82evil.com/` → WHATWG `localhost.evil.com`(。를 .로), Go `localhost。evil.com`, Python `localhost%E3%80%82evil.com` — **세 파서가 세 호스트**.
  - IDNA: `http://你好你好` → WHATWG `xn--6qqa088eba`, Go/Python 원문 유니코드. 전각·호모글리프 호스트도 WHATWG만 접음.
- 6일 루프 적합: WHATWG URL은 정밀한 상태기계이고 WPT `urltestdata.json`이 공식 오라클. 수요 5년+ 확실(SSRF는 상시 top-10 취약점; 사용자 URL을 가져오는 모든 백엔드가 필요). AI 불필요.
- **2차 ssrfguard 탈락과의 구분**: 그건 호스트 *분류*(사설 IP인가?) 문제로, 결함이 이미 `ip`/`private-ip`에 CVE로 있었다. 이번은 *파서 호스트 추출 불일치*(두 파서가 같은 문자열에서 다른 호스트를 보나?) 문제로 서로 다르고 미해결이다.

### 3. Micro-PoC 실측 결과 (research/round6/url/LOG.txt)
- 오라클: WPT urltestdata.json 1119개 + Node 내장 URL(WHATWG). node vs WPT hostname 7/277(전부 IDNA 표기 접힘 nit).
- Go net/url 126/277, Python urllib 77/277 호스트 불일치. 확정 우회 페이로드 20개 표.
- 병목: authority 파싱(백슬래시·탭·개행 제거, `@` 다중), IP 정규화(10진·16진·8진·전각·원문자), IDNA(ToASCII), 퍼센트 디코딩 후 호스트.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p urlguard` 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드. (IDNA 테이블은 크레이트에 내장, 외부 의존 0.)
2. WHATWG 적합성: 체크인한 WPT 파생 코퍼스에서 urlguard의 호스트/프로토콜/포트/경로가 WHATWG 라벨과 100% 일치(실패 케이스는 실패로).
3. 불일치 탐지: `conf` 페이로드 + 퍼즈에서 urlguard가 "Go/Python과 호스트 다름"을 전수 플래그.
4. IP 정규화 전수: 10진/16진/8진/전각/원문자 IPv4, IPv6 압축을 WHATWG canonical과 일치.
5. verify-full: IDNA ToASCII 라운드 + 퍼센트 디코딩 경계 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
상태기계 단계(scheme, authority, host, port, path)별로 (a) WPT+퍼즈 차분 → (b) 최소 재현 축소 → (c) 규칙 수정 → (d) 전 코퍼스 + SSRF 페이로드 재검. host 파싱(IP 정규화·IDNA)이 토큰을 가장 많이 먹는다. 종료: WPT 코퍼스 0 불일치 + 20개 우회 페이로드를 urlguard가 전부 탐지.

---

## 탈락 — JSON Patch/Pointer (RFC 6902/6901)
json-patch-tests 108개에서 python jsonpatch는 108/108 적합. go evanphx/json-patch v5는 6건 발산(리딩제로 배열 인덱스·`test` value 누락 수용, 빈 문자열 포인터 거부)으로 K8s/Argo가 쓰는 라이브러리의 실제 틈이지만 **문제 자체는 이미 해결**(모든 생태계에 적합 구현 존재). 난제 축이 약해 탈락, 예비로만 문서화(무의존 Rust 108/108 엔진은 하드닝 드롭인으로 재검 여지). 근거: `research/round6/rejected/jsonpatch/LOG.txt`.

## 7라운드 씨앗
- Content-Type / MIME 스니핑(WHATWG mimesniff vs 서버 파서) — XSS/업로드 우회 축.
- 멀티파트 form-data 경계 파싱 차분(백엔드 프레임워크 간) — 요청 스머글링.
- `.editorconfig` 공식 스위트 적합성.
- 쿠키 파싱(RFC 6265bis) 차분 — 세션 고정/주입.
