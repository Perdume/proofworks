# 도장·서명 배경 제거 (stampcut)

견적서·계약서에 넣을 도장이나 서명을 투명 PNG로 만드는 도구입니다. 도장을 찍은 종이를 스캔하거나 휴대폰으로 찍어 놓으면,
종이와 그림자는 투명하게 지우고 잉크만 남겨서, 정한 크기(mm)와 해상도(DPI)의 PNG로 줍니다. **안올림**(파일을 올리지 않는 사무 도구)
묶음의 하나로, HTML 파일 하나를 더블클릭하면 인터넷 없이 동작하고 그림은 그 컴퓨터 밖으로 나가지 않습니다. 도장 그림은 위조에
쓰일 수 있어 배경 제거 사이트에 올리기 꺼려지는 그림이라, 올리지 않는 것이 이 도구의 핵심입니다.

> **[stampcut.html 내려받기](https://github.com/Perdume/proofworks/raw/main/apps/stampcut/dist/stampcut.html)** (약 370 KB, 설치 없음)

## 쓰는 법 (개발자가 아니어도 돼요)

1. 위 링크로 `stampcut.html`을 받아 더블클릭합니다. Chrome, Edge, 웨일, Safari, Firefox에서 열립니다. 인터넷이 끊겨 있어도 됩니다.
2. 도장·서명 사진(JPG, PNG, WebP 등)을 칸에 끌어 놓거나 **사진 고르기**를 누릅니다. 복사한 그림을 Ctrl+V로 붙여 넣어도 됩니다.
   여러 장을 한꺼번에 놓으면 같은 설정으로 한 번에 만듭니다.
3. **잉크만 남겼어요** 칸에서 결과를 봅니다. 체크무늬가 투명한 곳입니다(흰 종이, 어두운 바탕으로도 볼 수 있어요).
   - **남길 잉크 색**: 자동으로 고르지만, 빨강(인주)·파랑·검정을 직접 고르거나 **그림에서 고르기**로 원본의 잉크를 눌러 정할 수 있습니다.
     인쇄된 글자 위에 찍힌 빨간 도장은 빨강을 고르면 검은 글자는 빠집니다.
   - **남길 잉크 범위**: 옅게 찍힌 부분이 지워지면 왼쪽으로, 종이 얼룩이 남으면 오른쪽으로 옮깁니다. **자동으로**를 누르면 되돌아갑니다.
   - **가장자리 부드럽게**, **잉크 색 통일**(인주 빨강·파랑·검정·고른 색), **그림자·조명 얼룩 고르게**.
   - **회전과 범위**: 90° 단추와 기울기 막대로 바로 세우고, 원본 위를 끌어서 쓸 범위를 정합니다(다른 글자나 도장을 뺄 때).
4. **크기**를 정합니다. 둥근 도장은 지름, 서명은 가로 길이를 mm로 넣습니다(개인 도장 12~18mm, 법인 도장 18~24mm쯤).
   스캐너가 해상도를 기록한 파일이면 **원본 크기 그대로**로 실제 크기를 지킬 수 있습니다. 해상도는 인쇄용 300 DPI를 권합니다.
5. **PNG 받기**(여러 장이면 **모두 ZIP으로 받기**). 한글·워드에 넣은 뒤 그림 크기를 '원래 크기'로 두면 정한 mm로 들어갑니다.

## 어떻게 동작하나

| 단계 | 무엇을 | 어디서 |
|---|---|---|
| 읽기 | 파일 형식, 스캔 DPI, HEIC 판별 | jpegmeta |
| 디코딩 | JPEG·PNG·WebP → 픽셀 (EXIF 회전 반영) | 브라우저 (`createImageBitmap`) |
| 잉크 추출 | 종이 색 추정과 조명 보정, 잉크 색 추정, 종이–잉크 선 위의 섞인 정도(알파), Otsu 자동 문턱, 부드러운 경계, 잡티 제거, 가장자리 색 되살리기 | inkmask (R3-10) — 병합 전까지 같은 API의 대역 `src/inkmask_fake.rs` |
| 자르기·회전·크기 | 잉크에 딱 맞춰 자르고, 임의 각도 회전(쌍선형), mm × DPI / 25.4 픽셀로 맞춤(줄일 땐 면적 평균, 키울 땐 쌍선형). 모두 투명도를 곱한 색으로 계산해 가장자리가 번지지 않음 | stampcut |
| PNG | RGBA 8비트, 줄마다 필터 고르기, DEFLATE(zipkit), `pHYs`에 DPI(jpegmeta `set_dpi`). 그 밖의 메타데이터 없음 | stampcut |
| ZIP | 여러 장을 한 파일로 (저장 방식, 한글 이름 UTF-8) | zipkit |

PNG를 브라우저 캔버스(`toBlob`)가 아니라 엔진이 직접 만드는 이유: 캔버스는 색을 투명도와 곱해서 저장하므로 반투명한 가장자리의 색이
깎이고, 브라우저마다 바이트가 다릅니다. 엔진이 만들면 화면에서 받은 파일과 CLI가 만든 파일이 바이트까지 같아서, 아래 게이트가
"브라우저에서 받은 PNG의 알파 마스크 = 엔진의 결과"를 그대로 확인할 수 있습니다.

## 검증 (`make verify.stampcut`, `make verify-full.stampcut`)

- `apps/stampcut/tests/cases.json`의 6가지 경우(합성 도장·서명 4장: 300 DPI 스캔 둥근 도장, 인쇄 글자 위 사각 도장 사진, 파란 서명 스캔,
  기울어진 검은 서명 사진; 크기 지정·원본 크기·자르기·회전·문턱·색 통일)가 네이티브, WASM(페이지에 든 것과 새로 빌드한 것), CLI,
  그리고 Chromium에서 화면을 조작해 받은 파일까지 모두 `tests/expected/*.png`와 **바이트 단위로 같음**. 긴 변 = round(mm × DPI / 25.4),
  `pHYs` = DPI, 청크는 IHDR·pHYs·IDAT·IEND뿐.
- 잉크 마스크와 합성 정답의 IoU(알파 ≥ 128): 둥근 도장 0.969, 파란 서명 0.993, 검은 서명 0.982, 인쇄 글자 위 사각 도장 0.697
  (도장의 3분의 1이 검은 인쇄 위에 있고, 토너 위의 인주는 검게 보여 어떤 엔진도 구별하지 못함). 하한을 `cases.json`에 기록.
- 무작위 그림·설정 300개에서 트랩 없음, 같은 입력은 같은 바이트. 12메가픽셀 사진 내보내기 약 0.7초, 1.5메가픽셀 미리보기 약 0.1초(Node WASM).
- 브라우저: 엔진은 Web Worker에서, 네트워크 요청 0건, 콘솔 오류 0건. 아티팩트 뷰어의 저장 경로도 같은 바이트.

## CLI

```sh
stampcut 도장스캔.png --mm 24 --dpi 300 -o 도장.png    # 지름 24mm, 300 DPI → 283 × 283 픽셀
stampcut 서명.png --ink blue --recolor '#1f3a93' --rotate -3 --mm 40 --dpi 300
stampcut 스캔.png                                       # 크기 그대로, 스캔의 DPI 유지 (→ 스캔.stamp.png)
stampcut inspect 사진.jpg                                # 형식, 크기, DPI, 방향
```

입력은 PNG입니다(JPEG는 웹 페이지가 읽습니다). `--help`에 모든 옵션이 있습니다.

## WASM 호출 (`op_*`, 공통 규약 `[u32 LE JSON 길이][JSON][바이트]`)

| op | 입력 | 결과 |
|---|---|---|
| `inspect` | 파일 바이트 | `{format, width, height, dpi, orientation, heic}` |
| `preview` | RGBA 픽셀 + 옵션 | 회전한 전체 틀의 RGBA(자르기·크기 조절 없음), `trim_box` |
| `export` | RGBA 픽셀 + 옵션 | PNG 바이트, `{width, height, dpi, mm_width, mm_height, ink, paper, threshold, auto_threshold, ink_pixels, bbox, ...}` |
| `zip` | `[u32 이름 길이][이름][u32 길이][데이터]…` | ZIP 바이트 |

옵션(JSON): `width`, `height`(필수), `ink`(`auto`·`red`·`blue`·`black`·`#rrggbb`), `threshold`(0..255, 없으면 자동), `softness`(0..100, 기본 35),
`flatten`(기본 true), `min_speck`, `recolor`(`#rrggbb`), `crop`(`[x, y, w, h]`), `rotate`(도, 시계 방향), `trim`(기본 true), `size_mm`(긴 변, `dpi` 필요), `dpi`.

## inkmask로 바꾸기

inkmask(R3-10)가 병합되면 `Cargo.toml`에 `inkmask = { path = "../inkmask" }`를 넣고 `src/lib.rs`의 `#[path = "inkmask_fake.rs"] pub mod engine;`을
`pub use inkmask as engine;`으로 바꾼 뒤 `STAMPCUT_BLESS=1 cargo test -p stampcut --test golden`으로 기대 PNG를 다시 기록하고
`python3 apps/stampcut/build.py`로 dist를 다시 만듭니다. 대역이 따르는 API: `extract(width, height, rgba, &Options) -> Result<Output, Error>`,
`Options { ink: Ink, threshold: Option<u8>, softness: u8, flatten: bool, min_speck: Option<u32>, recolor: Option<[u8; 3]> }`,
`Output { width, height, rgba, ink, paper, threshold, auto_threshold, bbox, ink_pixels }`, `Error { BadSize, TooLarge }`, `MAX_PIXELS`.
