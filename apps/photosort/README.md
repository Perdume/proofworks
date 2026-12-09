# apps/photosort: 사진 정리 화면

- `dist/photosort.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/photosort/dist/photosort.html)).
- `dist/photosort.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 저장은 뷰어의 downloads 기능).
- `src/`: `index.html`, `style.css`, `app.js`(폴더 읽기, 회색 썸네일, 계획 표, 중복 고르기, ZIP 엮기, 폴더에 쓰기, 예시 앨범),
  `glue.js`(WASM 호출과 파일 하나 읽기 `photosortScan`: 작으면 통째, 크면 앞부분과 요청된 범위, 8 MB씩 해시).
  `build.py`가 이것들과 `crates/photosort`의 WASM을 한 파일로 묶습니다.
- `tests/`: 픽스처 사진첩(`fixtures/album/`, `research/photosort/make_fixtures.py`가 만듦), Pillow 회색 썸네일(`thumbs/`),
  기대값(`golden.json`: 수정 시각, 시간대, 파일마다 시각·근거·SHA-256, 옵션 사례 셋의 이름·묶음, 기본 ZIP의 SHA-256),
  Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

쓰는 법과 보장하는 것은 [crates/photosort/README.md](../../crates/photosort/README.md)에 있습니다.

```sh
python3 apps/photosort/build.py        # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.photosort                  # 빠른 게이트
make verify-full.photosort             # + Pillow·ffprobe 오라클과 브라우저 시험
```

이 환경의 Playwright는 `LANG=C.UTF-8`이 없으면 한글 파일 이름을 조용히 빠뜨리므로 `e2e.js`가 크로미움을 그렇게 띄웁니다.
