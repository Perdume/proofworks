# CANDIDATES-NONDEV-2 — 2회차: 사람들에게 도움 되는 도구 7개, 작업 15개

2026-12-09. 1회차(`CANDIDATES-NONDEV.md`, 안올림 4종)에 이어, 분야 제한 없이 수요가 있고 경쟁 도구가 비워 둔 자리를 골랐다.
사용자 지시에 따라 제품을 **엔진과 앱으로 잘게 나눠** 작업마다 스레드 하나가 맡는다(작업 15개).
공통 규칙은 1회차 `_common.md` 브리프와 `CANDIDATES-NONDEV.md` §5(안올림 규약: 단독 HTML, 인라인 WASM, 네트워크 0, 게이트)를 그대로 따른다.
실측 스크립트는 `research/nondev/probes2/`.

## 결론

| 순위 | 제품 | 누구의 어떤 문제 | 경쟁이 비워 둔 자리 | 근거·실측 |
|---|---|---|---|---|
| 1 | **엑셀 비교** | 명단·재고·정산 파일의 옛 판과 새 판에서 늘고 줄고 바뀐 줄을 찾기 | 크몽에 "엑셀 파일 비교 프로그램" 유료 의뢰가 여럿 팔린다. 엑셀의 Spreadsheet Compare는 Office Pro Plus 전용, 웹 도구는 파일 업로드(명단은 개인정보), AI 도구도 업로드 | 5만 행×8열 두 판을 키 열로 비교: 추가 600, 삭제 476, 바뀐 칸 2,000을 93 ms(Python). VLOOKUP으로는 35만 번 조회하고도 삭제된 줄은 따로 찾아야 함 |
| 2 | **엑셀 합치기** | 지점·반·월별로 흩어진 파일 수십 개를 한 표로 | Power Query는 비개발자에게 어렵고, 크몽에서 "주문엑셀 합치기" 프로그램이 팔린다. 머리글 순서가 다르거나 인코딩이 섞이면 매크로가 깨진다 | 엔진은 엑셀 비교와 공유(머리글 맞추기) |
| 3 | **양식 변환기** | 쇼핑몰 주문서를 택배 송장 업로드 양식으로, 인사 명단을 다른 시스템 양식으로 매번 손으로 옮김 | 사방넷·플레이오토 같은 월정액 SaaS, 크몽의 맞춤 매크로 의뢰. 무료로 "한 번 만든 변환 규칙을 계속 쓰는" 오프라인 도구가 없다 | 규칙은 사용자가 만들고 저장 → 마켓 양식이 바뀌어도 우리가 고칠 표가 없음(무관리) |
| 4 | **생기부 점검기** | 교사가 학교생활기록부 문장을 쓰며 나이스 바이트 한도와 기재 금지 사항(공인어학시험, 교외상, 논문, 특허, 대학명·기관명·상호명, 부모 지위 암시 등)을 확인 | 바이트 계산기는 많지만(devcomma, 유료 Pro 도구까지) **금지 사항 점검은 없다.** 학생 기록을 온라인 도구에 붙여 넣는 것 자체가 개인정보 문제 | 금지 목록은 기재요령(2024학년도 고등학교판)에 명시. 줄바꿈 바이트는 도구마다 1 또는 2로 갈려 기재요령 참고자료로 확정해야 함 |
| 5 | **공문서 표기 점검기** | 공무원·공공기관·학교 행정 직원이 날짜(`2026. 12. 9.`), 시각(`14:30`), 금액(`113,560원(금일십일만삼천오백육십원)`), 항목 기호 순서, `끝.` 표시, 붙임 형식을 손으로 맞춤 | 행정업무운영 편람과 교육청 안내 PDF가 규칙을 주지만 자동 점검기는 찾지 못했다(AI 작성 도구는 업로드형) | 규칙이 결정적이라 편람 예시를 그대로 적합성 픽스처로 쓸 수 있음 |
| 6 | **사진 용량·규격 맞추기** | 원서접수·채용·정부24에 "3.5×4.5cm, 200KB 이하" 사진을 올려야 함 | 상위 노출 도구(codia, smallpdf, miniwebtool 등)는 대부분 **업로드형**인데 증명사진은 얼굴 개인정보. 규격 크기와 용량을 한 번에 맞추는 무료 오프라인 도구가 드물다 | 브라우저만으로 413×531 사진을 200KB 이하로 8회 인코딩·28 ms, 12MP 원본도 385 ms. 캔버스 출력엔 위치정보(EXIF) 없음 |
| 7 | **비밀 가리개(개발자)** | 로그·설정·에러 메시지를 AI·이슈·메신저에 붙이기 전에 API 키·토큰을 가리기 | gitleaks·trufflehog는 저장소 스캔용 CLI(trufflehog 검증은 네트워크로 실제 API 호출). 붙여넣기용 오프라인 도구는 접두어 정규식뿐이라 문서 예시(`ghp_xxxx…`)와 진짜를 못 가른다 | GitHub 토큰 체크섬(CRC-32, base62 6자): 진짜 1만 개 전부 통과, 접두어만 같은 가짜·예시 100,004개 **0개 통과**, 한 글자 바꾼 토큰 0개 통과 |
| 8 | **한글 처리 라이브러리**(개발자, 보조) | 조사 선택(`{이름}이/가`), 초성 검색, 자모 분해·조합, 숫자→한글 금액, 로마자 표기, 자판 변환을 Rust·C·WASM에서 | 토스 es-hangul(JS)이 기준이고 Go·Dart·Elixir·Python 이식이 따로 나오는 중(수요 신호). 무의존 Rust/C ABI/WASM 판은 없어 보임 | 공문서 점검기의 금액 한글 변환과 생기부 점검기의 바이트 계산에 바로 씀 |

