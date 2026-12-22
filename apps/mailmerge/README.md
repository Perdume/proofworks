# 문구 만들기 (안올림)

엑셀 명단으로 사람마다 이름을 넣은 단체 문자·메일 문구를 만들어요. `{이름}님`처럼 열 이름을 넣으면 사람마다 채우고,
`{이름}이/가`처럼 쓴 조사는 이름의 받침에 맞춰 골라요(숫자는 읽는 소리, KT 같은 대문자는 글자 이름). 문자는 바이트를
세어 단문(SMS)·장문(LMS)을 알려 주고, 보내기 전에 고칠 점(이모지, 빈 칸, 휴대폰 번호가 아닌 번호, 앞의 0이 지워진 번호,
잘못 쓴 메일 주소, 두 번 받는 사람, 번호가 든 열이 여러 개인 명단, 엑셀에서 숨긴 줄)을 찾아 줘요.

## 쓰는 법

1. [`dist/mailmerge.html`](https://github.com/Perdume/proofworks/raw/main/apps/mailmerge/dist/mailmerge.html)을 받아요 (링크를 열고 Ctrl+S).
2. 받은 파일을 더블클릭해요. 브라우저에서 열리고, 인터넷이 없어도 동작해요. 명단은 이 컴퓨터 밖으로 나가지 않아요.
3. 명단(.xlsx, .xls, .csv, .txt)을 끌어다 놓거나, 엑셀에서 표를 복사해 붙여 넣어요.
4. 문구를 써요. 열 이름 단추를 누르면 `{열}`이, 조사 단추를 누르면 `이/가` 같은 조사가 들어가요.
5. 사람마다 만든 문구와 확인할 점을 보고(‘문구 고치기’ 단추가 있으면 눌러서 한 번에 고치고), **엑셀로 받기**를 눌러요.
   받은 파일에는 받는 사람, 문구, 바이트, 확인할 점이 한 줄씩 들어 있어 문자 서비스의 대량 발송에 올릴 수 있어요.
   (**CSV로 받기**는 엑셀이 수식으로 읽을 칸, 예를 들어 `=1+1` 앞에 `'`를 붙이니 올릴 때는 엑셀 파일이 좋아요.)

## 만드는 법 (개발자용)

`src/`의 `index.html`, `style.css`, `glue.js`, `app.js`와 `crates/mailmerge`의 WASM을 `build.py`가 HTML 한 파일로 묶어요.

- `dist/mailmerge.html`: 단독판. 외부 주소 요청을 모두 막는 Content-Security-Policy가 들어 있고 file://로 열어도 동작해요.
- `dist/mailmerge.artifact.html`: 같은 내용에서 CSP만 뺀 아티팩트판. 내려받기는 아티팩트의 downloads 기능을 써요.

엔진은 Web Worker에서 돌고, 명단은 한 번만 보내요(`op_load`). 그다음에는 글자를 칠 때마다 선택만 보내고(`op_merge`),
가장 나중 답만 화면에 그려요. 시트나 열 이름 줄을 바꾸면 보낸 명단을 다시 읽어요(입력 없는 `op_load`).

```
python3 apps/mailmerge/build.py           # WASM과 dist 다시 만들기
python3 apps/mailmerge/build.py --check   # dist가 src와 맞는지 확인
make verify.mailmerge                     # Node에서 dist의 WASM = CLI 보고서·바이트, expect.tsv와 일치
make verify-full.mailmerge                # + openpyxl·LibreOffice로 출력 열기, Chromium e2e
```
