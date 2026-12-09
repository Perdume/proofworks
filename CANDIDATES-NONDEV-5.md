# CANDIDATES-NONDEV-5 — 5회차: 도구 5개, 작업 7개

2026-12-09. 4회차(`CANDIDATES-NONDEV-4.md`)에 이어 분야 제한 없이 골랐다. 이번 회차는 4회차에서 미룬 **시험 감독 배정**(같은 SAT 엔진)과 **카카오톡 대화 정리**,
그리고 검색 수요가 가장 큰 **PDF 합치기·사진 → PDF**를 다룬다. 공통 규칙은 `CANDIDATES-NONDEV.md` §5. 실측은 `research/nondev/probes5/`.

## 결론

| 순위 | 제품 | 누구의 어떤 문제 | 경쟁이 비워 둔 자리 | 근거·실측 |
|---|---|---|---|---|
| 1 | **카톡 대화 정리** | 단톡방 대화를 학교폭력·직장 내 괴롭힘·분쟁 증거로 정리하거나, 오래된 대화를 사람·기간·낱말로 찾음 | 톡랭크·채팅분석기 같은 앱은 **참여도 분석**만 하고 증거용 정리(원래 줄 번호, 원본 해시, 거르기 후 인쇄)는 없음. 대화 파일은 가장 사적인 자료라 업로드가 꺼림칙 | P15: 형식을 데이터 표로 둔 판독기가 합성 대화 2만 건을 세 형식 모두 0건 오류, 39~54MB/s(파이썬). **형식이 모호함**을 실측: 메시지 안에 대화를 붙여 넣으면 진짜 메시지와 구별 불가(1% → 가짜 225건) |
| 2 | **시험 감독 배정** | 중·고등학교 교무부가 정기고사마다 교사별 감독을 엑셀로 손 배정 | 크몽에 맞춤 프로그램 의뢰가 팔림(맞춤 제작은 학교 규칙이 바뀌면 다시 의뢰). 교사 사정(감면·제외 날짜)은 밖에 낼 정보가 아님 | 4회차 satkit(SAT·MaxSAT·DRAT) 재사용. 불가능하면 충돌 조건을 사람 말로 |
| 3 | **PDF 합치기·나누기** | 계약서·증빙 PDF를 합치고 나누는 사무직·학생 | iLovePDF·Smallpdf는 업로드형, 알PDF·WPS는 설치형. BentoPDF처럼 브라우저 안에서 도는 도구도 있지만(AGPL, 웹사이트) **망분리 업무망에선 웹사이트 자체에 못 감**. 단일 HTML 한 개는 망연계로 들여갈 수 있음 | P14 쓰기 쪽 확인. poppler `pdfunite`·`pdfseparate`를 오라클로 쓸 수 있음 |
| 4 | **사진·스캔 → PDF** | 서류 제출(학교·관공서·보험 청구)에 "사진 여러 장을 PDF 하나로, n MB 이하" | 웹 변환기는 업로드형인데 사진 속이 신분증·진단서 | P14: JPEG(RGB·그레이·CMYK)·PNG를 **재인코딩 없이** 넣은 PDF에서 pypdf가 꺼낸 바이트가 원본과 4/4 일치, poppler 렌더 정상 |
| 5 | **사진 정리** | 휴대폰·카메라 사진을 PC에 모으면 `IMG_1234.jpg`가 섞이고 같은 사진이 여러 벌 | 데스크톱 정리 프로그램은 설치형, 클라우드 앨범은 업로드형 | 2회차 jpegmeta(EXIF) 재사용, dHash로 거의 같은 사진 묶기 |

다음 회차 후보로 남긴 것: 면접 일정 짜기(같은 SAT 엔진), 대진표(무료 도구가 많아 순위 낮음).

## 레드팀 메모

- **PDF 경쟁이 생각보다 촘촘하다.** 브라우저 안에서 처리하는 오픈소스(BentoPDF, AGPL-3.0)가 이미 있고 미국 공공기관·대학이 자체 호스팅한다. 그래서 차별점을 "업로드 없음"이 아니라
  **단일 HTML 파일(호스팅 없음, 망분리 업무망 반입 가능), 한국어, MIT/Apache 라이선스, 작은 크기**로 좁혔고 순위를 3·4위로 내렸다. 렌더러는 만들지 않는다(쪽 카드만, 결과는 브라우저 내장 PDF 보기로 확인).
- **카톡 내보내기는 형식이 바뀐다.** OS(PC·안드로이드·아이폰)와 언어 설정, 앱 버전마다 다르다. 형식을 엔진 안 데이터 표로 두고 SPEC.md에 출처를 단다. 실제 대화는 개인정보라 저장소엔 합성 픽스처만.
- **카톡 형식은 모호하다**(P15). 이스케이프가 없어 붙여 넣은 대화 줄이 진짜 메시지로 읽힌다. 증거용 도구가 이를 조용히 고르면 위험하므로 엔진은 의심 표시(`doubt`)만 하고 앱은 증거 받기에 그 표시와 원래 줄 번호를 남긴다. 법적 효력에 대한 단정은 하지 않는다.
- **감독 배정 모델은 작다.** 교사 60명 × 시험 칸 수십 개 수준이라 4회차 근무표보다 훨씬 작다. 엔진끼리 의존할 수 없으므로 모델(→ WCNF)은 제품 크레이트 안 모듈로 두고 satkit으로 푼다.
- **사진 → PDF의 함정**(P14): Adobe CMYK JPEG은 값이 반전돼 저장된다. `/Decode [1 0 1 0 1 0 1 0]` 없이 넣으면 거의 검정으로 그려진다. 엔진이 APP14 표지를 보고 붙여야 한다.
- 이미 있는 크레이트와 겹치지 않는다: `crates/`에 proctor·pdfpages·pdfmerge·img2pdf·kakaolog·chatlog·photosort 이름이 없고 같은 이름의 원격 브랜치도 없다(2026-12-09 확인).

