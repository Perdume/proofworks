# CANDIDATES-NONDEV-3 — 3회차: 도구 5개, 작업 12개

2026-12-09. 2회차(`CANDIDATES-NONDEV-2.md`)에 이어 분야 제한 없이 골랐다. 제품은 엔진과 앱으로 잘게 나눠 작업마다 스레드 하나가 맡는다.
공통 규칙은 `CANDIDATES-NONDEV.md` §5(안올림 규약). 실측은 `research/nondev/probes3/`.

## 결론

| 순위 | 제품 | 누구의 어떤 문제 | 경쟁이 비워 둔 자리 | 근거·실측 |
|---|---|---|---|---|
| 1 | **문서 비교** | 계약서·규정 수정본에서 바뀐 곳 찾기, 특히 금액·날짜·기간 | 크몽에서 TXT·DOCX·PDF용 비교 프로그램이 팔리지만(거래 89건 판매자) **HWP 미지원**. 무료 웹 비교는 업로드형, 한글의 문서 비교는 한컴 사용자만 | 300개 조항에 3곳 수정: 줄 비교는 317자를 다시 읽게 하고, 어절 비교는 23자만 짚음(`30일→60일`, `9,400,000원→9,900,000원`, `계좌 이체로→현금으로`). 공백 토큰은 `9,400,000원(부가세`처럼 괄호가 붙어 한국어용 토큰화 필요 |
| 2 | **AI 답변 → 한글·워드 문서** | ChatGPT·Claude 답을 한글·워드에 붙이면 `**`·`#`·표 기호가 남거나 표가 깨짐. 공공기관·학교는 한글 문서가 기본 | OpenAI 커뮤니티에 구조 보존 복사 기능 요청, 마크다운 변환 방법 질문 다수. HWPX로 내보내는 무료 오프라인 도구는 찾지 못함 | CommonMark 0.31.2 예제 652개, GFM 예제 672개를 내려받아 적합성 스위트로 쓸 수 있음. HWPX 판독 오라클 python-hwpx 7.3.1(PyPI) 존재 |
| 3 | **검증 가능한 추첨기** | 아파트 주차·동호수, 경품, 모임 추첨의 조작 의심 | 로또도 조작 의혹 때문에 150명 앞 공개 추첨을 했다. 흔한 추첨 웹은 결과만 보여 주고 아무도 재현할 수 없다 | `바이트 % 100` 방식은 0~55번이 50% 더 뽑힘(256,000회). 약속 해시 → 씨앗 공개 → 누구나 같은 순서 재현을 Python으로 확인 |
| 4 | **도장·서명 배경 제거** | 견적서·계약서에 넣을 투명 도장 PNG | 크몽 의뢰, AI 배경 제거 사이트(업로드, 가장자리 뭉개짐). 도장 이미지는 위조 위험이 있어 업로드가 꺼림칙 | 잉크 색이 정해진 문제라 색 거리 + 자동 문턱으로 충분(합성 도장으로 IoU 게이트) |
| 5 | **문구 만들기(조사 자동)** | 이름 넣은 단체 문자·메일에서 `{이름}이/가`가 받침마다 틀림, SMS 90/LMS 2,000바이트 초과 | 문자 서비스 치환 기능은 조사를 모름 | 2회차 hangulkit(조사), 1회차 hanenc(CP949 바이트)를 그대로 씀 |

다음 회차 후보로 남긴 것: 카카오톡 대화 정리, 한국형 비밀번호 강도 검사, 주소 라벨 인쇄, 연락처 엑셀→vCard, 중첩 JSON↔엑셀 펼치기.

## 레드팀 메모

