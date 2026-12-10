# apps/photofit: 사진 용량·규격 맞추기 화면

- `dist/photofit.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/photofit/dist/photofit.html)).
- `dist/photofit.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 저장은 뷰어의 downloads 기능으로).
- `src/`: `index.html`, `style.css`, `app.js`(화면), `fit.js`(자르기 계산, 돌리기, 화질 탐색: 화면·워커·Node 시험이 같은 파일을 씀),
  `worker.js`(엔진과 JPEG 인코더를 도는 Web Worker), `glue.js`(WASM 호출). `build.py`가 이것들과 `crates/photofit`의 WASM을 한 파일로 묶습니다.
- `tests/`: 기록된 사진(`fixtures/`, jpegmeta 픽스처 일부와 Chromium 캔버스 JPEG), Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`,
  원본은 `research/photofit/make_originals.py`가 그때그때 만듦).

쓰는 법, 규격과 출처, 용량 맞추는 방법은 [crates/photofit/README.md](../../crates/photofit/README.md)에 있습니다.

```sh
python3 apps/photofit/build.py          # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.photofit                    # 빠른 게이트
make verify-full.photofit               # + 브라우저 시험
```
