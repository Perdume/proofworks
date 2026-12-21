# apps/proctor: 시험 감독 배정 화면

- `dist/proctor.html`: 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/proctor/dist/proctor.html)).
- `dist/proctor.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 받기는 뷰어의 downloads 기능).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과 `crates/proctor`의 WASM,
  예시 학교(`crates/proctor/tests/fixtures/easy.json`)를 한 파일로 묶습니다.
- `tests/`: 기록값(`golden.json`, `crates/proctor/tests/golden.rs`가 기록), Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

화면 순서: ① 양식 엑셀을 놓거나(시험 시간표·교사 명단·고사실·학부모 감독 시트) 표를 붙여넣기 → 표를 보고 고치기 →
② 규칙(꼭 지키기·되도록 맞추기) → 규칙 체크(세어서 바로 아는 불가능) → 감독 배정하기(Web Worker, 진행 막대,
정한 시간 안의 가장 고른 배정을 바로 보여 주고 계속 다듬음) → 교사별·고사실별 표, 고르게 나눴나(막대와 몫) →
칸 고치기(바로 규칙 다시 확인), 📌 고정하고 다시 배정 → 인쇄, 감독표 엑셀, 교사별 .ics, 작업 파일 → 나눠 준 뒤 결원이 생기면 바뀐 곳만 고치기.
안 되면 부딪치는 조건만 말로 보여 주고 "하루 최대 3번으로" 같은 고치는 단추를 붙입니다.
고사실 배정(학생이 자기 반이 아닌 교실에서 시험)이면 `고사실 사용` 시트가 든 엑셀(blockplan의 감독 배정 양식)을 놓습니다.
고사실 표에는 방마다 "교시 n개에 감독 m명(고사실 사용대로)"이 나오고, 규칙 글이 방 단위(그 과목 시험 보는 고사실, 담임 반
학생이 있는 고사실)로 바뀌며, 고사실별 표의 칸마다 그 교시에 그 방에서 보는 시험(또는 자습)이 함께 나옵니다.
학부모 보조감독은 교사 명단 카드의 `학부모 감독`(이름, 자녀 반, 올 수 있는 날짜·교시, 횟수)에서 넣고 고칩니다. 규칙 체크에
학부모가 맡을 부감독 자리 수와 선생님이 나눌 나머지가 나오고, 교사별 표 아래에 학부모 줄이, 고사실별 표와 엑셀에
`이름(학부모)`가 나오며, 고르게 나눴나 막대에서는 빠집니다.
배정을 나눠 준 뒤 빠지는 선생님이 생기면(결원 대체) 명단의 빠지는 날이나 감면을 고치고 `바뀐 곳만 고치기`를 누릅니다
(배정이 화면에 있거나 작업 파일을 연 뒤 자료를 고치면 나타납니다). 나눠 준 배정을 되도록 그대로 두고 바뀌는 자리가 가장 적은
배정을 찾아, "감독 n자리만 바꿨어요 (알릴 사람 k명)"와 바뀐 자리 목록(교시, 자리, 전 → 후)을 보여 주고 새로 맡은 칸에 점선 테를
둘러 표시합니다. 감독표 엑셀에는 `바뀐 곳` 시트가 더해집니다. `감독 배정하기`는 처음부터 다시 짭니다.

쓰는 법과 푸는 방법은 [crates/proctor/README.md](../../crates/proctor/README.md)에 있습니다.

```sh
python3 apps/proctor/build.py           # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
PROCTOR_GOLDEN=write cargo test --release -p proctor --test golden   # 엔진 출력이 바뀐 것이 의도일 때 기록값 다시 쓰기
make verify.proctor                     # 빠른 게이트
make verify-full.proctor                # + 긴 대조, 브라우저 시험
```
