# CANDIDATES-NONDEV-4 — 4회차: 도구 7개, 작업 11개

2026-12-09. 3회차(`CANDIDATES-NONDEV-3.md`)에 이어 분야 제한 없이 골랐다. 이번 회차의 중심은 **조합 난제를 도구로**: 브라우저에서 도는
SAT·MaxSAT 풀이기(UNSAT은 DRAT 증명)를 엔진으로 근무표와 자리 배치를 만든다. 공통 규칙은 `CANDIDATES-NONDEV.md` §5. 실측은 `research/nondev/probes4/`.

## 결론

| 순위 | 제품 | 누구의 어떤 문제 | 경쟁이 비워 둔 자리 | 근거·실측 |
|---|---|---|---|---|
| 1 | **근무표 짜기** | 수간호사·책임간호사가 다음 달 3교대 근무표를 손으로 짬(경비·요양·당직도 같음) | 블라인드 "간호사 근무표 짜기의 난제" 글: 기존 도구는 병동 규칙에 안 맞고 **인원이 모자라면 해를 못 냄**. 시프티 등은 기관 계약 SaaS, 크몽 맞춤 프로그램 의뢰, 대형 병원은 자체 AI 근무표 개발(인하대병원) | 간호사 25명×31일×4근무를 SAT로: 변수 79,050, 절 159,641(순차 카운터) → 브라우저 CDCL로 풀 만한 크기. SATLIB uf50-218 1,000개 내려받기, drat-trim 소스 gcc 빌드 확인 |
| 2 | **자리 배치·모둠 편성** | 교사가 "떨어뜨리기, 앞자리, 지난 짝과 다르게, 모둠 성비·수준 균형"을 손으로 맞춤 | devcomma 등 무료 도구는 **무작위 배치뿐**. 학생 명단 업로드도 꺼림칙 | 같은 SAT 엔진, 불가능하면 충돌하는 조건 쌍(UNSAT 핵심)을 보고 |
| 3 | **엑셀 → 휴대폰 달력·연락처** | 학사일정·행사표를 휴대폰 달력에, 명단을 연락처에 한 번에 | 하나씩 입력, 대학은 구글 캘린더 구독을 따로 운영, 크몽 의뢰. 한국식 날짜 표기(`3/2(월)`, `3월 2일~4일`)를 읽는 무료 도구가 없음 | RFC 5545 줄 접기(75옥텟)가 한글 3바이트 글자를 자르면 깨짐 → 전수 경계 테스트로 막음 |
| 4 | **공공데이터 JSON·XML → 엑셀** | 학생·연구자·공무원이 OpenAPI 응답을 엑셀로 | 온라인 변환기는 업로드형이고 중첩 구조·한 건 응답(배열 아닌 객체)·숫자 앞 0을 망가뜨림 | 기존 jsonguard(무손실 숫자)와 교차 검증 |
| 5 | **주소 라벨·봉투 인쇄** | 연말 우편물·가정통신문 라벨 | 폼텍 디자인프로는 윈도우 설치형, 편지 병합은 어렵고, 구글 애드온은 유료 단계 | 브라우저 인쇄 mm 단위, Playwright PDF로 칸 위치 1mm 검증 |
| 6 | **한국형 비밀번호 강도 검사**(개발자) | 한국 사이트 가입 화면 | zxcvbn·zxcvbn-ts는 `dkssud`(=안녕), 로마자 이름, 생년월일 YYMMDD 같은 한국 패턴을 모름(국내 논문들이 한국어 사전 필요 지적) | 단어 목록은 라이선스가 분명한 공개 자료만 |

다음 회차 후보로 남긴 것: 카카오톡 대화 정리(내보내기 형식이 OS·버전마다 바뀜), 시험 시간표·감독 배정(같은 SAT 엔진으로 확장 가능), 대진표(리그·토너먼트, 같은 엔진).

## 레드팀 메모

