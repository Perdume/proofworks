# 공공데이터 엑셀로 (안올림)

공공데이터포털(data.go.kr) 같은 오픈API에서 받은 JSON·XML 응답을 엑셀 표로 바꿔요. 응답 안의 목록(`item`)을 찾아
한 건을 한 줄로 펴고, 쪽(page)별로 받은 여러 파일은 열 이름을 맞춰 한 표로 합쳐요. 우편번호·코드 앞의 0과 긴 번호는
글자로, 금액·인원 같은 값은 숫자로 적어요. 인증키 오류나 호출 한도 초과 같은 API 오류 응답이 섞여 있으면 어떤 파일인지,
무엇을 하면 되는지 쉬운 말로 알려 줘요.

## 쓰는 법

1. [`dist/apidata.html`](https://github.com/Perdume/proofworks/raw/main/apps/apidata/dist/apidata.html)을 받아요 (링크를 열고 Ctrl+S).
2. 받은 파일을 더블클릭해요. 브라우저에서 열리고, 인터넷이 없어도 동작해요. 파일은 이 컴퓨터 밖으로 나가지 않아요.
3. API에서 받은 응답 파일(.json, .xml)을 끌어다 놓아요. 브라우저 화면에 뜬 응답이라면 Ctrl+S로 저장한 파일을 놓거나,
   Ctrl+U(소스 보기)로 나온 내용을 복사해 **복사해 붙여넣기**에 붙여넣어요. 화면을 바로 복사하면 브라우저가 꾸민 모양이라
   읽지 못할 수 있어요.
4. 받은 파일 표에서 결과 코드와 건수를 확인하고, 필요하면 목록 위치, 한 건 안의 여러 값을 담는 방법, 뺄 열을 고른 뒤
   **엑셀로 받기**를 눌러요.

## 만드는 법 (개발자용)

`src/`의 `index.html`, `style.css`, `glue.js`, `app.js`와 `crates/apidata`의 WASM을 `build.py`가 HTML 한 파일로 묶어요.

- `dist/apidata.html`: 단독판. 외부 주소 요청을 모두 막는 Content-Security-Policy가 들어 있고 file://로 열어도 동작해요.
- `dist/apidata.artifact.html`: 같은 내용에서 CSP만 뺀 아티팩트판. 내려받기는 아티팩트의 downloads 기능을 써요.

엔진은 Web Worker에서 돌고, 파일은 한 번만 보내요(`op_load`). 그다음 단계(목록 위치, 배열 담는 방법, 뺄 열과 글자로 둘 열,
미리보기, 받기)는 선택만 보내요(`op_convert`). 같은 선택을 `apidata convert --opts`에 주면 같은 파일이 나와요.

```
python3 apps/apidata/build.py           # WASM과 dist 다시 만들기
python3 apps/apidata/build.py --check   # dist가 src와 맞는지 확인
make verify.apidata                     # Node에서 dist의 WASM = CLI 바이트, 기대 표와 일치
make verify-full.apidata                # + openpyxl·LibreOffice로 출력 열기, Chromium e2e
```
