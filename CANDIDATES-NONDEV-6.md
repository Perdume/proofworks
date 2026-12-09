# CANDIDATES-NONDEV-6 — 6회차: 잠긴 파일과 옛 엑셀, 도구 4개, 작업 7개

2026-12-09. 5회차(`CANDIDATES-NONDEV-5.md`)에 이어 분야 제한 없이 골랐다. 이번 회차의 중심은 **잠긴 파일과 옛 엑셀**이다.
개인정보가 든 파일은 암호를 걸어 주고받는 것이 의무가 되어 가는데, 그 암호 zip과 암호 엑셀을 기본 도구로 못 연다. 은행·관공서는 아직 옛 `.xls`를 준다.
이 둘을 푸는 엔진 세 개 위에 급여명세서, 택배 주문서, 입금 대조 앱을 올린다. 공통 규칙은 `CANDIDATES-NONDEV.md` §5, 실측은 `research/nondev/probes6/`.

## 결론

| 순위 | 제품 | 누구의 어떤 문제 | 경쟁이 비워 둔 자리 | 근거·실측 |
|---|---|---|---|---|
| 1 | **파일 암호 열기·걸기** | 거래처·쇼핑몰이 보낸 AES 암호 zip이 윈도우 기본 압축 풀기·맥에서 안 열림, 엑셀 없는 컴퓨터에서 암호 엑셀을 못 엶, 보내기 전에 암호 거는 법을 모름 | 7-Zip·반디집은 설치형, iLovePDF 잠금 해제는 업로드형, 엑셀은 있어야 함. 캐시딜은 2026-02부터 개인정보 엑셀을 암호 없이 못 받게 하고 "7-Zip을 설치하라"고 안내 | P16: LibreOffice가 건 엑셀을 명세 구현으로 풀어 값 일치. P16b: 명세 구현으로 건 Agile 엑셀을 LibreOffice가 암호로 열고 틀린 암호는 거부. P17: AES zip 시험 파일 3개를 파이썬 zipfile은 못 열고 명세 구현은 HMAC까지 일치 |
| 2 | **급여명세서 나눠 보내기** | 작은 사업장이 급여 표를 사람별로 잘라 보냄. 동료 급여가 딸려 가거나 받는 사람이 어긋나는 사고 | 임금명세서 교부는 2021-11-19부터 의무(과태료 최대 500만 원). 고용노동부 무료 "임금 돋보기"는 계산·명세서까지이고 사람별 암호 파일·발송 점검은 없음(보도자료 기준). 크몽에 일괄 발송 시트가 팔림 | 사람별 오피스 암호(Agile)는 P16b로 확인. 만든 파일을 다시 풀어 남의 줄이 없는지 검사 |
| 3 | **주문서 → 택배 양식** | 작은 판매자가 쇼핑몰 주문 엑셀을 합쳐 택배 양식으로, 송장번호를 다시 쇼핑몰 양식으로 | 크몽 판매 프로그램 다수가 **윈도우 실행 파일(맥 불가)**이고 스마트스토어 주문 파일의 **암호를 먼저 풀어 다시 저장**하라고 함. 통합 관리 SaaS는 월 요금 | 암호 주문서 열기는 1위 엔진 재사용 |
| 4 | **입금 대조** | 총무·학원·작은 회사가 통장 거래내역과 명단을 눈으로 맞춤(`김철수(회비)`, `이영희3월`, 나눠 낸 돈) | 크몽에는 손 입력형 회비 장부 매크로, 은행 모임 통장 기능은 그 은행 계좌에서만 | P19: 은행이 주는 옛 `.xls`(BIFF8) 12,505칸을 명세 구현으로 읽어 불일치 0 |

엔진 세 개(`cfbkit` CFB 그릇, `lockkit` 암호, `xlslegacy` 옛 엑셀)는 기존 앱에도 이득이다. 엑셀 비교·합치기·양식 변환이 `.xls`와 암호 엑셀을 받을 수 있게 된다.

## 레드팀 메모

