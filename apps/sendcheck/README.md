# 보내기 전 점검 (apps/sendcheck)

엑셀 파일을 보내기 전에 화면에 안 보이는 곳에 개인정보가 남아 있는지 보여 주고,
지우고 가린 사본을 만들어 주는 한 장짜리 페이지. 안올림(파일을 올리지 않는 도구) 가족.

**쓰는 법:** [`dist/sendcheck.html`](dist/sendcheck.html)을 내려받아 더블클릭 → 엑셀 파일을 끌어다 놓기 →
"보이는 곳 / 숨은 곳" 확인 → **사본 만들기** → **사본 내려받기**. 인터넷이 없어도 되고, 파일은 브라우저 밖으로 나가지 않는다.

| 파일 | 무엇 |
|---|---|
| `src/index.html`, `src/app.js`, `src/style.css` | 화면. 엔진은 Web Worker(blob)에서 돈다 |
| `build.py` | 엔진(crates/sendcheck, wasm32, 크기 우선 빌드)과 예시 파일을 base64로 넣어 두 판을 만든다 |
| `dist/sendcheck.html` | 단독판: `default-src 'none'` CSP, 외부 주소 0개, file://로 동작 |
| `dist/sendcheck.artifact.html` | 아티팩트판: CSP 메타 없이 같은 내용, 내려받기는 `window.claude.use('downloads')`, 없으면 blob 링크 |
| `test/parity.mjs` | 페이지 안 엔진 = 명령줄 (점검 보고서, 사본 보고서, 사본 바이트) |
| `test/e2e.mjs` | Chromium에서 놓기 → 보고서 → 사본 내려받기, 네트워크 0건, 콘솔 오류 0건 |

다시 만들기: `python3 apps/sendcheck/build.py` (dist는 커밋한다). 게이트: `make verify.sendcheck`,
`make verify-full.sendcheck`.
