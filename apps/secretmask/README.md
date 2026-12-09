# apps/secretmask: 비밀 키 가리개 화면

- `dist/secretmask.html`: 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/secretmask/dist/secretmask.html)).
  CSP가 모든 네트워크 요청을 막습니다.
- `dist/secretmask.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 내려받기는 `claude.use('downloads')`).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과 `crates/secretmask`의 WASM을 한 파일로 묶습니다.
- `tests/`: 픽스처 틀(`fixtures/`, `{{kind:n}}` 자리에 시험 때 닮은꼴 키가 채워짐), 기록값(`golden.json`,
  `crates/secretmask/tests/golden.rs`가 기록), Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

화면 흐름: 붙여 넣기(또는 파일 놓기) → 찾은 비밀을 판정별 색으로 표시(진짜형 빨강, 검증 불가 주황, 예시·변조 회색 취소선,
개인정보 보라) → 표시로 바꾸기 / 일부만 / 전부 → 복사·파일로 받기·대응표 저장 → AI 답을 붙여 넣어 되돌리기.
판정과 형식, 명령줄 사용법은 [crates/secretmask/README.md](../../crates/secretmask/README.md)에 있습니다.

```sh
python3 apps/secretmask/build.py          # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.secretmask                    # 빠른 게이트
make verify-full.secretmask               # + 브라우저 시험
SECRETMASK_SHOTS=/tmp/shots node apps/secretmask/tests/e2e.js   # 화면 사진도 남기기
```
