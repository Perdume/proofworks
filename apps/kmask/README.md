# apps/kmask: 개인정보 가리개 화면

- `dist/kmask.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/kmask/dist/kmask.html)).
- `dist/kmask.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과 `crates/kmask`의 WASM을 한 파일로 묶습니다.
- `tests/`: 픽스처와 기록값(`golden.json`, `crates/kmask/tests/golden.rs`가 기록), Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

쓰는 법과 "가명처리 후에도 남는 위험"은 [crates/kmask/README.md](../../crates/kmask/README.md)에 있습니다.

```sh
python3 apps/kmask/build.py          # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.kmask                    # 빠른 게이트
make verify-full.kmask               # + 브라우저 시험
```
