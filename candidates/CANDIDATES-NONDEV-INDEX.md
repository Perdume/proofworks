# CANDIDATES-NONDEV-INDEX — 비개발자용 도구 작업 전체 목록

2026-12-10 기준. 1~11회차에서 고른 작업 79개(엔진 36, 앱 43)를 한 표로 모았다. 12회차는 조사·실측만 하고 구현을 요청하지 않았다(아래 "보류"). 근거·실측·의존 순서는 회차별 문서에 있다.
브리프 원문은 프로젝트 파일 `nondev/<폴더>/`에 있고, 공통 규칙은 `nondev/briefs/_common.md`다. `main`은 크레이트가 저장소에 있다는 뜻이고, 79개 중 56개다. 6개는 열린 PR에 있고 17개는 시작 전이다.

| 회차 | 작업 | 크레이트 | 종류 | 무엇 | 상태 | 브리프 |
|---|---|---|---|---|---|---|
| [1회차](CANDIDATES-NONDEV.md) | 1-A | csvfix | 앱 | 엑셀 깨짐 해결 | [main](../crates/csvfix) | `briefs/A-csvfix.md` |
| [1회차](CANDIDATES-NONDEV.md) | 1-B | kmask | 앱 | 개인정보 가리개 | [main](../crates/kmask) | `briefs/B-kmask.md` |
| [1회차](CANDIDATES-NONDEV.md) | 1-C | sendcheck | 앱 | 보내기 전 점검 | [main](../crates/sendcheck) | `briefs/C-sendcheck.md` |
| [1회차](CANDIDATES-NONDEV.md) | 1-D | zipfix | 앱 | 압축파일 한글 이름 해결 | [main](../crates/zipfix) | `briefs/D-zipfix.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-01 | xlsxread | 엔진 | 엑셀 셀 판독기 | [main](../crates/xlsxread) | `briefs2/R2-01-xlsxread.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-02 | tablediff | 엔진 | 표 비교·합치기·머리글 맞추기 | [main](../crates/tablediff) | `briefs2/R2-02-tablediff.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-03 | sheetdiff | 앱 | 엑셀 비교 | [main](../crates/sheetdiff) | `briefs2/R2-03-sheetdiff.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-04 | sheetmerge | 앱 | 엑셀 합치기 | [main](../crates/sheetmerge) | `briefs2/R2-04-sheetmerge.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-05 | sheetmap | 엔진 | 양식 변환 규칙 | [main](../crates/sheetmap) | `briefs2/R2-05-sheetmap.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-06 | sheetform | 앱 | 양식 변환기 | [main](../crates/sheetform) | `briefs2/R2-06-sheetform.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-07 | neiscount | 엔진 | 생기부 바이트·기재 금지 사항 점검 | [main](../crates/neiscount) | `briefs2/R2-07-neiscount.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-08 | saenggibu | 앱 | 생기부 점검기 | [main](../crates/saenggibu) | `briefs2/R2-08-saenggibu.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-09 | gongmun | 엔진 | 공문서 표기 점검·자동 수정 | [main](../crates/gongmun) | `briefs2/R2-09-gongmun.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-10 | gongmunapp | 앱 | 공문서 점검기 | [main](../crates/gongmunapp) | `briefs2/R2-10-gongmunapp.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-11 | jpegmeta | 엔진 | 사진 메타데이터 판독·제거·DPI 기록 | [main](../crates/jpegmeta) | `briefs2/R2-11-jpegmeta.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-12 | photofit | 앱 | 사진 용량·규격 맞추기 | PR [#182](https://github.com/Perdume/proofworks/pull/182) | `briefs2/R2-12-photofit.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-13 | secretscan | 엔진 | 비밀 키 탐지·검증·가리기 | [main](../crates/secretscan) | `briefs2/R2-13-secretscan.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-14 | secretmask | 앱 | 비밀 가리개(CLI + 앱) | [main](../crates/secretmask) | `briefs2/R2-14-secretmask.md` |
| [2회차](CANDIDATES-NONDEV-2.md) | R2-15 | hangulkit | 엔진 | 한글 처리 라이브러리 (es-hangul 동작 호환) | PR [#212](https://github.com/Perdume/proofworks/pull/212) | `briefs2/R2-15-hangulkit.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-01 | wdiff | 엔진 | 한국어에 맞춘 문서 비교 | [main](../crates/wdiff) | `briefs3/R3-01-wdiff.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-02 | doctext | 엔진 | 워드·한글(HWPX)·ODT 본문 추출 | [main](../crates/doctext) | `briefs3/R3-02-doctext.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-03 | doccompare | 앱 | 문서 비교 | [main](../crates/doccompare) | `briefs3/R3-03-doccompare.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-04 | mdparse | 엔진 | CommonMark + GFM 마크다운 파서 | [main](../crates/mdparse) | `briefs3/R3-04-mdparse.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-05 | docxwrite | 엔진 | 워드(.docx) 작성기 | [main](../crates/docxwrite) | `briefs3/R3-05-docxwrite.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-06 | hwpxwrite | 엔진 | 한글(.hwpx) 작성기 | [main](../crates/hwpxwrite) | `briefs3/R3-06-hwpxwrite.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-07 | aidoc | 앱 | AI 답변 → 한글·워드 문서 | [main](../crates/aidoc) | `briefs3/R3-07-aidoc.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-08 | drawproof | 엔진 | 누구나 다시 돌려 확인하는 추첨 | [main](../crates/drawproof) | `briefs3/R3-08-drawproof.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-09 | fairdraw | 앱 | 검증 가능한 추첨기 | [main](../crates/fairdraw) | `briefs3/R3-09-fairdraw.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-10 | inkmask | 엔진 | 도장·서명 잉크만 남기기 | [main](../crates/inkmask) | `briefs3/R3-10-inkmask.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-11 | stampcut | 앱 | 도장·서명 배경 제거 | [main](../crates/stampcut) | `briefs3/R3-11-stampcut.md` |
| [3회차](CANDIDATES-NONDEV-3.md) | R3-12 | mailmerge | 앱 | 문구 만들기 — 이름 넣은 문자·메일, 조사 자동 | 시작 전 | `briefs3/R3-12-mailmerge.md` |
| [4회차](CANDIDATES-NONDEV-4.md) | R4-01 | satkit | 엔진 | 브라우저에서 도는 SAT·MaxSAT 풀이기 (증명 출력) | [main](../crates/satkit) | `briefs4/R4-01-satkit.md` |
| [4회차](CANDIDATES-NONDEV-4.md) | R4-02 | rostermodel | 엔진 | 근무표 조건을 SAT·MaxSAT 식으로 | [main](../crates/rostermodel) | `briefs4/R4-02-rostermodel.md` |
| [4회차](CANDIDATES-NONDEV-4.md) | R4-03 | dutyroster | 앱 | 근무표 짜기 | PR [#197](https://github.com/Perdume/proofworks/pull/197) | `briefs4/R4-03-dutyroster.md` |
| [4회차](CANDIDATES-NONDEV-4.md) | R4-04 | seatplan | 앱 | 자리 배치·모둠 편성 | [main](../crates/seatplan) | `briefs4/R4-04-seatplan.md` |
| [4회차](CANDIDATES-NONDEV-4.md) | R4-05 | icskit | 엔진 | iCalendar(.ics) 작성·판독·검사 | 시작 전 | `briefs4/R4-05-icskit.md` |
| [4회차](CANDIDATES-NONDEV-4.md) | R4-06 | vcardkit | 엔진 | 연락처(.vcf) 작성·판독 | 시작 전 | `briefs4/R4-06-vcardkit.md` |
| [4회차](CANDIDATES-NONDEV-4.md) | R4-07 | tophone | 앱 | 엑셀 → 휴대폰 달력·연락처 | 시작 전 | `briefs4/R4-07-tophone.md` |
| [4회차](CANDIDATES-NONDEV-4.md) | R4-08 | labelprint | 앱 | 주소 라벨·봉투 인쇄 | 시작 전 | `briefs4/R4-08-labelprint.md` |
| [4회차](CANDIDATES-NONDEV-4.md) | R4-09 | pwko | 엔진 | 한국 사용자에 맞춘 비밀번호 강도 검사 (엔진 + 데모) | 시작 전 | `briefs4/R4-09-pwko.md` |
| [4회차](CANDIDATES-NONDEV-4.md) | R4-10 | treeflat | 엔진 | JSON·XML을 표로 펼치기 | 시작 전 | `briefs4/R4-10-treeflat.md` |
| [4회차](CANDIDATES-NONDEV-4.md) | R4-11 | apidata | 앱 | 공공데이터 JSON·XML → 엑셀 | 시작 전 | `briefs4/R4-11-apidata.md` |
| [5회차](CANDIDATES-NONDEV-5.md) | R5-01 | proctor | 앱 | 시험 감독 배정 | [main](../crates/proctor) | `briefs5/R5-01-proctor.md` |
| [5회차](CANDIDATES-NONDEV-5.md) | R5-02 | pdfpages | 엔진 | PDF 쪽 합치기·나누기·회전과 사진 → PDF | [main](../crates/pdfpages) | `briefs5/R5-02-pdfpages.md` |
| [5회차](CANDIDATES-NONDEV-5.md) | R5-03 | pdfmerge | 앱 | PDF 합치기·나누기 | [main](../crates/pdfmerge) | `briefs5/R5-03-pdfmerge.md` |
| [5회차](CANDIDATES-NONDEV-5.md) | R5-04 | img2pdf | 앱 | 사진·스캔 → PDF | [main](../crates/img2pdf) | `briefs5/R5-04-img2pdf.md` |
| [5회차](CANDIDATES-NONDEV-5.md) | R5-05 | kakaolog | 엔진 | 카카오톡 대화 내보내기 판독 | [main](../crates/kakaolog) | `briefs5/R5-05-kakaolog.md` |
| [5회차](CANDIDATES-NONDEV-5.md) | R5-06 | chatlog | 앱 | 카톡 대화 정리 | [main](../crates/chatlog) | `briefs5/R5-06-chatlog.md` |
| [5회차](CANDIDATES-NONDEV-5.md) | R5-07 | photosort | 앱 | 사진 정리 — 찍은 날짜로 이름 바꾸기·중복 찾기 | [main](../crates/photosort) | `briefs5/R5-07-photosort.md` |
| [6회차](CANDIDATES-NONDEV-6.md) | R6-01 | cfbkit | 엔진 | MS 복합 문서(CFB) 읽기·쓰기 | PR [#330](https://github.com/Perdume/proofworks/pull/330) | `briefs6/R6-01-cfbkit.md` |
| [6회차](CANDIDATES-NONDEV-6.md) | R6-02 | lockkit | 엔진 | 암호를 아는 파일 열기·암호 걸기(엑셀·워드·PDF·AES zip) | [main](../crates/lockkit) | `briefs6/R6-02-lockkit.md` |
| [6회차](CANDIDATES-NONDEV-6.md) | R6-03 | xlslegacy | 엔진 | 옛 엑셀(.xls) 세 종류를 표로 | PR [#346](https://github.com/Perdume/proofworks/pull/346) | `briefs6/R6-03-xlslegacy.md` |
| [6회차](CANDIDATES-NONDEV-6.md) | R6-04 | filelock | 앱 | 파일 암호 열기·걸기 | 시작 전 | `briefs6/R6-04-filelock.md` |
| [6회차](CANDIDATES-NONDEV-6.md) | R6-05 | payslip | 앱 | 급여명세서 나눠 보내기 | 시작 전 | `briefs6/R6-05-payslip.md` |
| [6회차](CANDIDATES-NONDEV-6.md) | R6-06 | shipform | 앱 | 주문서 → 택배 양식 | 시작 전 | `briefs6/R6-06-shipform.md` |
| [6회차](CANDIDATES-NONDEV-6.md) | R6-07 | depositmatch | 앱 | 입금 대조 | 시작 전 | `briefs6/R6-07-depositmatch.md` |
| [7회차](CANDIDATES-NONDEV-7.md) | R7-01 | mp4kit | 엔진 | MP4·MOV 읽기·쓰기(다시 부호화는 브라우저가) | [main](../crates/mp4kit) | `briefs7/R7-01-mp4kit.md` |
| [7회차](CANDIDATES-NONDEV-7.md) | R7-02 | vidshrink | 앱 | 동영상 용량 줄이기 | [main](../crates/vidshrink) | `briefs7/R7-02-vidshrink.md` |
| [7회차](CANDIDATES-NONDEV-7.md) | R7-03 | pdfshrink | 앱 | PDF 용량 줄이기·스캔 정리 | 시작 전 | `briefs7/R7-03-pdfshrink.md` |
| [7회차](CANDIDATES-NONDEV-7.md) | R7-04 | hwp5read | 엔진 | 한글 .hwp(HWP 5.0) 본문·표 읽기 | [main](../crates/hwp5read) | `briefs7/R7-04-hwp5read.md` |
| [7회차](CANDIDATES-NONDEV-7.md) | R7-05 | hwpconv | 앱 | 한글 .hwp를 HWPX·워드·텍스트로 | [main](../crates/hwpconv) | `briefs7/R7-05-hwpconv.md` |
| [8회차](CANDIDATES-NONDEV-8.md) | R8-01 | fname | 엔진 | 파일 이름 규칙·검사·바꾸기 계획 | [main](../crates/fname) | `briefs8/R8-01-fname.md` |
| [8회차](CANDIDATES-NONDEV-8.md) | R8-02 | renamer | 앱 | 파일 이름 일괄 정리 | [main](../crates/renamer) | `briefs8/R8-02-renamer.md` |
| [8회차](CANDIDATES-NONDEV-8.md) | R8-03 | simdoc | 엔진 | 여러 글 사이 같은 구간 찾기(위노잉) | PR [#368](https://github.com/Perdume/proofworks/pull/368) | `briefs8/R8-03-simdoc.md` |
| [8회차](CANDIDATES-NONDEV-8.md) | R8-04 | copycheck | 앱 | 과제 서로 베낀 곳 찾기 | 시작 전 | `briefs8/R8-04-copycheck.md` |
| [9회차](CANDIDATES-NONDEV-9.md) | R9-01 | pdftext | 엔진 | PDF 글자·위치·선 꺼내기와 표 되살리기 | [main](../crates/pdftext) | `briefs9/R9-01-pdftext.md` |
| [9회차](CANDIDATES-NONDEV-9.md) | R9-02 | pdftable | 앱 | PDF 표 → 엑셀 | 시작 전 | `briefs9/R9-02-pdftable.md` |
| [9회차](CANDIDATES-NONDEV-9.md) | R9-03 | piscan | 앱 | 내 PC 개인정보 파일 찾기 | 시작 전 | `briefs9/R9-03-piscan.md` |
| [9회차](CANDIDATES-NONDEV-9.md) | R9-04 | tplfill | 엔진 | 워드·한글 양식 자리표시 채우기·합본 | [main](../crates/tplfill) | `briefs9/R9-04-tplfill.md` |
| [9회차](CANDIDATES-NONDEV-9.md) | R9-05 | docfill | 앱 | 명단으로 문서 채우기 | 시작 전 | `briefs9/R9-05-docfill.md` |
| [10회차](CANDIDATES-NONDEV-10.md) | R10-01 | maskcheck | 엔진 | 가린 사진·PDF가 정말 가려졌나 검사 | [main](../crates/maskcheck) | `briefs10/R10-01-maskcheck.md` |
| [10회차](CANDIDATES-NONDEV-10.md) | R10-02 | safecopy | 앱 | 신분증 사본 안전하게 만들기·가린 파일 검사 | [main](../crates/safecopy) | `briefs10/R10-02-safecopy.md` |
| [10회차](CANDIDATES-NONDEV-10.md) | R10-03 | choicealloc | 엔진 | 희망 배정(최소 비용 흐름, 최적 증명서) | [main](../crates/choicealloc) | `briefs10/R10-03-choicealloc.md` |
| [10회차](CANDIDATES-NONDEV-10.md) | R10-04 | clubassign | 앱 | 동아리·방과후·선택과목 희망 배정 | [main](../crates/clubassign) | `briefs10/R10-04-clubassign.md` |
| [10회차](CANDIDATES-NONDEV-10.md) | R10-05 | surveystat | 엔진 | 설문 응답 정리(유형 추정, 체크박스 보기 배우기, 교차표) | [main](../crates/surveystat) | `briefs10/R10-05-surveystat.md` |
| [10회차](CANDIDATES-NONDEV-10.md) | R10-06 | surveyreport | 앱 | 설문 결과 보고서 | [main](../crates/surveyreport) | `briefs10/R10-06-surveyreport.md` |
| [11회차](CANDIDATES-NONDEV-11.md) | R11-01 | kanon | 엔진 | k-익명성·l-다양성 계산과 일반화 격자 탐색 | [main](../crates/kanon) | `briefs11/R11-01-kanon.md` |
| [11회차](CANDIDATES-NONDEV-11.md) | R11-02 | pseudocheck | 앱 | 가명처리 적정성 검사 | [main](../crates/pseudocheck) | `briefs11/R11-02-pseudocheck.md` |
| [11회차](CANDIDATES-NONDEV-11.md) | R11-03 | panelassign | 앱 | 면접·심사 위원 배정, 면접·상담 시간 배정 | [main](../crates/panelassign) | `briefs11/R11-03-panelassign.md` |

## 엔진을 함께 쓰는 곳

- `ooxml`·`zipkit`·`hanenc`(1회차): 엑셀·워드를 쓰거나 zip을 다루는 거의 모든 앱
- `xlsxread`(R2-01) + `xlslegacy`(R6-03): 엑셀을 읽는 앱 전부(.xlsx, 옛 .xls)
- `satkit`(R4-01): 근무표, 자리 배치, 시험 감독 배정(희망 배정은 choicealloc의 흐름 알고리즘이 맡고, satkit은 곁가지 조건만)
- `pdfpages`(R5-02): PDF 합치기, 사진 → PDF, 파일 암호(PDF), PDF 용량 줄이기, PDF 표 → 엑셀, 개인정보 파일 찾기
- `pdftext`(R9-01): PDF 표 → 엑셀, 개인정보 파일 찾기, 과제 베낀 곳 찾기·문서 비교의 PDF 입력, 가린 PDF 검사(칠하기 기록)
- `kpii`(1회차): 개인정보 가리개, 개인정보 파일 찾기, 가린 PDF 검사(숨은 글자 종류)
- `tplfill`(R9-04): 명단으로 문서 채우기
- `cfbkit`(R6-01) + `lockkit`(R6-02): 파일 암호 열기·걸기, 급여명세서, 택배 양식, 한글 .hwp, 개인정보 파일 찾기(암호 걸린 사본)
- `doctext`(R3-02) + `hwp5read`(R7-04): 문서 비교, 한글 변환, 과제 베낀 곳 찾기, 개인정보 파일 찾기
- `jpegmeta`(R2-11): 사진 규격, 사진 → PDF, 사진 정리, 파일 이름 정리, 신분증 사본(썸네일·파일 끝 뒤 바이트)
- `maskcheck`(R10-01): 신분증 사본, 개인정보 가리개(kmask) 결과 확인, PDF로 내는 앱의 마지막 확인
- `xlsxread`·`hwpxwrite`·`docxwrite`·`ooxml`: 희망 배정·설문 보고서의 명단 읽기와 결과 내보내기
- `choicealloc`(R10-03): 희망 배정, 면접·심사 위원 배정과 면접·상담 시간 배정(b-매칭)
- `kanon`(R11-01): 가명처리 적정성 검사

## 보류 (조사·실측만)

- [12회차](CANDIDATES-NONDEV-12.md): 고교학점제 선택과목 블록·분반 편성(blockplan), 지필고사 시간표(examslot), 둘을 묶은 앱. 실측은 `research/nondev/probes12/`. 사용자가 스레드를 줄이라고 해서 구현 스레드를 요청하지 않았다.
