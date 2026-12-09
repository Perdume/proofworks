# img2pdf · 사진을 PDF로

서류 제출(학교·관공서·보험 청구)에 흔한 "사진 여러 장을 PDF 하나로, n MB 이하"를
사진을 어디에도 올리지 않고 해결하는 안올림 제품입니다. 웹 변환기는 업로드형인데
사진 속은 신분증·진단서 같은 개인정보이기 때문입니다.

- **오프라인 HTML 한 파일**: [`apps/img2pdf/dist/img2pdf.html`](../../apps/img2pdf/dist/img2pdf.html)
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/img2pdf/dist/img2pdf.html), 307 KB).
  내려받아 더블클릭하면 인터넷 없이 동작하고, 외부 주소가 하나도 없으며 CSP가 모든 네트워크 요청을 막습니다.
- **CLI**: `img2pdf 사진1.jpg 사진2.png -o 제출.pdf`.

## 무엇을 보장하나

| 약속 | 어떻게 | 게이트 |
|---|---|---|
| 용량 상한이 없으면 **화질 손실 0** | JPEG은 원래 파일의 그림 데이터를 한 바이트도 바꾸지 않고 `/DCTDecode`로 넣고, 투명 부분·인터레이스 없는 PNG는 IDAT를 `/FlateDecode /Predictor 15`로 그대로 넣음 | 스트림의 DQT·DHT·SOFn·SOS·EOI가 원본과 바이트 일치, Pillow로 풀면 화소 일치, poppler `pdfimages -all`이 같은 바이트를 꺼냄 |
| **사진이 바로 선 쪽** | 휴대폰 사진의 EXIF 방향(1~8, 거울 포함)과 사용자의 회전을 합쳐 쪽의 `cm` 행렬로 그림(다시 저장하지 않음). PNG eXIf 방향도 브라우저처럼 따름 | `pdftoppm` 렌더가 Pillow `exif_transpose`와 평균 차 1.4/255, 틀린 7방향은 모두 36 이상 |
| **위치정보는 PDF에 없음** | [jpegmeta](../jpegmeta)로 EXIF(GPS)·XMP·IPTC·주석·사진 뒤의 보조 사진과 움직이는 사진 영상을 그림 데이터를 건드리지 않고 빼고 넣음. PNG는 화소 데이터만 들어감 | PDF 어디에도 `Exif\0\0`·`<x:xmpmeta`·GPS 없음, 아이폰식 보조 사진 GPS·XMP에만 있는 GPS·움직이는 사진 위치까지 |
| **n MB 이하** | 먼저 원본 그대로 만들어 보고, 넘으면 사진마다 화소 수에 비례해 몫을 나눠 긴 변과 JPEG 품질을 줄여 다시 저장. 1 MB = 1,000,000바이트 | Playwright: 2400×3200 사진 3장(약 6 MB)이 1 MB 아래로, 상한 안이면 원본 그대로 |
| **표준 판독기에서 열림** | 고전 xref 표, 필요한 객체만, `/Info` 없음 | pypdf(strict)·`pdfinfo`·`pdfimages`·`pdftotext`·`pdftoppm` |

## 화면 (apps/img2pdf)

사진 놓기(여러 장, 붙여넣기) → 카드에서 순서 끌기·◀▶, ⟲⟳ 회전, ✂ 자르기(네 귀퉁이를 따로 맞추면 비스듬히
찍은 문서를 원근 보정해 반듯하게 폄) → 용지(A4·레터·사진 크기 그대로)·여백·컬러/흑백·용량 상한 → 쪽 미리보기 → PDF 받기.

카드마다 "원본 그대로" 또는 "다시 저장"(이유: WebP·GIF·BMP, 투명 PNG는 흰 바탕에 얹어 무손실 PNG로,
자른 사진은 잘린 부분이 파일에 남지 않도록, 흑백, 용량 상한)과 "위치정보 뺌"이 붙습니다.
아이폰 HEIC는 크롬·엣지가 열지 못하므로 아이폰 설정(카메라 → 포맷 → 높은 호환성, 사진 → Mac 또는 PC로 전송 → 자동)을 안내합니다.
사파리는 HEIC를 열 수 있어 그대로 넣습니다.

