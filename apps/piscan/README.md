# 내 PC 개인정보 파일 찾기 (apps/piscan)

폴더 안 문서에서 주민등록번호 같은 개인정보가 든 파일을 찾아 주는 한 장짜리 페이지. 매달 하는
PC 개인정보 점검용이다. 안올림(파일을 올리지 않는 도구) 가족.

**쓰는 법:** [`dist/piscan.html`](dist/piscan.html)을 내려받아 더블클릭 → **폴더 고르기**(또는 폴더를 끌어다 놓기) →
"개인정보 있음 / 읽지 못함" 확인 → 필요하면 **결과 엑셀로 저장**(값은 가림), 암호 문서는 암호를 넣어 다시 살펴보기(한글·`.xls`·`.odt`의 암호는 풀지 못한다),
고른 파일은 **암호 ZIP 만들기**로 사본을 묶는다. 지우는 기능은 없다. 인터넷이 없어도 되고, 파일은 브라우저 밖으로 나가지 않는다.
읽지 못한 문서(스캔·암호·손상·모르는 형식)와 열지 못한 파일·폴더는 이유와 함께 목록에 남고, 건너뛴 사진·동영상·프로그램은
읽은 문서에 넣어 세지 않는다.

| 파일 | 무엇 |
|---|---|
| `src/index.html`, `src/app.js`, `src/style.css` | 화면. 엔진은 Web Worker(blob)에서 돈다. 파일마다 이름·크기를 먼저 엔진에 묻고(사진·동영상·프로그램·512MB 초과는 읽지 않음) 필요할 때만 내용을 읽는다 |
| `build.py` | 엔진(crates/piscan, wasm32, 크기 우선 빌드)을 raw deflate로 줄여 base64로 넣고(브라우저의 `DecompressionStream`이 푼다), 예시 파일 5개와 함께 두 판을 만든다 |
| `dist/piscan.html` | 단독판: `default-src 'none'` CSP, 외부 주소 0개, file://로 동작 |
| `dist/piscan.artifact.html` | 아티팩트판: CSP 메타 없이 같은 내용, 내려받기는 `window.claude.use('downloads')`, 없으면 blob 링크 |
| `test/parity.mjs` | 페이지 안 엔진 = 명령줄 (파일마다 보고서, 결과 엑셀 바이트, 같은 난수로 만든 암호 ZIP 바이트) |
| `test/e2e.mjs` | Chromium에서 폴더 고르기 → 건수 = 명령줄 → 결과 엑셀 바이트 같음(암호 넣기 전후) → 암호 ZIP은 그 암호로만 열림 → 예시 → 폴더와 파일 끌어다 놓기 → 열지 못한 파일·폴더가 목록에 남음, 네트워크 0건, 콘솔 오류 0건 |

다시 만들기: `python3 apps/piscan/build.py` (dist는 커밋한다). 게이트: `make verify.piscan`,
`make verify-full.piscan`.