다음 회차 후보로 남긴 것: 카카오톡 대화 정리(내보내기 형식이 OS·버전마다 바뀜), 한국형 비밀번호 강도 검사(유출 목록 데이터 라이선스),
주소 라벨 인쇄(폼텍 무료 프로그램), 연락처 엑셀→vCard(앱 다수).

## 레드팀 메모

- 엑셀 비교·합치기·양식 변환은 1회차 엔진(hanenc, ooxml, zipkit)과 새 엔진 셋(xlsxread, tablediff, sheetmap)을 공유한다. 제품을 셋으로 나눠도 엔진 중복이 없다.
- 생기부 점검기와 공문서 점검기는 **해마다 바뀌는 규칙**이 약점이다. 규칙을 학년도·편람 판별 데이터 파일로 분리하고, 판마다 출처 쪽수를 붙여 갱신을 한 파일 수정으로 줄인다.
- 사진 도구의 핵심(인코딩)은 브라우저가 한다. Rust 엔진은 재인코딩 없이 메타데이터 제거·DPI 기록·방향 판독을 맡아 "화질 그대로 위치정보만 지우기"를 보탠다.
- 비밀 가리개는 proofkit MCP 스레드와 겹치지 않게 엔진·CLI·웹만 만들고, MCP 도구로 노출은 그 스레드에 요청한다.
- 한글 처리 라이브러리는 경쟁(다른 언어 이식)이 있어 8순위. 오라클은 es-hangul 저장소의 테스트 사례(공개 원본을 내려받아 고정 픽스처로)로 삼는다.

## 실측 (research/nondev/probes2/)

| 프로브 | 결과 |
|---|---|
| P7 `p7_secret.py` | GitHub 클래식 토큰(`ghp_` + 30자 + CRC-32 base62 6자): 정규식은 진짜·가짜를 모두 잡지만, 체크섬은 진짜 10,000/10,000, 가짜 0/100,004, 한 글자 변조 0/10,000. 토큰당 0.74 µs(Python) |
| P8 `p8_tablediff.py` | 5만 행×8열 키 비교: 추가 600, 삭제 476, 바뀐 칸 2,000(2,000행), 93 ms |
| P9 `p9_photo.js` | Chromium `OffscreenCanvas.convertToBlob` 이분 탐색 8회: 413×531을 200KB 이하 28 ms(실제 148KB, 품질 0.99), 50KB 이하 18 ms, 3000×2250을 500KB 이하 385 ms. 출력 JPEG에 APP1(EXIF) 없음 |

## 작업 15개와 순서

엔진을 먼저 병합하고 앱이 붙는다. 앱 스레드는 브리프에 적힌 엔진 API 계약을 가짜 구현으로 먼저 붙여 화면을 만들고, 엔진이 병합되면 갈아 끼운다.

