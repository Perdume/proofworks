# apps/chatlog: 카톡 대화 정리 화면

- `dist/chatlog.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/chatlog/dist/chatlog.html)).
- `dist/chatlog.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 받기는 downloads 기능으로).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과 예시 대화(`tests/fixtures/pc-ko.txt`, 합성),
  `crates/chatlog`의 WASM을 한 파일로 묶습니다.
- `tests/`: 합성 픽스처(`research/chatlog/make_fixtures.py`가 만듦)와 손으로 쓴 기대 표(`*.expected.tsv`), 기록값(`golden.json`,
  `crates/chatlog/tests/golden.rs`가 기록), Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

쓰는 법과 증거 문서의 구성은 [crates/chatlog/README.md](../../crates/chatlog/README.md)에 있습니다.

```sh
python3 apps/chatlog/build.py                              # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
UPDATE_GOLDEN=1 cargo test -p chatlog --test golden        # 기록값 다시 쓰기 (의도한 변경일 때만)
make verify.chatlog                                        # 빠른 게이트
make verify-full.chatlog                                   # + openpyxl·LibreOffice로 문서 열기, 브라우저 시험
```
