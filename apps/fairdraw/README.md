# apps/fairdraw: 공정한 추첨기 화면

- `dist/fairdraw.html`: 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/fairdraw/dist/fairdraw.html)).
  참가자에게도 이 파일 하나를 주면 결과를 직접 확인할 수 있습니다(`fairdraw.html#verify`로 열면 바로 '결과 확인').
- `dist/fairdraw.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과 `crates/fairdraw`의 WASM을 한 파일로 묶습니다.
- `tests/`: 명단 픽스처(`research/fairdraw/make_fixtures.py`가 만듦), 기록값(`golden.json`, `crates/fairdraw/tests/gate.rs`가 기록),
  Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

쓰는 법은 [crates/fairdraw/README.md](../../crates/fairdraw/README.md), 형식과 알고리즘은 [drawproof SPEC.md](../../crates/drawproof/SPEC.md)에 있습니다.

```sh
python3 apps/fairdraw/build.py          # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
FAIRDRAW_BLESS=1 cargo test -p fairdraw --test gate golden   # 엔진 출력이 바뀐 것이 의도일 때 기록값 다시 쓰기
make verify.fairdraw                    # 빠른 게이트
make verify-full.fairdraw               # + Python 참조 대조, 긴 퍼징, 브라우저 시험
```