- **암호 도구의 이중 용도.** 이 엔진은 암호를 아는 사람이 열고 거는 일만 한다. 추측·사전 대입·무차별 대입·"암호 잊었을 때" 복구는 만들지 않는다. 여는 암호 없이 PDF 권한 제한(인쇄·복사 금지)을 벗기는 기능도 만들지 않는다. 브리프와 화면에 그대로 적었다.
- **손수 만든 암호 구현의 위험.** 새 암호 방식은 만들지 않는다. 표준(MS-OFFCRYPTO, WinZip AES, ISO 32000-2) 매개변수를 그대로 따른다. 난수는 브라우저 `crypto.getRandomValues`에서 받는다. 표준 시험 값(FIPS·RFC)과 남이 만든 구현(LibreOffice, poppler, pypdf, libarchive 시험 파일)으로 양방향 확인한다.
- **AES zip은 받는 쪽도 못 열 수 있다.** 걸기 화면은 오피스·PDF 암호를 먼저 권하고, zip은 "받는 사람에게 7-Zip·반디집이 필요할 수 있음"을 안내한다.
- **급여명세서는 계산기와 겨루지 않는다.** 임금 돋보기·더존 등에서 나온 표를 받아 나누고 잠그고 점검하는 단계만 맡는다.
- **택배·쇼핑몰 양식은 바뀐다.** 양식은 출처와 확인 날짜를 단 데이터 파일(`presets/*.toml`)로 두고, 확인이 안 되면 사용자 정의 짝짓기로 대신한다.
- **입금 대조는 근거가 가장 약하다(4위).** 틀린 짝이 가장 위험하므로 모든 짝에 이유를 붙이고, 후보가 여럿이면 "확인 필요"로 남긴다.
- **오라클 제약.** 방금 내려받은 파이썬 패키지(msoffcrypto-tool)를 설치해 실행하는 것은 자동 모드 분류기가 막았다. 이미 설치된 LibreOffice(UNO), pypdf·cryptography, poppler와 내려받은 시험 데이터 파일만으로 모든 방향을 확인할 수 있음을 실측으로 보였다.
- 이름 충돌 없음: `crates/`에 cfbkit·lockkit·xlslegacy·filelock·payslip·shipform·depositmatch가 없다(2026-12-09 main 기준). zipkit에는 `add_raw`와 `raw()`, 추가 필드 판독이 이미 있다. AES zip 쓰기에 필요한 추가 필드 설정과 암호 비트는 zipkit 스레드에 요청한다(R6-04 브리프).

## 실측 (research/nondev/probes6/)

| 프로브 | 결과 |
|---|---|
| P16 `p16_officecrypt.py` | LibreOffice(UNO)로 200명 급여 표에 암호 → CFB 통(`D0CF11E0`). 명세만 보고 짠 CFB 판독기 + 풀기로 열어 openpyxl 값이 원본과 **같음**, 틀린 암호는 zip 머리가 안 나옴. LibreOffice가 쓰는 방식은 **Standard(AES-128, SHA-1 5만 회)**, 키 만들기+풀기 21~30 ms(CPython) |
| P16b `p16b_agile_write.py` | 엑셀 2010+ 방식 **Agile(AES-256, SHA-512 10만 회, HMAC)**로 명세만 보고 걸고 최소 CFB 작성기로 담음 → LibreOffice가 암호로 열어 201행이 **원본과 같음**, 틀린 암호 **거부**. SHA-512 10만 회 45~48 ms(CPython hashlib) |
| P17 `p17_aeszip.py` | libarchive 시험 파일 3개(AE-2, AES-128·AES-256·AES-256 무압축): 파이썬 zipfile은 `NotImplementedError`. 명세 구현은 검증값·HMAC·크기(6,818바이트) **모두 일치**, 틀린 암호는 2바이트 검증값에서 바로 거부. PBKDF2 1000회 0.3~0.5 ms |
| P18 `p18_pdfcrypt.py` | pypdf로 RC4-128(V2 R3)·AES-128(V4 R4)·AES-256(V5 R6) 걸기 → poppler `pdfinfo -upw`가 열고, 틀린 암호·암호 없음은 거부. pypdf로 다시 풀기 4쪽. 양방향 오라클 확인 |
| P19 `p19_xlslegacy.py` | 거래내역 모양 2,500줄을 LibreOffice로 "MS Excel 97" 저장(303 KB) → 명세 구현 BIFF8 판독기가 12,505칸 **불일치 0**, 13 ms. 공유 문자열 2,926개 중 CONTINUE 경계에서 표지 바이트를 다시 읽은 곳 6번(구현 함정). HTML 위장·SpreadsheetML 2003 판별 확인. 이 LibreOffice에는 SpreadsheetML 2003 내보내기 필터가 없어 그 픽스처는 손으로 만든다 |