- 문서 비교·AI 문서는 HWPX가 관건이다. 이 환경엔 한컴 한글이 없으므로 python-hwpx와 자체 판독 왕복으로 검증하고, "한글에서 열어 보기"는 사용자 확인 항목으로 남긴다. 옛 바이너리 .hwp는 범위 밖(HWPX로 저장 안내).
- AI 문서 변환은 ChatGPT가 2026-04부터 HWP를 직접 읽게 됐지만, 쓰기(답을 한글 문서로)는 여전히 빈자리다.
- 추첨기는 알고리즘·기록 형식을 SPEC.md로 공개해 다른 언어로도 재현 가능해야 의미가 있다.
- 도장 배경 제거는 엔진이 픽셀만 다루고 인코딩은 브라우저가 한다(무의존 원칙과 크기 예산).

## 실측 (research/nondev/probes3/)

| 프로브 | 결과 |
|---|---|
| P10 `p10_wdiff.py` | 300개 조항(각 ~105자), 3곳 수정: 줄 비교 3덩어리 317자, 어절 비교 3덩어리 23자. Python difflib 어절 비교 187 ms |
| P12 `p12_draw.py` | SHA-256 첫 바이트 % 100으로 256,000회: 0~55번 평균 2,993회, 56~99번 2,008회. 거부 샘플링 셔플은 같은 씨앗에서 같은 순서 |
| 스위트 확인 | CommonMark 0.31.2 spec.json 652개(26개 절), cmark-gfm spec.txt 672개, `pip download python-hwpx` 성공(7.3.1) |

## 작업 12개와 순서

| 작업 | 크레이트 | 종류 | 기다리는 것 |
|---|---|---|---|
| R3-01 | `wdiff` | 엔진: 한국어 문서 비교 | 없음 |
| R3-02 | `doctext` | 엔진: DOCX·HWPX·ODT 본문 추출 | 없음 |
| R3-03 | `doccompare` + `apps/doccompare` | 앱: 문서 비교 | R3-01, R3-02, zipkit·hanenc |
| R3-04 | `mdparse` | 엔진: CommonMark + GFM | 없음 |
| R3-05 | `docxwrite` | 엔진: 워드 작성기 | 없음 |
| R3-06 | `hwpxwrite` | 엔진: 한글(HWPX) 작성기 | 없음 |
| R3-07 | `aidoc` + `apps/aidoc` | 앱: AI 답변 → 한글·워드 | R3-04, R3-05, R3-06, zipkit (+ R3-02 검증) |
| R3-08 | `drawproof` | 엔진: 검증 가능한 추첨 | 없음 |
| R3-09 | `fairdraw` + `apps/fairdraw` | 앱: 추첨기 | R3-08 (+ xlsxread, hanenc) |
| R3-10 | `inkmask` | 엔진: 잉크 추출 | 없음 |
| R3-11 | `stampcut` + `apps/stampcut` | 앱: 도장 배경 제거 | R3-10, jpegmeta(R2-11) |
| R3-12 | `mailmerge` + `apps/mailmerge` | 앱: 문구 만들기 | hangulkit(R2-15), xlsxread(R2-01), hanenc |

## 출처

- 문서 비교 유료 프로그램(HWP 미지원): https://kmong.com/gig/723585 ; LibreOffice 문서 비교: https://help.libreoffice.org/latest/ko/text/shared/01/02240000.html ; 업로드형 비교: https://wavespeed.ai/ko/free-tools/document-compare
- AI 답변 붙여넣기: https://community.openai.com/t/chatgpt/1417787 , https://www.inflearn.com/community/questions/1396146/마크다운을-변환하는-방법-팁이-있을까요 , https://wikidocs.net/446028 , HWP 읽기 지원 https://byline.network/2026/04/17-563/
- 스위트: https://spec.commonmark.org/0.31.2/spec.json , https://github.com/github/cmark-gfm/blob/master/test/spec.txt , python-hwpx https://pypi.org/project/python-hwpx/
- 추첨 불신: https://news.tf.co.kr/read/ogmeta/2023363.htm , https://www.wikitree.co.kr/articles/1003099 , https://www.seoul.co.kr/news/1990/11/19/19901119005002
- 도장 배경 제거: https://kmong.com/gig/564780 , https://foxcg.com/online-stamp-making-sites/ , https://pixpretty.tenorshare.ai/ko/ai-insights/stamp-background-removal.html