## 실측 (research/nondev/probes5/)

| 프로브 | 결과 |
|---|---|
| P14 `p14_pdfpass.py` | 손으로 짠 PDF(고전 xref)에 JPEG 3종(RGB·그레이·CMYK, DCTDecode)과 PNG(IDAT를 Flate + Predictor 15) 4쪽, 27,676바이트, 24ms. pypdf로 꺼낸 이미지 스트림이 원본 바이트와 **4/4 일치**, `pdfinfo` 4쪽, `pdftoppm` 렌더 정상. CMYK 쪽 가운데 색: `/Decode` 있으면 (209,198,186) 기대값과 일치, 없으면 (8,9,10) |
| P14 덧붙임 | LibreOffice headless와 pypdf는 **고전 xref 표**로 저장한다(xref 스트림·객체 스트림 없음) → 그런 픽스처는 손으로 만든다. 이 환경엔 poppler `pdfunite`·`pdfseparate`가 있고 qpdf·mutool·Ghostscript·pikepdf는 없다 |
| P15 `p15_kakao.py` | 합성 대화 2만 건(이름에 공백·대괄호·쌍점·이모지, 자정·정오, 여러 줄 메시지, 메시지 안의 `[오후 3:04]` 흉내)을 PC·안드로이드·아이폰 형식으로 쓰고 다시 판독: 세 형식 모두 **불일치 0**, 39.0 / 54.1 / 42.2 MB/s(파이썬 정규식) |
| P15 모호성 | 메시지 1%에 같은 형식의 대화 한 줄을 붙여 넣으면 세 형식 모두 2만 건이 20,225건으로 읽힘(**가짜 메시지 225건**). 바이트만으로는 구별할 수 없음 |

## 작업 7개와 순서

| 작업 | 크레이트 | 종류 | 기다리는 것 |
|---|---|---|---|
| R5-01 | `proctor` + `apps/proctor` | 앱: 시험 감독 배정(모델은 크레이트 안 모듈) | R4-01 satkit, R2-01 xlsxread, 1회차 ooxml (선택 R4-05 icskit) |
| R5-02 | `pdfpages` | 엔진: PDF 쪽 합치기·나누기·회전, 사진 → PDF | 없음 |
| R5-03 | `pdfmerge` + `apps/pdfmerge` | 앱: PDF 합치기·나누기 | R5-02, zipkit |
| R5-04 | `img2pdf` + `apps/img2pdf` | 앱: 사진·스캔 → PDF | R5-02, R2-11 jpegmeta |
| R5-05 | `kakaolog` | 엔진: 카톡 내보내기 판독(의심 표시 포함) | 없음 |
| R5-06 | `chatlog` + `apps/chatlog` | 앱: 카톡 대화 정리·증거 받기 | R5-05, 1회차 ooxml (선택 kpii, SHA-256) |
| R5-07 | `photosort` + `apps/photosort` | 앱: 찍은 날짜로 이름 바꾸기·중복 찾기 | R2-11 jpegmeta(찍은 시각·기종 노출 요청), zipkit |

앱 작업은 엔진이 병합되기 전엔 API 계약대로 가짜 구현으로 화면과 흐름을 먼저 만든다(1회차 §5와 같음). 브리프 원문은 프로젝트 파일 `nondev/briefs5/`.

## 출처

- 시험 감독 배정 의뢰: https://kmong.com/gig/755230 , https://kmong.com/gig/839912
- PDF 도구: https://www.ilovepdf.com/ko/merge_pdf , https://smallpdf.com/kr/merge-pdf , https://www.wps.com/feature/ko-KR/merge-pdf/ , BentoPDF https://itsfoss.com/bentopdf/ , https://github.com/fivor/bentopdf , https://pdf.aap.cornell.edu/
- 망분리: https://byline.network/2026/04/13-653/ , https://www.samsungsds.com/kr/techreport/cloud-migration-for-public-sector.html
- 카톡 내보내기 안내: https://www.samsungsvc.co.kr/solution/37959
- 대화 분석 앱: 톡랭크 https://apps.apple.com/vc/app/%ED%86%A1%EB%9E%AD%ED%81%AC-%EC%B9%B4%EC%B9%B4%EC%98%A4%ED%86%A1-%EB%9D%BC%EC%9D%B8-%EC%B1%84%ED%8C%85-%EB%B6%84%EC%84%9D/id6740486321 , 채팅분석기 https://apps.apple.com/kr/app/%EC%B1%84%ED%8C%85%EB%B6%84%EC%84%9D%EA%B8%B0-%EC%B9%B4%ED%86%A1-%EC%98%A4%ED%94%88%EC%B1%84%ED%8C%85-%EB%8C%80%ED%99%94-%EB%B6%84%EC%84%9D/id6740915066
- PDF 표준 필터(DCTDecode의 `/Decode`, Predictor 15): ISO 32000-1 §7.4.4, §7.4.8, §8.9.5.2