## 작업 7개와 순서

| 작업 | 크레이트 | 종류 | 기다리는 것 |
|---|---|---|---|
| R6-01 | `cfbkit` | 엔진: MS 복합 문서(CFB) 읽기·쓰기 | 없음 |
| R6-02 | `lockkit` | 엔진: 오피스·AES zip·PDF 암호 열기·걸기(아는 암호만) | 없음 (PDF는 R5-02 암호 훅) |
| R6-03 | `xlslegacy` | 엔진: 옛 .xls(BIFF8·HTML 위장·SpreadsheetML 2003) → xlsxread와 같은 표 | 없음 |
| R6-04 | `filelock` + `apps/filelock` | 앱: 파일 암호 열기·걸기 | R6-01, R6-02, zipkit(추가 필드 요청), R5-02 |
| R6-05 | `payslip` + `apps/payslip` | 앱: 급여명세서 나눠 보내기 | R2-01, R6-03, ooxml, R6-01, R6-02, zipkit |
| R6-06 | `shipform` + `apps/shipform` | 앱: 주문서 → 택배 양식, 송장 되돌리기 | R2-01, R6-03, R6-01, R6-02, ooxml, hanenc |
| R6-07 | `depositmatch` + `apps/depositmatch` | 앱: 입금 대조 | R2-01, R6-03, ooxml, hanenc (선택 R2-15) |

5회차 R5-02(pdfpages) 브리프에 암호 훅(`open_with`, `assemble_with`)을 더했다. 엔진끼리 의존하지 않고 lockkit의 PDF 함수를 꽂기 위해서다. 그 스레드가 시작되기 전에 고쳤다.
앱 작업은 엔진이 병합되기 전엔 API 계약대로 가짜 구현으로 화면과 흐름을 먼저 만든다. 브리프 원문은 프로젝트 파일 `nondev/briefs6/`.

## 출처

- 암호 파일 의무화 흐름: 캐시딜 공지(2026-02-05) https://docs.channel.io/cashdealupdates/ko/articles/20260205-%EA%B0%9C%EC%9D%B8%EC%A0%95%EB%B3%B4-%ED%8F%AC%ED%95%A8-%ED%8C%8C%EC%9D%BC-%EB%8B%A4%EC%9A%B4%EB%A1%9C%EB%93%9C-%EC%8B%9C-%EC%82%AC%EC%9C%A0-%EC%9E%91%EC%84%B1-%EB%B0%8F-%EC%95%94%ED%98%B8%ED%99%94-%EA%B8%B0%EB%8A%A5-%EC%98%A4%ED%94%88-%EC%95%88%EB%82%B4-7bbd443c
- 주문서·택배: https://kmong.com/gig/832237 , https://kmong.com/gig/840409 , https://kmong.com/gig/848320 , https://kmong.com/gig/809196 , https://kmong.com/gig/829082
- 임금명세서: 고용노동부 https://www.moel.go.kr/policy/policydata/view.do?bbs_seq=20211101127 , 임금 돋보기 https://www.moel.go.kr/news/enews/report/enewsView.do?news_seq=16009 , https://www.newsis.com/view/NISX20211118_0001656507 ,
  사고 유형 https://www.bizforms.co.kr/guide/list/payslip/payslip027.asp , 크몽 https://kmong.com/gig/670069
- 입금 대조: https://tilnote.io/pages/6aee5d29f88518777ff54541 , https://kmong.com/gig/817372
- 명세: MS-CFB, MS-OFFCRYPTO(2.3.4.10 Agile, 2.3.4.5 Standard), MS-XLS(SST·CONTINUE 2.5.293), WinZip AES https://www.winzip.com/en/support/aes-encryption/ , ISO 32000-2 §7.6
- AES zip 시험 파일: https://github.com/libarchive/libarchive/tree/master/libarchive/test (`test_read_format_zip_winzip_aes*.zip.uu`, 암호는 `test_read_format_zip_winzip_aes.c`)
