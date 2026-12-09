# research/dataurlguard — 오라클 실행기와 차분 도구

`crates/dataurlguard`의 `make verify-full`·`make record`가 쓰는 스크립트. 실제 구현 9개를 같은 입력에 돌려 결과를 기록하고, 크레이트의 모델·정규형이 그 기록과 일치하는지 검사한다.

| 파일 | 역할 |
|---|---|
| `setup.sh` | 고정 버전 설치(네트워크 1회): npm axios 1.22.0, node-fetch 3.3.2, data-urls 8.0.0, crates.io data-url 0.3.2 (`rust-data-url/`) |
| `gen_corpus.py` | 코퍼스 생성: WPT 72 + 수작업 217 + 문법 생성(시드 20261209). `--fresh SEED N`은 문법 생성만 |
| `run_python.py` | CPython `urllib.request` (`urlopen`의 DataHandler) |
| `run_php.php` | PHP `fopen("data:...")` (RFC 2397 스트림 래퍼) |
| `run_js.mjs` | Node: undici `fetch`, axios, node-fetch, jsdom `data-urls` / Bun: `fetch` |
| `run_chromium.mjs` | Playwright Chromium의 `fetch()` (`about:blank`에서) |
| `rust-data-url/` | Rust `data-url` 크레이트 하네스 (워크스페이스 밖, 의존성은 여기만) |
| `oracles.py` | 9개 구현 실행 → 기록 작성(`--write`) 또는 바이트 단위 비교(`--check`) |
| `fresh.py` | 새 입력 차분: 모델 = 실제 백엔드, dataurlguard = jsdom, 정규형 = 전 구현 동일 |
| `atob.mjs` | Node `atob()`으로 forgiving-base64 전수 교차 검증 |

## 발견한 실제 결함·불일치 (2026-12-09 기록 기준)

1. **Chromium 158은 data: URL에서 WHATWG를 따르지 않는다.** 탭·개행을 제거하지 않고 `%09`/`%0A`로 남겨 본문이 달라지고(`data:,a\tb` → `a\tb`, 표준은 `ab`), `data://text/html,x`를 `text/html`로 렌더링한다(표준·jsdom·undici·Rust data-url은 `text/plain`). 코퍼스에서 513건이 다르고 전부 탭/개행, `data:` 직후 `/`, charset 파라미터 중 하나를 포함한다.
2. **Bun 1.4.4 `fetch`**: 본문 921건이 표준과 다름(프래그먼트 미제거, `; base64` 미인식, URL-safe base64 허용, URL 파싱 없음). charset을 자체 기본값으로 덮어쓴다(`charset=UTF-7` → `utf-8`).
3. **Rust `data-url` 0.3.2** (다운로드 8,100만): URL 파서를 돌리지 않아 `data:/,AAA/../,BBB`를 `AAA/../,BBB`로 읽고(브라우저는 `BBB`), `data://test:test/,X`를 받아들이며, 이름 대소문자만 다른 `charset` 중복을 둘 다 남긴다.
4. **Python urllib**: `; base64`·`;BASE64`를 base64로 보지 않아 원문 텍스트를 돌려준다, 프래그먼트를 본문에 포함한다(빈 프래그먼트는 제거), `[`가 들어간 authority는 IPv6 검사로 거부한다.
5. **PHP**: `+`를 공백으로 바꾸고, base64 본문은 퍼센트 디코딩하지 않으며, 타입이 없으면 mediatype이 비어 있다.
6. **axios / node-fetch**: 프래그먼트를 본문에 포함, `;base64` 앞뒤 공백 미인식, URL-safe base64 허용, axios는 UTF-8이 아닌 퍼센트 본문을 거부.

Node `fetch`(undici)와 jsdom은 표준과 같다(undici의 68건 거부는 Fetch `Request` 생성자의 자격 증명 URL 거부 규칙).
