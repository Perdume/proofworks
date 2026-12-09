# 엑셀 합치기 (안올림)

지점별·반별·월별로 흩어진 엑셀과 CSV 파일 수십 개를 한 표로 합쳐요. 열 순서가 달라도, 위에 제목 줄이 있어도,
`연락처`와 `전화번호`처럼 이름이 달라도 같은 열로 맞추고, 합계·소계 줄과 빈 줄은 빼고, 어느 파일에서 온 줄인지 첫 열에 적어요.

## 쓰는 법

1. [`dist/sheetmerge.html`](https://github.com/Perdume/proofworks/raw/main/apps/sheetmerge/dist/sheetmerge.html)을 받아요 (링크를 열고 Ctrl+S).
2. 받은 파일을 더블클릭해요. 브라우저에서 열리고, 인터넷이 없어도 동작해요. 파일은 이 컴퓨터 밖으로 나가지 않아요.
3. 합칠 엑셀(.xlsx)·CSV 파일을 한꺼번에 끌어다 놓아요. 압축파일(.zip)을 그대로 놓아도 돼요.
4. 화면에서 머리글 줄과 열 맞춤을 확인하고(같은 뜻인 열은 끌어서 겹치면 한 열), **합쳐서 받기**를 눌러요.

## 만드는 법 (개발자용)

`src/`의 `index.html`, `style.css`, `glue.js`, `app.js`와 `crates/sheetmerge`의 WASM을 `build.py`가 HTML 한 파일로 묶어요.

- `dist/sheetmerge.html`: 단독판. 외부 주소 요청을 모두 막는 Content-Security-Policy가 들어 있고 file://로 열어도 동작해요.
- `dist/sheetmerge.artifact.html`: 같은 내용에서 CSP만 뺀 아티팩트판. 내려받기는 아티팩트의 downloads 기능을 써요.

엔진은 Web Worker에서 돌고, 파일은 한 번만 보내요(`op_load`). 그다음 단계(시트 고르기, 머리글 줄, 열 맞춤, 미리보기,
받기)는 선택만 보내요(`op_plan`, `op_merge`). 열 맞춤은 열 이름으로 보내서 시트 선택이 바뀌어도 유지돼요.

```
python3 apps/sheetmerge/build.py           # WASM과 dist 다시 만들기
python3 apps/sheetmerge/build.py --check   # dist가 src와 맞는지 확인
make verify.sheetmerge                     # Node에서 dist의 WASM = CLI 바이트, 기대 표와 일치
make verify-full.sheetmerge                # + openpyxl·LibreOffice로 출력 열기, Chromium e2e
```
