# photosort · 사진 정리

휴대폰·카메라·카톡·캡처에서 모인 사진과 동영상을 **찍은 시각으로 이름 짓고 연/월 폴더로 나누고, 똑같은 파일과
비슷한 사진을 골라내** 정리된 사본을 ZIP 하나로 주는 안올림 제품입니다. 원본은 읽기만 하고 고치지 않습니다.
사진은 어디에도 올라가지 않습니다.

- **오프라인 HTML 한 파일**: [`apps/photosort/dist/photosort.html`](../../apps/photosort/dist/photosort.html)
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/photosort/dist/photosort.html), 약 490 KB).
  내려받아 더블클릭하면 인터넷 없이 동작하고, 외부 주소가 하나도 없으며 CSP가 모든 네트워크 요청을 막습니다.
  크롬·엣지에서는 ZIP 대신 고른 폴더에 바로 쓸 수도 있습니다(File System Access).
- **CLI**: `photosort zip ~/사진/백업 -o 정리.zip`, 미리 보기는 `photosort plan ~/사진/백업`.

## 무엇을 보장하나

| 약속 | 어떻게 | 게이트 |
|---|---|---|
| **찍은 시각**을 가장 믿을 만한 곳에서 | EXIF(DateTimeOriginal → Digitized → DateTime, 짝인 OffsetTime·SubSecTime까지; [jpegmeta](../jpegmeta)가 JPEG·PNG·WebP·HEIC에서 읽음) → XMP 날짜 → 동영상 QuickTime `creationdate`(아이폰, 현지 시각과 시간대) → `©day` → `mvhd`(UTC) → 파일 이름(KakaoTalk_, Screenshot_, 맥 `스크린샷 … 오후 3.04.05`, 윈도·삼성·픽셀 PXL_은 UTC) → 수정한 시각. 화면과 목록에 근거를 함께 보여 줌 | 픽스처 18개의 시각과 근거가 `golden.json`대로(네이티브·WASM·브라우저), Pillow EXIF·ffprobe·정규식으로 독립 확인 |
| **이름**: `2026-03-02_143015.jpg` | 현지 시각으로 이름, 같은 초면 밀리초 → 근거 → 원래 경로 순으로 `_2`, `_3`. 한 폴더에서 이름 줄기가 같은 파일(라이브 포토 HEIC+MOV, RAW+JPEG)은 같은 이름을 나눠 씀. 시각이 없으면 `날짜 모름/` 아래 원래 이름 | 세 가지 옵션 사례의 이름 전부가 골든대로, 파일 순서를 섞어도 같은 계획 |
| **폴더** | 없음 / 연 / 연·월(기본, `2026/03/`) / 연·월·일 | 골든 사례 |
| **똑같은 파일**은 정확히 | 크기 + SHA-256이 같은 파일만 한 묶음, 기본으로 하나만 복사(목록에는 모두) | hashlib과 일치, 다른 파일은 결코 같은 묶음이 아님 |
| **비슷한 사진**은 다시 재현되게 | 브라우저가 EXIF 방향대로 72×72 회색으로 줄인 그림의 dHash(9×8 칸 밝기 비교 64비트). 밝기 차가 작은 칸 쌍은 "확실치 않음"으로 표시해 두 그림 모두 확실한 비트로만 64칸 척도로 셈(디코더가 달라도 흔들리지 않게). 네 방향을 비교하되 돌려야 맞으면 4비트 벌점. 기준(기본 7비트, 4·7·12 선택) 안이면 묶고, 사용자가 남길 것을 고름(추천: 화소 수 → 파일 크기) | 크롬 디코딩과 Pillow 디코딩의 dHash가 픽스처 14장 모두 같음, 사본은 4비트 이내·다른 사진은 15비트 이상, 무작위 4,000쌍에서 빠른 판정 = 거리 판정 |
| **ZIP이 그대로 열림** | 압축 없이(stored) UTF-8 이름, DOS 시각 = 찍은 현지 시각, UT 확장 = UTC, 4 GB·65,535개를 넘으면 ZIP64. 페이지는 엔진이 만든 머리말 사이에 원본 `File`을 끼워 `Blob`으로 엮어 큰 동영상도 메모리에 다 올리지 않음. `정리 목록.csv`(원본, 새 이름, 시각, 근거, 기종, 크기, SHA-256, 결과, 비슷한 묶음; 엑셀용 BOM, 수식 주입 방지) | zipkit·Python zipfile·작은 JS 판독기로 다시 읽어 원본 바이트 일치, 페이지 ZIP = 네이티브 ZIP = CLI ZIP 바이트 일치 |
| **큰 동영상도 빨리** | 64 MB가 넘는 파일은 앞 1 MB와 엔진이 요청한 범위만 읽음(`moov`가 끝에 있는 아이폰 MOV도 세 번) | 범위 읽기 결과 = 통째 읽기 결과(모든 픽스처, 512바이트 머리로도), 상자 경계 모든 잘림에 패닉 없음 |
| **네트워크 0** | 외부 주소 없음, 단독판은 CSP | Playwright가 요청 0건과 콘솔 오류 0건 확인 |

## 화면 (apps/photosort)

