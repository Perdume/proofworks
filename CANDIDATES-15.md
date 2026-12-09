# CANDIDATES-15 — Phase 0 15차 발굴 (멀티파트 form-data 경계 RFC 7578)

2026-12-09. 생존 1개: multiguard(①). 근거는 `research/round15/`.

14차 씨앗으로 남긴 "멀티파트 form-data 경계 — 요청 스머글링(오라클 설계 필요)"를 실측 오라클로 해소했다. Go `net/http mime/multipart`와 `python-multipart 0.0.34`를 16개 조작 케이스로 차분해 **보안 직결 불일치 3종 + 프레이밍 desync 3종**을 확보.

---

## ① multiguard — RFC 7578 멀티파트/form-data 무의존 파서 + 경계 desync·파일명 traversal 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
`multipart/form-data`(RFC 7578/2046) 경계·파트 헤더·`Content-Disposition`를 **스펙 그대로** 파싱하고, 같은 바이트열을 프런트(WAF·Go 프록시)와 백엔드(Python 앱)가 **다르게 쪼개는 지점**을 잡는 무의존 Rust 파서 + 탐지기. 난제(멀티파트 프레이밍의 비모호 재구성과 파서 간 동치/불일치 판정)가 곧 도구 가치(업로드 필터 우회·필드 스머글링·요청 desync 차단).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **파일명 path-traversal 필터 우회** (`filename_path`): 같은 `filename="../../etc/passwd"`를 Go는 `filepath.Base`로 **`passwd`만 남기고**, Python은 **전체 경로 유지**. Go 기반 검증기/WAF가 "안전한 basename"으로 통과시킨 요청을 Python 앱이 traversal 경로로 저장 → 고전적 업로드 우회가 **파서 차이만으로** 성립.
- **중복 `Content-Disposition` 필드 스머글링** (`dup_cd_header`): 파트에 CD 헤더 2개(`name="f"`, `name="g"`)를 넣으면 Go는 **첫 번째(f)**, Python은 **마지막(g)** 에 바인딩. 검증기가 한 필드명을, 앱이 다른 필드명을 보는 스머글링.
- **프레이밍 desync** (Go 수용 / Python 거부):
  - `lf_only` — 경계 줄끝이 bare-LF: Go **수용**, Python `MultipartParseError`.
  - `preamble` — 첫 경계 앞 RFC 2046 preamble: Go **수용**, Python 거부.
  - `trailing_ws_boundary` — 경계 뒤 trailing whitespace: Go **수용**, Python 거부.
  - `cd_with_crlf_fold` — obs-fold 헤더 연속행: Go **수용**, Python 거부.
  → 관대한 프런트가 통과시킨 바이트를 엄격한 백엔드가 거부(또는 역방향). 멀티파트를 거치는 2-tier 스택에서 요청 desync/필터 bypass 표면.
- 6일 루프 적합: 두 레퍼런스 파서가 정밀 오라클(초 단위 재현). 수요 5년+ 확실(모든 파일 업로드 엔드포인트·게이트웨이). AI 불필요.
- **정직한 스코프**: Rust `multer`/`multipart` 크레이트 존재. 차별점은 **파서-간 불일치 탐지기 + 파일명 traversal/필드 스머글링/프레이밍 desync 플래그 + no_std(+alloc)** 이지 새 업로드 런타임이 아니다. 단순 파서가 아니라 "레이어마다 멀티파트를 다르게 본다"를 겨냥.

### 3. Micro-PoC 실측 결과 (research/round15/multipart/LOG.txt)
- 레퍼런스: Go `net/http mime/multipart`, `python-multipart 0.0.34`. 16/16 케이스 양측 파싱 완료.
- 의미 불일치 6종 확정(위 2절). cosmetic(`filename:""` vs `null`)은 제외.
- 병목: 경계 매칭(CRLF/LF/trailing-ws), preamble/epilogue 스킵, 파트 헤더 파싱(obs-fold·중복 CD), `Content-Disposition` 파라미터 추출·파일명 정규화 정책.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p multiguard` 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드.
2. RFC 7578 적합성: 체크인 코퍼스에서 well-formed 멀티파트의 파트 분해·이름/파일명 추출이 스펙과 100% 일치.
3. desync 탐지: Go/Python이 다르게 보는 입력(lf_only·preamble·trailing_ws·obs-fold·중복 CD)을 전수 플래그.
4. traversal 탐지: `filename`에 경로 구분자/`..`가 있으면 전수 플래그(+ basename 정규화 API 제공).
5. verify-full: 경계 길이 경계값·nested multipart·큰 파트·제어문자 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
경계 스캐너(CRLF vs LF vs trailing-ws) → preamble/epilogue 처리 → 파트 헤더 파서(obs-fold·중복 CD 정책) → CD 파라미터/파일명 추출 단계별로 스펙 차분 → 최소 재현 → 규칙 수정 → 전 코퍼스 + 양 오라클 재검. 경계 매칭 관용도와 중복 헤더/파일명 정책이 토큰을 가장 많이 먹는다. 종료: well-formed 0 불일치 + 6종 desync/traversal/스머글링 입력 전수 탐지.

---

## 보안 스위트(누적)
urlguard·ipresolve·idnaguard·mimeguard·dataurlguard·b64strict·cookieguard·**multiguard**는 "레이어마다 파서가 같은 입력을 다르게 본다"를 겨냥한 무의존 보안 패리티 툴킷을 이룬다(URL·IP·도메인·MIME·data:·base64·쿠키·멀티파트). 요청 라인~바디까지 HTTP 입력 경계를 거의 덮는다.

## 16라운드 판단
- 명확한 오라클을 가진 파서-불일치 광맥(round 6~15)이 성숙 단계에 접어듦. multiguard로 HTTP 입력 바디 경계까지 커버 완료.
- 남은 씨앗: HTTP Range/If-Range 헤더 차분(round 14 씨앗), Transfer-Encoding/Content-Length 조합(스머글링, 단 네트워크 스택 의존).
- **비중 이동**: 추가 발굴보다 생존 후보 구현·보안 패리티 스위트 통합(단일 `httpguard` 메타 크레이트) 쪽으로 무게를 옮길 때. 발굴은 크리스프 오라클이 나올 때만 1회성으로 지속.
