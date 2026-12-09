# apps/stampcut: 도장·서명 배경 제거 화면

- `dist/stampcut.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/stampcut/dist/stampcut.html)).
- `dist/stampcut.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출), `sample.jpg`(예시 도장). `build.py`가 이것들과 `crates/stampcut`의 WASM을 한 파일로 묶습니다.
- `tests/`: 합성 픽스처와 정답 마스크(`fixtures/`, `research/stampcut/make_fixtures.py`가 생성), 공용 경우(`cases.json`)와 기대 PNG(`expected/`,
  `STAMPCUT_BLESS=1 cargo test -p stampcut --test golden`이 기록), Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`), 시험용 PNG 판독기(`png.js`).

쓰는 법과 동작 방식은 [crates/stampcut/README.md](../../crates/stampcut/README.md)에 있습니다.

```sh
python3 apps/stampcut/build.py          # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.stampcut                    # 빠른 게이트
make verify-full.stampcut               # + 브라우저 시험
```
