# CANDIDATES-NONDEV-8 — 8회차: 파일 이름 정리와 과제 베낀 곳 찾기, 도구 2개, 작업 4개

2026-12-09. 7회차(`CANDIDATES-NONDEV-7.md`)에 이어 분야 제한 없이 골랐다. 이번 회차는 교사·사무직이 날마다 겪는 일 두 가지를 다룬다.
하나는 걷은 파일의 이름을 정리하는 일이고, 다른 하나는 학생 과제끼리 같은 구간을 찾는 일이다. 두 번째는 알고리즘 보장(위노잉)을 그대로 게이트로 삼는다.
공통 규칙은 `CANDIDATES-NONDEV.md` §5, 실측은 `research/nondev/probes8/`.

## 결론

| 순위 | 제품 | 누구의 어떤 문제 | 경쟁이 비워 둔 자리 | 근거·실측 |
|---|---|---|---|---|
| 1 | **파일 이름 일괄 정리** | 교사가 걷은 과제(`보고서 최종(1).hwp`), 사진, 스캔 서류의 이름을 규칙대로·명단대로 바꿈 | PowerToys·Advanced Renamer는 설치형. 크몽에 크롬에서 여는 일괄 변경 HTML이 9,000원부터 팔릴 만큼 수요가 있음(820590). 그 상품에는 **엑셀 명단 짝짓기가 없음**. 엑셀로 `ren` 명령을 만드는 강좌(오빠두엑셀)가 인기 | P24: Chrome 158에 `showDirectoryPicker`와 `FileSystemFileHandle.move()`가 있음. OPFS에서 `IMG_0001.jpg` → `2026-03-02_홍길동.jpg`로 실제 이름 바꾸기 성공. file://에서도 폴더 고르기 함수가 있음 |
| 2 | **과제 서로 베낀 곳 찾기** | 교사가 수행평가 보고서·독후감 수십 편에서 학생끼리 같은 구간을 찾음 | 카피킬러류는 유료 서비스이고 웹·DB와 비교함. 구글 클래스룸 독창성 보고서는 구글 문서·워드만 받고 무료판은 횟수 제한. **.hwp·.hwpx 과제를 오프라인에서 학생끼리 비교하는 도구는 없음** | P25: 위노잉(k=12, w=8, 보장 19자)으로 40명 × 약 2,200자를 75 ms에 처리. 심은 베끼기 중 19자 이상 23건을 **모두** 찾음(띄어쓰기를 지우거나 문장부호를 바꾼 것 포함) |

## 레드팀 메모

