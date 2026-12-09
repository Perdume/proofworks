# CSV 엑셀 깨짐 고치기 (안올림)

CSV 파일을 엑셀에서 열면 한글이 깨지고, 전화번호 앞의 0이 사라지고, 카드번호 끝자리가 0이 되고, `1-2`가 날짜로 바뀌어요.
이 페이지는 그런 칸을 미리 보여 주고, 값이 그대로 남는 엑셀 파일(.xlsx)이나 용도에 맞는 CSV로 바꿔 줘요.

## 쓰는 법

1. [`dist/csvfix.html`](https://github.com/Perdume/proofworks/raw/main/apps/csvfix/dist/csvfix.html)을 받아요 (링크를 열고 Ctrl+S).
2. 받은 파일을 더블클릭해요. 브라우저에서 열리고, 인터넷이 없어도 동작해요. 파일은 이 컴퓨터 밖으로 나가지 않아요.
3. CSV 파일을 끌어다 놓아요(여러 개도 돼요). 엑셀에서 바로 열면 바뀌는 칸이 빨갛게 보여요.
4. 받을 파일 종류를 고르고 **바꿔서 받기**를 눌러요.

## 만드는 법 (개발자용)

`src/`의 `index.html`, `style.css`, `glue.js`, `app.js`와 `crates/csvfix`의 WASM을 `build.py`가 HTML 한 파일로 묶어요.

- `dist/csvfix.html`: 단독판. 외부 주소 요청을 모두 막는 Content-Security-Policy가 들어 있고 file://로 열어도 동작해요.
- `dist/csvfix.artifact.html`: 같은 내용에서 CSP만 뺀 아티팩트판. 내려받기는 아티팩트의 downloads 기능을 써요.

```
python3 apps/csvfix/build.py           # WASM과 dist 다시 만들기
python3 apps/csvfix/build.py --check   # dist가 src와 맞는지 확인
make verify.csvfix                     # Node에서 dist의 WASM = CLI 바이트
make verify-full.csvfix                # + Chromium e2e, LibreOffice 비교
```