| 작업 | 크레이트 | 종류 | 기다리는 것 |
|---|---|---|---|
| R2-01 | `xlsxread` | 엔진: 엑셀 셀 판독 | 없음 |
| R2-02 | `tablediff` | 엔진: 표 비교·합치기·머리글 맞추기 | 없음 |
| R2-03 | `sheetdiff` + `apps/sheetdiff` | 앱: 엑셀 비교 | R2-01, R2-02, 1회차 ooxml·zipkit·hanenc |
| R2-04 | `sheetmerge` + `apps/sheetmerge` | 앱: 엑셀 합치기 | R2-01, R2-02, 1회차 엔진 |
| R2-05 | `sheetmap` | 엔진: 양식 변환 규칙 | 없음 |
| R2-06 | `sheetform` + `apps/sheetform` | 앱: 양식 변환기 | R2-01, R2-05, 1회차 엔진 |
| R2-07 | `neiscount` | 엔진: 생기부 바이트·금지 사항 | 없음 |
| R2-08 | `saenggibu` + `apps/saenggibu` | 앱: 생기부 점검기 | R2-07 (+ R2-01 일괄 점검) |
| R2-09 | `gongmun` | 엔진: 공문서 표기 점검·수정 | 없음 (금액 한글 변환은 R2-15와 같은 결과여야 함) |
| R2-10 | `gongmunapp` + `apps/gongmun` | 앱: 공문서 점검기 | R2-09 |
| R2-11 | `jpegmeta` | 엔진: 사진 메타데이터 | 없음 |
| R2-12 | `photofit` + `apps/photofit` | 앱: 사진 용량·규격 맞추기 | R2-11 (+ zipkit 일괄 저장) |
| R2-13 | `secretscan` | 엔진: 비밀 키 탐지·검증 | 없음 |
| R2-14 | `secretmask` + `apps/secretmask` | CLI+앱: 비밀 가리개 | R2-13 |
| R2-15 | `hangulkit` | 엔진+C ABI/WASM: 한글 처리 | 없음 |

1회차 엔진에 필요한 추가 요청: ooxml 작성기의 셀 서식(배경색, 굵게, 텍스트 서식 `@`)과 여러 시트 → R2-03이 1회차 스레드 A에 요청.

## 출처

- 엑셀 비교 유료 의뢰: https://kmong.com/gig/820613 , https://kmong.com/gig/848581 ; 비교 방법 안내: https://dnublog.co.kr/excel-file-compare/ , https://www.datanumen.com/ko/blogs/11-best-compare-excel-tools-free/
- 주문서 합치기·송장 프로그램 의뢰: https://kmong.com/gig/832237 , https://kmong.com/gig/840409
- 생기부: 기재요령 2024학년도 고등학교 https://files-scs.pstatic.net/2025/02/18/au6W6sDXxm/2024학년도+학교생활기록부+기재요령(고등학교).pdf , 학교생활기록부 종합지원포털 https://star.moe.go.kr/web/contents/m10100.do , 바이트 계산기 https://tools.devcomma.com/calculators/neis-word-counter , https://mimmi.co.kr/%EB%82%98%EC%9D%B4%EC%8A%A4-%EB%B0%94%EC%9D%B4%ED%8A%B8-%EA%B3%84%EC%82%B0%EA%B8%B0-%EC%83%9D%EA%B8%B0%EB%B6%80/
- 공문서 표기: 경기도교육청 안내(행정업무운영 편람 기준) https://www.goe.go.kr/resource/old/BBSMSTR_000000000028/BBS_202412020400149880.pdf
- 사진 용량 도구: https://codia.ai/ko/tools/compress-image-to-200kb , https://smallpdf.com/kr/blog/compress-jpg-200-kb-online , https://miniwebtool.com/ko/증명사진-여권사진-만들기/
- GitHub 토큰 형식: https://github.blog/engineering/behind-githubs-new-authentication-token-formats/ , 구현 참고 https://docs.rs/crate/keyhog-scanner/0.5.39/source/src/checksum/github.rs
- es-hangul과 이식: https://cdn.jsdelivr.net/npm/es-hangul@2.3.8/README.md , https://pkg.go.dev/github.com/yms2772/gohangul , https://pub.dev/packages/kohangul
- HWP는 2026-04부터 ChatGPT·Gemini가 직접 읽는다(그래서 "HWP→AI 변환"은 후보에서 뺐다): https://byline.network/2026/04/17-563/
