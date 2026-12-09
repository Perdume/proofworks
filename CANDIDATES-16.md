# CANDIDATES-16 — Phase 0 16차 발굴 (HTTP 파라미터 파싱 / HPP)

2026-12-09. 생존 1개: qsguard(①). 근거는 `research/round16/`.

보안 스위트(urlguard~multiguard)는 호스트~바디 입력 경계를 덮지만 **애플리케이션 파라미터 레이어**(쿼리스트링·form-urlencoded)는 공백이었다. 16차는 그 공백을 겨냥. Go `net/url.ParseQuery` vs Python `urllib.parse.parse_qs` vs Node `querystring`/`URLSearchParams`를 16개 케이스로 3자 차분해 **HPP 직결 불일치 3클래스**를 실측.

---

## ① qsguard — 무의존 x-www-form-urlencoded/쿼리스트링 파서 + HTTP 파라미터 폴루션(HPP) 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
`application/x-www-form-urlencoded`와 URL 쿼리스트링을 **정책 명시적**으로 파싱(구분자·blank-value·중복키 해석을 명시 선택)하는 무의존 Rust 파서. 그 위에 "Go 프런트/WAF와 Python/Node 백엔드가 같은 쿼리에서 다른 파라미터 집합을 본다"를 잡는 HPP 탐지기를 올린다. 난제(세 레퍼런스 파서의 동치/불일치 판정)가 곧 도구 가치(파라미터 폴루션·캐시 포이즈닝·WAF 우회 차단).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **A. 세미콜론 구분자** (`a=1;b=2`, `a=1;b=2&c=3`, `;a=1`):
  - Go `ParseQuery` → **에러** `invalid semicolon separator in query`. `a=1;b=2&c=3`은 **부분 파싱으로 {c:3}만** 남기고 `a`를 통째 버림.
  - Python·Node → `;`는 **리터럴**: `a="1;b=2"`.
  - → Go 프런트/WAF와 Python/Node 백엔드가 **완전히 다른 파라미터 집합**을 봄. 2022년 웹 캐시 포이즈닝 클래스의 핵심.
- **B. valueless 키 드롭** (`a&b=2`, `a&a&b`):
  - Python `parse_qs` 기본값(`keep_blank_values=False`) → `=` 없는 키를 **조용히 버림**: `a` 소멸, `a&a&b`→`{}`.
  - Go·Node → 유지(`a=""`).
  - → `?debug`·`?admin` 같은 플래그를 Go/Node는 보고 Python 앱은 못 봄(또는 역). 존재 기반 인증·필터 우회.
- **C. empty-value 드롭** (`a=&b=2`): Python은 `a=`를 버리고, Go·Node는 `a=""` 유지. (B와 같은 Python 기본값 함정.)
- **파서마다 축이 다른 outlier**: Go는 `;`(A)에서, Python은 blank(B·C)에서 홀로 다름. **어느 두 레이어도 일치하지 않음** → HPP 표면으로 이상적.
- 수렴(3자 일치) 확인: 중복키 first/last, 빈 쌍(`&&`), 선행·후행 `&`, 빈 키(`=v`), `+`→공백, 인코딩된 `%26`/`%3B`, `a[]` 리터럴 — 10개 케이스 전원 동일. 불일치는 좁고 크리스프.
- 6일 루프 적합: 세 레퍼런스가 정밀 오라클(초 단위 재현). 수요 5년+ 확실(모든 웹 프레임워크·게이트웨이·WAF). AI 불필요.
- **정직한 스코프**: Rust `url::form_urlencoded`·`serde_urlencoded` 존재. 차별점은 **구분자/blank/중복 정책 명시 + 3자 불일치 탐지기 + no_std(+alloc)** 이지 새 폼 디코더가 아니다. 보안 스위트의 비어있던 파라미터 레이어를 채움.

### 3. Micro-PoC 실측 결과 (research/round16/querystring/LOG.txt)
- 레퍼런스: Go net/url(1.24), Python parse_qs(3.13 기본값), Node querystring+URLSearchParams(v22). Node 두 API는 16/16 동일.
- 불일치 6케이스 = 3클래스 확정(위 2절). 수렴 10케이스.
- 병목: 구분자 정책(`&` only vs `&;`), blank-value 유지/드롭, 중복키 해석(list/first/last), `+`/`%` 디코딩 순서, 빈 쌍·선후행 구분자 스킵 규칙.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p qsguard` 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드.
2. 정책 적합성: 체크인 코퍼스에서 (구분자·blank·중복) 각 정책 조합이 명시 규칙과 100% 일치.
3. HPP 탐지: Go/Python/Node가 다르게 보는 입력(세미콜론·valueless·empty-value)을 전수 플래그 + 어느 레이어가 outlier인지 리포트.
4. 수렴 보존: 3자 일치 10케이스는 qsguard 기본 정책에서도 동일 결과(회귀 없음).
5. verify-full: `%`-디코딩 경계·제어문자·대용량 중복키·구분자 혼합 스케일업.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
파싱 단계(토크나이즈→구분자 분할→`k=v` 분해→`+`/`%` 디코딩→정책 적용)별로 3자 차분 → 최소 재현 축소 → 정책/규칙 수정 → 전 코퍼스 + 수렴 회귀 재검. 구분자·blank 정책 매트릭스가 토큰을 가장 많이 먹는다. 종료: 수렴 코퍼스 0 회귀 + 3클래스 HPP 입력 전수 탐지 + outlier 지목 정확.

---

## 보안 스위트(누적, 파라미터 레이어 추가)
urlguard·ipresolve·idnaguard·mimeguard·dataurlguard·b64strict·cookieguard·multiguard는 호스트~바디 경계를, **qsguard**는 그 위 애플리케이션 파라미터 레이어(쿼리스트링·form-urlencoded, HPP)를 덮는다. HTTP 입력 스택 전층 패리티에 근접.

## 17라운드 판단
- HTTP 입력 스택(요청 라인·헤더·바디·파라미터) 파서-불일치 광맥이 거의 소진. 남은 크리스프 씨앗: HTTP Range/If-Range(RFC 7233), Accept q-value, chunked Transfer-Encoding(단 스트림 의존).
- 비중은 구현 완주·`httpguard` 통합으로. 발굴은 크리스프 오라클 확인 시에만 1회성 지속.