- 근무표는 "해를 못 내는" 기존 도구의 실패를 MaxSAT(소프트 조건, 시간 제한 안 최선 해, 부족분 보고)로 정면으로 푼다. 해가 맞는지는 인코딩과 독립인 규칙 검사기로 확인하고, UNSAT은 DRAT로 증명한다.
- 엔진끼리 의존할 수 없으므로 `rostermodel`은 CNF/WCNF를 내고 번들이 `satkit`으로 푼다. 자리 배치는 모델이 작아 제품 크레이트 안 모듈로 둔다.
- 라벨 인쇄는 아티팩트 뷰어가 인쇄를 막는다 → 아티팩트판은 미리보기 + 단독판 받기 안내.
- 비밀번호 검사는 유출 목록을 쓰지 않는다(라이선스·윤리). 패턴과 공개 자료만.

## 실측 (research/nondev/probes4/)

| 프로브 | 결과 |
|---|---|
| P13 `p13_roster.py` | 25명×31일×{D,E,N,OFF}, 하루 한 근무, 근무별 최소 인원(D·E 5, N 4), N→D·N→E·E→D 금지, 야간 연속 3일 이하, 야간 뒤 휴무 2일, 월 휴무 8~10일: 변수 79,050, 절 159,641, 리터럴 387,511 |
| 오라클 확인 | SATLIB uf50-218 1,000개 내려받기 성공, drat-trim.c 내려받아 `gcc -O2` 빌드 성공 |

## 작업 11개와 순서

| 작업 | 크레이트 | 종류 | 기다리는 것 |
|---|---|---|---|
| R4-01 | `satkit` | 엔진: SAT·MaxSAT·DRAT | 없음 |
| R4-02 | `rostermodel` | 엔진: 근무표 조건 → WCNF, 점검·설명 | 없음 |
| R4-03 | `dutyroster` + `apps/dutyroster` | 앱: 근무표 짜기 | R4-01, R4-02, 1회차 ooxml·zipkit, xlsxread (+ R4-05) |
| R4-04 | `seatplan` + `apps/seatplan` | 앱: 자리 배치·모둠 | R4-01, xlsxread, ooxml |
| R4-05 | `icskit` | 엔진: iCalendar | 없음 |
| R4-06 | `vcardkit` | 엔진: vCard | 없음 |
| R4-07 | `tophone` + `apps/tophone` | 앱: 엑셀 → 휴대폰 달력·연락처 | R4-05, R4-06, xlsxread, hanenc |
| R4-08 | `labelprint` + `apps/labelprint` | 앱: 주소 라벨·봉투 | xlsxread, hanenc |
| R4-09 | `pwko` | 엔진 + 데모: 비밀번호 강도 | 없음 |
| R4-10 | `treeflat` | 엔진: JSON·XML 펼치기 | 없음 |
| R4-11 | `apidata` + `apps/apidata` | 앱: 공공데이터 → 엑셀 | R4-10, ooxml·zipkit·hanenc |

## 출처

- 근무표: https://www.teamblind.com/kr/post/간호사-근무표-짜기의-난제feat-3-body-problem-ngchq6zm , https://dailymedi.com/news/news_view.php?wr_id=926882 , https://shiftee.io/ko/healthcare , https://kmong.com/gig/739178
- SAT 오라클: https://www.cs.ubc.ca/~hoos/SATLIB/Benchmarks/SAT/RND3SAT/uf50-218.tar.gz , https://github.com/marijnheule/drat-trim
- 자리 배치: https://tools.devcomma.com/calculators/random-seat-arrangement , https://www.hangyo.com/mobile/article.html?no=107690
- 달력·연락처: https://mju.ac.kr/bbs/mjukr/143/222149/artclView.do , https://kmong.com/gig/838696 , https://support.google.com/calendar/answer/37118?hl=EN , RFC 5545 https://www.rfc-editor.org/rfc/rfc5545
- 라벨: https://support.microsoft.com/topic/d9484315-5123-48ae-bc58-2e8dcf271252 , https://info.searcheditors.com/폼텍-디자인-프로-9-다운로드-formtec-design-pro-9/
- 비밀번호: https://dropbox.tech/security/zxcvbn-realistic-password-strength-estimation , https://github.com/zxcvbn-ts/zxcvbn , https://scholarworks.bwise.kr/gachon/handle/2020.sw.gachon/82373?mode=full
