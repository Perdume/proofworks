# 근무표 짜기 (안올림)

다음 달 근무표(병동 3교대, 경비·요양 2교대, 당직 순번)를 이 컴퓨터 안에서 짜요. 사람과 등급, 못 하는 근무,
날짜별 필요 인원, 밤 근무 연속 제한, 밤 근무 뒤 휴무, 하지 않을 순서(N 다음 D 같은), 한 달 휴무 수, 요청 휴무를 넣으면
조건을 지키면서 벌점이 가장 작은 근무표를 찾아요. 사람이 모자라도 "해가 없음"으로 끝나지 않고, 가장 덜 부족한 근무표와
"5일 N: 1명 부족 (필요 3명, 배정 2명)"처럼 부족한 자리를 알려 줘요. 이름과 요청은 이 컴퓨터 밖으로 나가지 않아요.

## 쓰는 법

1. [`dist/dutyroster.html`](https://github.com/Perdume/proofworks/raw/main/apps/dutyroster/dist/dutyroster.html)을 받아요 (링크를 열고 Ctrl+S).
2. 받은 파일을 더블클릭해요. 브라우저에서 열리고, 인터넷이 없어도 동작해요.
3. 달을 고르고 **1 사람**, **2 근무와 필요 인원**, **3 규칙**, **4 요청 휴무**를 채워요 (엑셀에서 이름표·요청표를 붙여넣어도 돼요).
   처음이면 **예시 병동으로 채우기**로 살펴보세요.
4. **근무표 짜기**를 눌러요. 찾는 동안 더 나은 근무표가 나올 때마다 보여 주고, 언제든 멈추고 지금까지 가장 좋은 것을 쓸 수 있어요.
5. 칸을 눌러 근무를 바꾸면 바로 다시 점검해요(어긴 조건은 빨간 테두리와 이유). 바꾼 칸은 고정되고, **고정한 칸은 두고 다시 짜기**로 나머지를 다시 짜요.
6. **엑셀로 받기(인쇄용)**: 색칠한 근무표, 사람별·날짜별 인원, 지키지 못한 조건 시트. **설정 파일 받기**: 다음 달에 다시 열어 쓰기.
   **다음 달 짜러 가기**는 이번 달 마지막 사흘을 다음 달의 "지난달 마지막 사흘"로 옮겨 적어요.

## 만드는 법 (개발자용)

`src/`의 `index.html`, `style.css`, `glue.js`, `app.js`와 `crates/dutyroster`의 WASM을 `build.py`가 HTML 한 파일로 묶어요.

- `dist/dutyroster.html`: 단독판. 외부 주소 요청을 모두 막는 Content-Security-Policy가 들어 있고 file://로 열어도 동작해요.
- `dist/dutyroster.artifact.html`: 같은 내용에서 CSP만 뺀 아티팩트판. 내려받기는 아티팩트의 downloads 기능을 써요.

풀이는 찾기마다 새 Web Worker(blob: URL)에서 돌아요. 더 나은 근무표는 WASM이 `env.progress`로 알려 주고(250 ms마다 최대 한 번),
**멈추기**는 워커를 끝내고 마지막으로 받은 근무표를 써요. 칸 고치기 점검과 엑셀 만들기는 화면 쪽 WASM 사본에서 몇 ms에 끝나요.

```
python3 apps/dutyroster/build.py           # WASM과 dist 다시 만들기
python3 apps/dutyroster/build.py --check   # dist가 src와 맞는지 확인
make verify.dutyroster                     # Node에서 dist의 WASM = CLI (근무표·점검·엑셀 바이트)
make verify-full.dutyroster                # + Chromium e2e 두 판, 풀이 시간 기록
```
