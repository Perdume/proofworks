# apps/saenggibu: 생기부 점검기 화면

- `dist/saenggibu.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/saenggibu/dist/saenggibu.html)).
- `dist/saenggibu.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 받기는 downloads 기능으로).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출, 무거운 일은 Web Worker에서). `build.py`가 이것들과
  `crates/saenggibu`의 WASM을 한 파일로 묶습니다.
- `tests/`: 픽스처(`research/saenggibu/make_fixtures.py`가 만듦)와 기록값(`golden.json`, `crates/saenggibu/tests/golden.rs`가 기록),
  Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

**규칙은 학년도마다 바뀌므로 화면의 학년도를 확인하세요.** 쓰는 법과 세는 법은 [crates/saenggibu/README.md](../../crates/saenggibu/README.md)에 있습니다.

```sh
python3 apps/saenggibu/build.py                              # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
SAENGGIBU_BLESS=1 cargo test -p saenggibu --test golden      # 기록값 다시 쓰기 (의도한 변경일 때만)
make verify.saenggibu                                        # 빠른 게이트
make verify-full.saenggibu                                   # + openpyxl·LibreOffice로 결과 엑셀 열기, 브라우저 시험
```
