# apps/pwko: 비밀번호 강도 검사 화면

- `dist/pwko.html`: 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/pwko/dist/pwko.html)).
  CSP가 모든 네트워크 요청을 막습니다.
- `dist/pwko.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과
  `crates/pwko-demo`(엔진 `crates/pwko`를 묶은 것)의 WASM, zxcvbn에서 온 부분의 저작권 표시와
  MIT 라이선스 원문(`crates/pwko/LICENSE-zxcvbn`)을 한 파일로 묶습니다.
- `tests/`: 기록값(`golden.json`, `crates/pwko-demo/tests/ops.rs`가 기록), Node 시험(`dist.test.js`),
  Playwright 시험(`e2e.js`).

화면 흐름: 비밀번호를 치면 바로 검사 → 점수 막대와 통과 여부, 맞히려면 몇 번 시도해야 하는지,
찾은 조각(영문 자판으로 친 한글, 이름, 생일, 전화번호, 자판 따라 치기 …)과 한국어 설명,
경우별 맞히는 시간. 처음에는 비밀번호를 가린 채로 보여 주고(조각은 ●, 설명 속 따옴표 부분과
바꿔 쓴 글자도 가림),
‘보이기’를 누르면 글자와 "한글 자판으로 치면: 안녕950315" 같은 풀이가 보입니다.
통과 기준(0~4점, 기본 3점)과 "한국 패턴 끄기"(zxcvbn의 방식과 영어 목록만 쓰는 검사)를
고를 수 있고, 아래에 한/영 자판 바꿔 보기가 있습니다. 비밀번호는 저장하지도 보내지도 않습니다.
유출된 비밀번호 목록은 쓰지 않으므로, 낱말 목록에 없는 흔한 비밀번호는 통과할 수 있습니다.
점수 매기는 법과 낱말 목록의 출처는 [crates/pwko/README.md](../../crates/pwko/README.md)에 있습니다.

```sh
python3 apps/pwko/build.py          # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.pwko-demo               # 빠른 게이트 (dist 확인, Node 시험)
make verify-full.pwko-demo          # + 브라우저 시험
PWKO_SHOTS=/tmp/shots node apps/pwko/tests/e2e.js   # 화면 사진도 남기기
```
