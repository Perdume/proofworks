# apps/seatplan: 자리 배치·모둠 편성 화면

- `dist/seatplan.html`: 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/seatplan/dist/seatplan.html)).
- `dist/seatplan.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과 `crates/seatplan`의 WASM을 한 파일로 묶습니다.
- `tests/`: 명단 픽스처(`research/seatplan/make_fixtures.py`가 만듦), 기록값(`golden.json`, `crates/seatplan/tests/golden.rs`가 기록),
  Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

쓰는 법과 푸는 방법은 [crates/seatplan/README.md](../../crates/seatplan/README.md)에 있습니다.

```sh
python3 apps/seatplan/build.py          # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
SEATPLAN_BLESS=1 cargo test -p seatplan --test golden   # 엔진 출력이 바뀐 것이 의도일 때 기록값 다시 쓰기
make verify.seatplan                    # 빠른 게이트
make verify-full.seatplan               # + 긴 대조, 브라우저 시험
```
