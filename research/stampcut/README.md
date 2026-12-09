# research/stampcut

`make_fixtures.py`: 게이트용 합성 도장·서명 4장과 정답 잉크 마스크(`*.truth.png`)를 만든다. 4배로 그려 줄여서 가장자리를 부드럽게 하고,
스캔·사진이 더하는 것(고르지 않은 인주, 종이 색과 결, 조명 기울기, 부드러운 그림자, 도장 밑 검은 인쇄 글자, 잡음)을 얹는다.
결과는 `apps/stampcut/tests/fixtures/`에 커밋되어 있다(numpy 난수 흐름은 버전에 따라 바뀔 수 있어 재실행 결과가 잡음만큼 다를 수 있음).

| 픽스처 | 크기 | 내용 | IoU (inkmask) |
|---|---|---|---|
| `seal-round-scan.png` | 400×340, pHYs 300 DPI | 둥근 빨간 도장, 바깥 지름 260 px = 22.0 mm, 약한 조명 | 0.937 |
| `seal-square-photo.png` (+ `.jpg`) | 520×420 | 사각 빨간 도장이 검은 인쇄 글자 위에, 조명 30% 기울기, 그림자, 잡음 | 0.693 (글자와 겹친 3분의 1은 구별 불가) |
| `sign-blue-scan.png` | 560×220, 200 DPI | 파란 서명 | 0.987 |
| `sign-black-photo.png` | 480×200 | 크림색 종이 위 검은 서명, 35% 조명 기울기, 그림자 | 0.951 |

`apps/stampcut/src/sample.jpg`(화면의 "예시 도장")는 `seal-round-scan.png`를 Pillow로 JPEG(품질 85, 300 DPI) 저장한 것.
