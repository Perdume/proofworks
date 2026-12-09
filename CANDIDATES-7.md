# CANDIDATES-7 — Phase 0 7차 발굴 (Content-Type / MIME 파서 혼동)

2026-12-09. 생존 1개: mimeguard(①). 근거는 `research/round7/`.

---

## ① mimeguard — WHATWG 일치 무의존 Content-Type 파서 + charset 혼동 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
WHATWG mimesniff "parse a MIME type"(= 브라우저가 타입·charset을 정하는 그 알고리즘)와 **파싱이 일치**하는 무의존 Rust Content-Type 파서·charset 추출기. 그 위에 "이 Content-Type을 백엔드 파서(Go mime·Python email)와 브라우저가 다르게 본다"를 잡는 탐지기를 올린다. 난제(mimesniff 동치)가 곧 도구 가치(업로드·새니타이저·프록시가 브라우저와 같은 타입/charset을 검증).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **charset 혼동**(브라우저는 charset으로 디코딩 → XSS/인코딩 스머글링). WHATWG가 확정 charset을 뽑는 입력에서 Go `mime.ParseMediaType`이 **charset을 None으로 흘리는** 경우 24건:
  - `text/html;test;charset=gbk` → WHATWG `gbk`, Go `None`(값 없는 `test`에서 깨짐).
  - `text/html;charset=gbk;charset=windows-1255` → WHATWG 첫값 `gbk`, Go `None`(중복 파라미터 에러).
  - `text/html;x=(;charset=gbk`, `text/html;test=;charset=gbk` 등. Go 기반 미들웨어가 charset을 못 봐서 브라우저가 쓰는 디코더(UTF-7·멀티바이트 XSS)를 놓친다.
- **accept/reject 혼동**: Go는 WHATWG가 거부하는 10건을 수용 — `bogus`(슬래시 없음!), `{/}`, `}/x`, VT/FF로 감싼 타입(`\x0bx/x`). Python은 **fail-open**: 거부해야 할 376건에 `text/plain`을 반환해 "이 Content-Type은 무효"를 영영 못 본다.
- essence(type/subtype)는 셋 다 파싱될 땐 일치하므로, 가치는 charset + accept/reject 축에 있다(정직하게 명시).
- 6일 루프 적합: mimesniff parse는 작고 정밀한 알고리즘, WPT `mime-types.json`이 공식 오라클. 수요 5년+ 확실(모든 웹서버·프록시·새니타이저). AI 불필요. 6차 urlguard의 자매격("브라우저 vs 백엔드 파서" 혼동, 다른 헤더).

### 3. Micro-PoC 실측 결과 (research/round7/mime/LOG.txt)
- 오라클: WPT 958 케이스(582 성공/376 실패).
- Go: accepts-WHATWG-rejects 10, rejects-WHATWG-accepts 379, charset-diff 24.
- Python: accepts-WHATWG-rejects 376(fail-open), charset-diff 11.
- 병목: 파라미터 파싱(따옴표·중복·값없는 토큰·`(`), HTTP 공백 vs 기타 제어문자 트리밍, charset 추출 규칙.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p mimeguard` 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드.
2. WHATWG 적합성: 체크인한 WPT 코퍼스에서 mimeguard의 essence/파라미터/charset 직렬화가 WHATWG `output`과 100% 일치(실패는 실패로).
3. 혼동 탐지: Go/Python과 charset·accept/reject가 다른 입력을 전수 플래그.
4. 파라미터 전수: 따옴표·이스케이프·중복·값없는 토큰·공백 변형 퍼즈 무불일치.
5. verify-full: generated-mime-types 전수 + 제어문자 경계.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
파싱 단계(타입/서브타입, 파라미터 루프, charset 추출)별로 WPT+퍼즈 차분 → 최소 재현 축소 → 규칙 수정 → 전 코퍼스 + 혼동 페이로드 재검. 파라미터 따옴표/중복 처리와 charset 추출이 토큰을 가장 많이 먹는다. 종료: WPT 0 불일치 + charset 혼동 입력을 mimeguard가 전부 탐지.

**구현 현황 (2026-12-09)**: `crates/mimeguard`로 구현, 게이트 1~5 모두 통과(`make verify.mimeguard` 27초, `verify-full` 통과).
- WHATWG 적합성: WPT 958/958(문자열·바이트), Fetch content-types 20/20, Encoding 라벨 228/228.
- Go·Python 모델이 실제 런타임 기록 10,309건과 일치(Go 10,309/10,309, Python 10,169/10,169, 나머지 140건은 ASCII를 바꾸는 32개 코덱이라 '미모델'로 플래그). 실제 런타임 출력 기준 불일치를 `analyze`가 전건 그대로 보고(G1). WPT 입력 956건 중 Go 397건, Python 390건이 브라우저와 다르게 읽는다.
- 엄격 문법 `strict`: 기록된 엄격 값 268건 전부 실제 Go·Python·Node가 동일하게 읽고, 불일치 값 9,207건 전부 거부. 열거한 엄격 값 885,552건에서 모델 일치.
- 퍼즈: 스펙 직역 참조 구현과 길이≤6 전수 1,948,717건 + 무작위 60만 건 무불일치(verify-full은 21,435,888건).
- 발견한 실제 결함: Node 22 `util.MIMEType`가 따옴표 값 뒤 텍스트를 새 파라미터로 읽음(95건, WPT에 해당 케이스 0건), CPython `get_content_charset()`가 ASCII 헤더 `charset*=a%00b''x`에 `ValueError`(3.13·3.14·main 동일). 상세는 `research/mimeguard/README.md`.

---

## 8라운드 씨앗
- 멀티파트 form-data 경계 파싱 차분(백엔드 프레임워크) — 요청 스머글링.
- 쿠키 파싱(RFC 6265bis, `__Host-`/`__Secure-` 접두사) 브라우저 vs 백엔드.
- `.editorconfig` 공식 editorconfig-core-test 스위트 적합성.
- data: URL / base64 파싱 차분.
