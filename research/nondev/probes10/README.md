# 10회차 프로브: 설문 결과 정리, 희망 배정, "가렸는데 정말 가려졌나"(사진·PDF)

모두 이 환경에 이미 있는 것만 쓴다(Python 3.13 + pandas·Pillow·numpy·pypdf·reportlab, ImageMagick 6, LibreOffice, poppler, 저장소의 `satkit` CLI).
스크립트 폴더와 결과 폴더를 나눠 `python3 -I`로 돌린다.

```sh
S=/tmp/p10 && mkdir -p $S && export LANG=C.UTF-8 LC_ALL=C.UTF-8
python3 -I <repo>/research/nondev/probes10/p30_survey.py $S/sv                      # 설문 30개 생성·분석, pandas와 대조
cargo build --release -p satkit                                                      # 저장소 루트에서
python3 -I <repo>/research/nondev/probes10/p31_alloc.py <repo>/target/release/satkit $S/al
POLICY="1지망 최대" python3 -I <repo>/research/nondev/probes10/p31_alloc.py <repo>/target/release/satkit $S/al
python3 -I <repo>/research/nondev/probes10/p32_imgmask.py $S/im 100                 # 100장, 약 95초
sh <repo>/research/nondev/probes9/fetch_fx.sh $S/dl                                  # 공개 한컴 PDF 3개, 저장소에는 넣지 않음
python3 -I <repo>/research/nondev/probes9/mk9.py $S/fx                               # 합성 사무 PDF 7개
python3 -I <repo>/research/nondev/probes10/p33_pdfcover.py $S/pdf $S/dl,$S/fx
```

- `p30_survey.py`: 구글 설문지 CSV 내보내기 모양(타임스탬프 `2026. 3. 5 오후 2:07:33`, 체크박스는 보기 순서대로 `", "`로 이음, 그리드는 `질문 [행]` 열)의 합성 설문 30개를 만든다. 문항 유형 8가지를 값 모양으로 추정하고, 체크박스 응답을 쉼표로 자르는 방식과 보기 목록을 배워서 자르는 방식(괄호가 안 닫힌 조각, 끝에 오지 않고 늘 같은 조각이 뒤따르는 조각은 붙임)을 비교한다. 빈도·5점 평균은 pandas로 따로 계산해 맞춰 본다. 정답 보기 목록은 채점에만 쓴다.
- `p31_alloc.py`: 학생마다 1~3지망, 동아리마다 정원. 최소 비용 흐름(포텐셜 + 다익스트라)으로 사전식 정책을 푼다. 정책은 두 가지다. `미배정 최소`(기본)는 미배정 → 1지망 → 2지망 순, `1지망 최대`(`POLICY` 환경 변수)는 1지망 → 1+2지망 → 배정 수 순이다. 작은 사례 12개는 헝가리안(따로 짠 정답)과 satkit MaxSAT(WCNF, 정원은 Sinz 순차 카운터) 두 오라클로 최적값을 맞춘다. 큰 사례는 학교에서 흔한 "1지망 추첨 뒤 남은 자리에 2지망"(보스턴 방식)과 추첨 순서대로 고르기(RSD) 20번 평균과 비교한다.
- `p32_imgmask.py`: 신분증 모양 그림(856×540, 무늬 종이 + 잡음)의 주민번호 뒷자리를 불투명 검정·반투명 80/90/95/98%·모자이크 8/12/16px·흐림 3/6px으로 가리고 JPEG 품질 85로 저장한다. 그다음 공격자처럼 되살린다. 글꼴과 자리를 안다고 놓고, 후보 숫자를 같은 처리로 그려 상관을 비교하는 좌표 하강(3바퀴)이다. 옛 EXIF 썸네일(160·320px)이 남은 경우도 같은 방법으로 되살린다. 그 밖에 확인하는 것: 검사기 문턱(상자 안 밝기 흩어짐)을 품질 50~95에서 잰다. 실제 도구(ImageMagick `-draw`, Pillow의 흔한 저장 코드 세 가지)가 가리기 전 썸네일을 남기는지 본다. PNG를 덮어쓰고 자르지 않은 경우(aCropalypse 모양)도 본다.
- `p33_pdfcover.py`: 잘못된 PDF 가리기 9가지를 reportlab·pypdf·LibreOffice로 만든다.
  - 검정 사각형, 흰 사각형, 반투명 검정
  - 채운 사각형 주석
  - 적용 안 한 Redact 주석
  - 스캔 그림 위 사각형
  - 그림은 가렸는데 OCR 글자층이 남은 것
  - 증분 저장으로 덧붙인 가린 판
  - LibreOffice에서 글 위에 검은 도형을 얹고 PDF로 내보낸 것(`lo_shape_over_text.fodt`)

  바르게 가린 PDF 5가지도 만든다.
  - 글자를 지운 뒤 검정 사각형을 얹은 것
  - 형광펜 주석
  - 그림 픽셀을 가린 것
  - 그림 픽셀을 가리고 그 위에 사각형을 얹은 것
  - 칸 배경을 먼저 칠한 표

  검사기는 9회차 P26 내용 스트림 해석기(`../probes9/p26_pdftext.py`)를 넓혀 다음을 기록한다.
  - 칠하기 순서, 채움 불투명도·혼합 방식·무채색 여부
  - 자르기 영역: `W`/`W*` 경로와 글자 모양 자르기(Tr 4~7)
  - 글자 그리기 방식(Tr 3 = 보이지 않음), 그림 자리
  - 주석, `%%EOF`로 나뉜 이전 판

  공격자 쪽에서는 pypdf로 글자·그림을 실제로 꺼내 보고 "샌다"를 확인한다. 실제 PDF에서는 경보를 종류별 건수만 찍는다. 어느 파일 몇 쪽인지는 내지 않는다.
- `lo_shape_over_text.fodt`: P33이 LibreOffice로 PDF를 만드는 평문 ODF 문서(주민번호 위에 검은 사각형 도형).
