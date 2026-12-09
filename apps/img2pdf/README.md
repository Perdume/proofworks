# apps/img2pdf: 사진을 PDF로 화면

- `dist/img2pdf.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/img2pdf/dist/img2pdf.html)).
- `dist/img2pdf.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 저장은 뷰어의 downloads 기능).
- `src/`: `index.html`, `style.css`, `app.js`(사진 카드, 회전·자르기·네 귀퉁이 펴기, 용량 맞추기), `glue.js`(WASM 호출).
  `build.py`가 이것들과 `crates/img2pdf`의 WASM을 한 파일로 묶습니다.
- `tests/`: 픽스처(`research/img2pdf/make_fixtures.py`가 만듦, 휴대폰식 사진은 `crates/jpegmeta` 픽스처에서 복사),
  골든 사례(`golden.json`)와 기대 PDF(`expected/`, `IMG2PDF_BLESS=1 cargo test -p img2pdf --test golden`이 기록),
  Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

쓰는 법과 보장하는 것은 [crates/img2pdf/README.md](../../crates/img2pdf/README.md)에 있습니다.

```sh
python3 apps/img2pdf/build.py          # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.img2pdf                    # 빠른 게이트
make verify-full.img2pdf               # + pypdf·poppler 오라클과 브라우저 시험
```