폴더 놓기(또는 폴더·파일 고르기, 예시 앨범) → 읽는 동안 진행 막대 → **정리 계획** 표(원본, 새 이름, 찍은 시각과 근거,
기종, 결과; "추정한 것만"·"빠진 것만" 거르기) → 폴더 나누기·똑같은 파일·비슷한 사진 기준 바꾸기(바로 다시 계획) →
**중복 고르기**(똑같은 파일 묶음은 체크로, 비슷한 사진 묶음은 미리보기 카드와 "추천만 넣기"·"모두 넣기") →
**저장**(ZIP 이름, ZIP 받기 또는 폴더에 바로 쓰기; 같은 이름이 있으면 덮어쓰지 않고 건너뜀).
시각은 이 컴퓨터의 시간대로 셉니다(UTC로 적힌 동영상 `mvhd`와 PXL_ 이름, 시간대 없는 수정 시각).

## CLI

```text
photosort scan [--zone +HH:MM] PATH...
photosort plan [--folders flat|year|month|day] [--keep-identical] [--zone +HH:MM] [--json] PATH...
photosort zip  [--folders ...] [--keep-identical] [--zone +HH:MM] PATH... -o OUT.zip
```

`scan`은 파일마다 JSON 한 줄(종류, 시각과 근거, 기종, SHA-256), `plan`은 어디로 가는지, `plan --json`은
[CLI.md](../../CLI.md)의 모양으로 `input`, `ok`, `findings` 뒤에 `files`(from, to, why, at, source), `identical`, `counts`를 씁니다.
`zip`은 페이지와 같은 ZIP을 씁니다(비슷한 사진 묶기는 화면에서만 합니다. 디코더가 없는 CLI는 똑같은 파일만 고릅니다).
시간대 기본값은 +09:00. 숨김 파일은 건너뜁니다. 종료 코드 0(성공), 2(사용법·읽기 오류).

## 구조

- `src/probe.rs`: 파일 하나의 종류와 시각 후보(사진 EXIF·XMP, 동영상, 이름, 수정 시각) 중 고르기(`decide`).
- `src/exif.rs`: jpegmeta가 읽은 `taken`/`make`/`model`(R2-11, PR 265로 병합)을 옮기고 XMP 날짜로 보충. TIFF 기반 RAW(DNG·NEF·ARW·CR2)는 직접 읽음.
- `src/bmff.rs`: ISO BMFF 상자를 범위 요청(`Need(off, len)`)으로 걷기, HEIF/동영상 판별, `mvhd`·QuickTime `keys`+`ilst`·`udta`.
- `src/fname.rs`: 파일 이름의 시각. `src/when.rs`: 달력 계산(1800~2999년), EXIF·ISO 8601 시각.
- `src/dhash.rs`: 확실한 비트 마스크가 있는 회전 대응 dHash와 거리. `src/plan.rs`: 이름·폴더·묶음·목록.
- `src/zipplan.rs`: 내용을 쥐지 않는 ZIP 머리말·중앙 디렉터리 작성(CRC는 [zipkit](../zipkit)).
- `src/sha256.rs`: FIPS 180-4 SHA-256(drawproof의 것을 옮김; drawproof가 이 모듈을 공개하지 않아 사본을 둠).
- `src/lib.rs`: 연산 `probe`·`hash`(조각으로 이어 계산)·`dhash`·`plan`·`zip`. `src/wasm.rs`: `mem_alloc`·`mem_free`·`op_*`.
- `src/main.rs`: CLI.

## 게이트

`make verify.photosort`(따뜻할 때 약 7초): 단위 시험, 픽스처 사진첩 대 `apps/photosort/tests/golden.json`
(시각·근거·세 옵션의 이름·묶음·여백·순서 무관·기본 ZIP의 SHA-256·CLI), wasm 빌드, dist 두 판이 소스와 일치(같은 rustc면 엔진 바이트까지),
Node로 페이지에 든 WASM과 새 빌드 둘 다(페이지의 파일 읽기 경로 그대로, ZIP 바이트 일치), 처리량 하한(해시 60 MB/s, 측정 약 180;
2만 장 계획 4초 미만, 측정 약 1.6초).

`make verify-full.photosort`: + [research/photosort/oracle.py](../../research/photosort/oracle.py)(hashlib·Pillow·ffprobe 독립 확인,
썸네일 표류 감시, CLI ZIP 검사)와 Playwright e2e(위 표의 전부, 크롬 자체 디코딩, 네트워크 요청 0건).

픽스처는 [research/photosort/make_fixtures.py](../../research/photosort/make_fixtures.py)가 만들고,
기대값은 `PHOTOSORT_BLESS=1 cargo test -p photosort --test golden`으로 다시 씁니다(차이를 검토할 것).

## 한계

- 크롬·엣지는 HEIC를 디코딩하지 못해 아이폰 HEIC는 비슷한 사진 비교에서 빠집니다(시각과 이름, 똑같은 파일은 그대로). 사파리는 됩니다.
- 비슷한 사진 비교는 모든 쌍을 봅니다. 2만 장에 약 1.6초, 5만 장이면 10초쯤 걸립니다.
- 수정한 시각은 복사·다운로드 과정에서 바뀌기 쉬워 마지막 수단이며, 그런 파일은 표에서 "추정"으로 표시됩니다.
- 원본 폴더를 정리하지는 않습니다(옮기기·지우기 없음). 정리된 사본을 따로 만듭니다.
- 64 MB 넘는 사진(파노라마 등)은 앞 64 MB에서 EXIF를 읽습니다.
