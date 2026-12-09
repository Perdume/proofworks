# apps/sheetdiff: 엑셀 비교 화면

- `dist/sheetdiff.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/sheetdiff/dist/sheetdiff.html)).
- `dist/sheetdiff.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 받기는 downloads 기능으로).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과 `crates/sheetdiff`의 WASM을 한 파일로 묶습니다.
- `tests/`: 픽스처 쌍(`research/sheetdiff/make_fixtures.py`가 만듦)과 기록값(`golden.json`, `crates/sheetdiff/tests/golden.rs`가 기록),
  Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

쓰는 법과 비교 방식은 [crates/sheetdiff/README.md](../../crates/sheetdiff/README.md)에 있습니다.

```sh
python3 apps/sheetdiff/build.py                              # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
UPDATE_GOLDEN=1 cargo test -p sheetdiff --test golden        # 기록값 다시 쓰기 (의도한 변경일 때만)
make verify.sheetdiff                                        # 빠른 게이트
make verify-full.sheetdiff                                   # + openpyxl·LibreOffice로 보고서 열기, 브라우저 시험
```