- **판정은 하지 않는다.** 베낀 곳 찾기는 "같은 문장이 있다"는 사실과 위치만 보여 준다. 인용·공동 작업 허용 여부는 교사가 판단한다. 학생 글은 컴퓨터 밖으로 나가지 않는다.
- **공통 문구 빼기의 함정(P25).** 과제 안내문의 지문만 빼면 경계 창에서 다른 최솟값이 골라져 새어 나온다. 그 결과 40명 780쌍 전부가 일치로 나왔다. 안내문의 **모든 k-그램 해시**를 빼자 26쌍으로 줄었다. 26쌍 가운데 심지 않은 쌍은 2개다. 1개는 지문 1개짜리 우연 일치이고, 1개는 다른 글을 거친 이어 베끼기(지문 19개)다. 그래서 기본 문턱을 지문 2개로 두고 이어 베끼기를 따로 표시한다.
- **이름 바꾸기는 되돌릴 수 있어야 한다.** 엔진은 계획만 만들고, 계획이 전단사이며 되돌리기가 정확한 역인지를 속성 시험으로 보인다. 순환(a→b, b→a)은 임시 이름 단계로 푼다.
- **폴더에서 바로 바꾸기는 크롬·엣지 전용이다.** 다른 브라우저는 이름 바꾼 사본 zip으로 대신한다. 자동 시험은 고르기 창을 띄울 수 없으므로 OPFS에서 같은 경로를 돈다(P24: file://에서는 OPFS가 막혀 localhost에서 시험).
- **한국어 이름 짝짓기.** `이민`이 `이민수` 안에 들어 있는 식의 부분 일치가 위험하다. 가장 긴 일치를 우선하고 경계를 확인하며, 둘 이상이면 "확인 필요"로 남긴다.
- **미룬 후보:**
  - 가명처리·재식별 위험 점검: 크몽 대행 수요를 확인하지 못했고, 무료 ARX가 강하다.
  - 학원 시간표 짜기: 수요 근거가 없다.
  - 연말정산 간소화 PDF 정리: 국세청이 회사에 자료를 직접 주는 일괄 제공이 생겨 수요가 줄었다.
  - 주소 정제: 주소 데이터가 커서 단일 HTML 1.5MB 예산을 넘는다.
  - 동영상 자르기: 윈도우 기본 앱과 휴대폰 기본 기능이 한다.
- 이름 충돌 없음: `crates/`에 fname·renamer·simdoc·copycheck가 없다(2026-12-09 main 기준).

## 실측 (research/nondev/probes8/)

| 프로브 | 결과 |
|---|---|
| P24 `p24_fsa.js` | Chrome 158(헤드리스): localhost와 file:// 모두 `isSecureContext` true. `showDirectoryPicker`·`showSaveFilePicker`·`FileSystemFileHandle.prototype.move`·`remove`·`removeEntry` 있음. localhost의 OPFS에서 `move()`로 한글 이름 바꾸기 성공. file://에서는 OPFS가 `SecurityError`(불투명 출처) |
| P25 `p25_winnow.py` | 합성 글 40개(평균 2,191자, 안내문 공통), 심은 베끼기 30건(15~300자, 그대로·띄어쓰기 지움·문장부호 바꿈). 정규화 후 19자 이상 23건 **23건 찾음**, 19자 미만 7건 중 1건. 지문 평균 332개/글, 전체 75~82 ms(CPython). 안내문 처리: 지문만 빼면 780쌍, k-그램 전부 빼면 26쌍(심지 않은 2쌍: 우연 1, 이어 베끼기 1) |

## 작업 4개와 순서

| 작업 | 크레이트 | 종류 | 기다리는 것 |
|---|---|---|---|
| R8-01 | `fname` | 엔진: 운영체제별 이름 규칙, 규칙 줄, 명단 짝짓기, 바꾸기·되돌리기 계획 | 없음 |
| R8-02 | `renamer` + `apps/renamer` | 앱: 파일 이름 일괄 정리(폴더 바로 바꾸기·zip 사본) | R8-01, R2-01, R2-11, zipkit |
| R8-03 | `simdoc` | 엔진: 위노잉 지문, 공통 문구 빼기, 구간 복원 | 없음 |
| R8-04 | `copycheck` + `apps/copycheck` | 앱: 과제 서로 베낀 곳 찾기 | R8-03, R3-02, R7-04, R6-01, zipkit, ooxml |

앱 작업은 엔진이 병합되기 전엔 API 계약대로 가짜 구현으로 화면과 흐름을 먼저 만든다. 브리프 원문은 프로젝트 파일 `nondev/briefs8/`.

## 출처

- 파일 이름 일괄 변경 수요: https://kmong.com/gig/820590 , https://kmong.com/gig/770215 , 오빠두엑셀 https://www.oppadu.com/lesson/%EC%97%91%EC%85%80-%ED%8C%8C%EC%9D%BC%EB%AA%85-%EC%9D%BC%EA%B4%84%EB%B3%80%EA%B2%BD/ , https://bluesharehub.com/?p=18636
- 이름 규칙: Microsoft "Naming Files, Paths, and Namespaces"(learn.microsoft.com), WHATWG File System 표준
- 베낀 곳 찾기: Schleimer, Wilkerson, Aiken, "Winnowing: Local Algorithms for Document Fingerprinting", SIGMOD 2003. 구글 클래스룸 독창성 보고서 https://edu.google.com/intl/ALL_kr/workspace-for-education/products/assignments/originality/
- 연말정산 일괄 제공(미룬 근거): https://www.newsis.com/view/NISX20210818_0001552403
