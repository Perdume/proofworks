# research/img2pdf

- `make_fixtures.py`: `apps/img2pdf/tests/fixtures`를 만든다(Pillow). EXIF 방향 1~8로 저장한 네 색 사분면 그림
  (방향이 틀리면 모서리 색이 달라 바로 드러남), 300 dpi 회색 스캔, PNG(RGB·회색·16비트·투명·인터레이스),
  그리고 `crates/jpegmeta/tests/data/fixtures`에서 휴대폰식 사진(삼성·아이폰 EXIF GPS, XMP에만 있는 GPS,
  움직이는 사진, Adobe CMYK, 프로그레시브, 팔레트+tRNS, eXIf GPS PNG, WebP, HEIC 머리)을 복사한다.
- `oracle.py`: Rust 코드와 독립적으로 pypdf·poppler로 PDF를 확인한다. 인자 없이 돌리면 골든 PDF 6건,
  `--pdf ... --files ...`는 브라우저에서 받은 PDF, `--stats`는 쪽마다 그림 크기·필터·평균 색·채도를 JSON으로.
  확인하는 것: 판독기(pypdf strict, pdfinfo, pdfimages, pdftotext), 용지 크기(파이썬으로 다시 짠 배치),
  JPEG 그림 세그먼트 바이트 일치·화소 일치·`pdfimages -all` 추출 일치, PNG 화소 일치(16비트는 디코드한 스트림),
  메타데이터 부재, `pdftoppm` 렌더가 바로 선 원본과 일치하고 틀린 방향보다 3배 이상 가까움.

```sh
python3 -I research/img2pdf/make_fixtures.py
python3 -I research/img2pdf/oracle.py
```

브라우저 동작에서 확인한 사실(Chromium 158, 2026-12-09): `<img>`와 `createImageBitmap`은 JPEG의 EXIF 방향과
PNG eXIf 방향을 따르고 WebP의 EXIF 방향은 따르지 않는다. 앱은 브라우저가 보여 주는 모습을 PDF에 넣으므로
엔진도 JPEG·PNG만 방향을 따르고, 오라클의 기준 그림도 WebP에는 방향을 적용하지 않는다.