## CLI

```text
img2pdf IMAGE... -o OUT.pdf [--paper a4|letter|original] [--margin MM]
        [--fit contain|cover] [--orient auto|portrait|landscape]
        [--turn N=Q]... [--ignore-exif] [--json]
img2pdf inspect IMAGE...
```

WebP·HEIC·투명 PNG처럼 그대로 넣을 수 없는 파일은 이유와 함께 거절합니다(웹 화면은 브라우저에서 변환합니다).
`--json`과 `inspect`는 [CLI.md](../../CLI.md)의 모양으로 한 줄에 `input`, `ok`, `findings`(지운 위치정보, 그대로 넣을 수 없는
이유 `img2pdf/alpha` 등)를 먼저 쓰고 그 뒤에 쪽마다의 내용(또는 파일 정보)을 씁니다. 거절된 그림도 `--json`이면 `ok: false` 한 줄을 씁니다.

## 구조

- `src/pdfpages.rs`: **pdfpages(R5-02) 엔진의 가짜 구현**. 엔진이 병합되기 전 API 계약대로
  `images_to_pdf(&[Image], &ImageOpts)`와 `probe`를 구현했습니다. `Image { data, orientation (EXIF 1~8), dpi }`,
  `ImageOpts { paper, margin, fit, orient }` 모양은 R5-02 스레드와 합의했습니다. 엔진이 병합되면 이 파일이
  엔진을 부르는 얇은 어댑터가 되고 다른 파일은 바뀌지 않습니다(PDF 문법은 이 파일에만 있음).
  Adobe CMYK JPEG은 `/Decode [1 0 1 0 1 0 1 0]`을 붙입니다(5회차 P14 함정).
- `src/lib.rs`: 제품 연산 `inspect`(형식·방향·위치정보·그대로 넣을 수 있는지), `build`(메타데이터 제거 → 방향 합성 → PDF),
  `png`(캔버스 RGBA → 흰 바탕 합성, 회색이면 1채널, 줄마다 필터 선택, [zipkit](../zipkit) deflate).
- `src/wasm.rs`: `mem_alloc`·`mem_free`·`op_inspect`·`op_build`·`op_png`(안올림 공통 WASM 규약).
- `src/main.rs`: CLI.

## 게이트

`make verify.img2pdf`(약 25초): 가짜 엔진 단위 시험, 골든 PDF 6건(`apps/img2pdf/tests/golden.json`) 바이트 일치(네이티브와
페이지에 든 WASM 둘 다), JPEG 픽스처마다 스트림 = jpegmeta로 벗긴 파일이고 그림 세그먼트 일치, 거절 이유, PNG 작성기 왕복,
잘리고 바뀐 파일 3,000여 개 무패닉, CLI, dist 두 판이 소스와 일치(같은 rustc면 엔진 바이트까지), 처리량 하한 60 MB/s(측정 약 350 MB/s).

`make verify-full.img2pdf`: + [research/img2pdf/oracle.py](../../research/img2pdf/oracle.py)(pypdf·poppler 독립 확인)와
Playwright e2e(위 표의 전부, 네트워크 요청 0건).

## 한계

- 결과 PDF는 쪽마다 사진 한 장입니다(한 쪽에 여러 장 배치는 없음).
- PNG의 ICC·감마는 PDF에 옮기지 않습니다(`/DeviceRGB`). JPEG의 ICC는 파일 안에 남지만 대부분의 PDF 뷰어는 쓰지 않습니다.
- 16비트 PNG는 그대로 넣습니다(PDF 1.5+). pypdf의 그림 보기는 16비트를 8비트로 잘못 읽지만 poppler는 바르게 그립니다.
- 브라우저가 디코드하지 못하는 형식(크롬의 HEIC)은 넣을 수 없습니다.
