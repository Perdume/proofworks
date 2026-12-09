# CANDIDATES-NONDEV — 비개발자용 제품 4선 (안올림 묶음)

2026-12-09. 저장소의 무의존 엔진 위에, 개발자가 아닌 사람이 매일 부딪히는 문제를 푸는 제품을 고른다.
기준은 "쉽게 만들 수 있는 것"이 아니라 **수요가 있고 경쟁 제품이 비워 둔 자리**다.
구현은 제품마다 별도 스레드가 맡는다(사용자 지시). 이 문서는 조사·선정·실측 결과와 네 스레드가 공유할 규약이다.
실측 스크립트는 `research/nondev/probes/`.

## 결론

| 순위 | 제품 | 누구의 어떤 문제 | 경쟁 제품이 비워 둔 자리 | 실측 핵심 수치 |
|---|---|---|---|---|
| 1 | **엑셀 깨짐 해결** (`csvfix`) | 쇼핑몰·은행·공공데이터에서 받은 CSV를 엑셀로 열면 한글이 깨지고 010·우편번호 앞 0, 주문번호 끝자리, `1-2` 같은 옵션값이 바뀐다 | 경쟁 도구와 블로그 안내는 **인코딩만** 고친다(메모장 ANSI 저장 등). 숫자 변형은 누구도 안 막고, ANSI 저장은 이모지·`—`·`•`를 조용히 `?`로 바꾼다. 온라인 변환기는 고객 개인정보가 든 파일을 서버로 올린다 | 2,000행 주문서에서 스프레드시트 기본 열기가 **22,011칸 중 6,765칸(30.7%)** 변경. 텍스트 보존 XLSX는 openpyxl·LibreOffice 재판독 **0칸 불일치** |
| 2 | **개인정보 가리개** (`kmask`) | 고객 응대 내용·명단을 ChatGPT 등 AI나 외주에 넘기기 전에 주민번호·전화·계좌를 가리고, AI 답을 받은 뒤 원래 값으로 되돌리고 싶다 | 해외 도구(Privatiser, PromptShield, PrivacyScrubber 등)는 미국식 식별자 중심이고 한국 번호를 **검증 없이 정규식**으로 잡는다. 국내 솔루션은 기업용 설치형·유료 | 단순 정규식은 개인정보 아닌 번호 1만 개 중 **60.4% 오탐**, 검증 규칙(날짜·성별자리·Luhn·바코드 제외)은 재현율 100% 유지하며 **1.0%** |
| 3 | **보내기 전 점검** (`sendcheck`) | 교사·공무원·사무직이 엑셀을 단톡방·홈페이지에 올렸는데 **숨긴 시트**에 학생 409명 명단·등급이 들어 있었다(제주 2024) | 개인정보위 안내는 "숨김 시트·행·열·메모·문서 속성을 직접 확인하라"고만 한다. MS 문서 검사는 숨긴 곳은 지우지만 그 안에 **개인정보가 있는지** 알려 주지 않고, 한셀·웹 사용자는 그마저 없다. 필터링 솔루션은 기관용 유료 | 숨김·매우 숨김 시트, 숨긴 열, `;;;` 서식, 메모, 작성자 속성을 표준 라이브러리 스캔으로 **6곳 모두 탐지**, 패키지 전체 개인정보 803건, 7 ms. 정규식 스캔은 속성 순서·네임스페이스에 깨짐 → 진짜 XML 토크나이저가 필요 |
| 4 | **압축파일 한글 이름 해결** (`zipfix`) | 맥에서 보낸 압축을 윈도우에서 풀면 이름이 `ㅂㅗㄱㅗㅅㅓ`처럼 자소분리되거나 깨지고, 윈도우에서 만든 압축은 맥에서 깨진다. `__MACOSX` 폴더도 딸려 온다 | 반디집·The Unarchiver·파일닉·zip-porter는 **설치형**이고 대개 한 방향만. 회사 PC는 설치가 막힌 곳이 많다. 브라우저에서 양방향으로 고치는 도구는 찾지 못했다 | 맥식 압축 5/5, 윈도우식 3/3 이름이 Python zipfile에서 깨짐(Info-ZIP unzip도 CP949 깨짐). 이름만 다시 쓰면 모든 판독기 정상, CRC 그대로. 200 MB·1,000개 항목 재작성 526 ms(Python) |

네 제품은 **"안올림"**(파일을 올리지 않는 사무 도구) 묶음으로 낸다. 각 도구는 HTML 파일 하나라서 받아 두고
더블클릭하면 인터넷 없이 동작하고, 파일은 그 컴퓨터 밖으로 나가지 않는다. 이 "안 올린다"는 점이 네 제품 모두의
경쟁 우위다(온라인 변환기는 업로드, 기업 솔루션은 설치·비용). 아티팩트(claude.ai 페이지)에서도 같은 파일이 돈다:
인라인 WASM이 아티팩트 뷰어 CSP에서 실행되는 것을 확인했다(P5).

---

## 1. 조사 방법

- 웹 검색으로 반복되는 한국어 질문·도움말·사고 기사를 찾고(수요), 상위 노출 도구가 무엇을 하고 무엇을 안 하는지 읽었다(경쟁).
- 저장소 엔진(csvguard, checksum, ipcanon 등)과 이 환경의 오라클(Python 3.13 + openpyxl 3.1.5 + pandas 3.0, LibreOffice
  headless, Info-ZIP zip/unzip, Node 22 ICU 78 = Unicode 17)로 6개 소형 실측을 돌렸다.
- 레드팀 기준(프로젝트 지침 Step 2를 비개발자 제품에 맞게 바꿈):
  (1) 이미 무료·무설치·오프라인으로 충분히 풀린 문제인가 (2) 6일 자율 루프로 결실 가능한가
  (3) 저장소의 검증 엔진이 경쟁력으로 직결되나 (4) AI·서버 없이 5년 이상 쓰일 수요가 있나(유지보수 없이 낡지 않나).

## 2. 후보 12개와 레드팀

| # | 후보 | 수요 근거 | 판정 |
|---|---|---|---|
| 1 | 엑셀 깨짐 해결 (CSV 인코딩 + 숫자·날짜 변형 방지 XLSX) | "CSV 한글 깨짐" 안내 글이 끝없이 나오고, 카페24 등 쇼핑몰 도움말과 MS 공식 문서가 앞자리 0·15자리 제한을 따로 다룸 | **통과** |
| 2 | 압축파일 한글 이름 해결 (맥↔윈도우) | Apple 커뮤니티 질문이 macOS 26 타호 이후에도 계속, 유료 맥 앱 존재 | **통과** |
| 3 | 개인정보 가리개 (AI·외부 공유 전, 복원 가능) | 개인정보위 생성형 AI 안내서(2025-08), AI 입력 정보 책자(2026-05), 해외 확장 프로그램 다수 | **통과** |
| 4 | 보내기 전 점검 (엑셀 숨은 곳 개인정보) | 숨긴 탭으로 학생 409명 정보 유출(2024-03), 개인정보위 노출방지 수칙이 숨김 시트·행·열·메모·속성 점검을 요구 | **통과** |
| 5 | 사진 위치정보(EXIF) 지우개 | 중고거래·SNS 위치 노출 기사 다수 | 탈락 (1): iOS 공유 시트 "위치" 끄기, 갤럭시 "위치 데이터 삭제"가 주 경로를 이미 덮음. 무료 도구 다수 |
| 6 | HEIC→JPG 오프라인 변환 | 아이폰 사진을 윈도우에서 못 엶 | 탈락 (2): HEVC 디코더를 무의존으로 6일 안에 검증 가능하게 만들 수 없음 |
| 7 | 오프라인 PDF 합치기·나누기 | 수요 최상위 | 탈락 (1)(3): iLovePDF, PDF24 오프라인, macOS 미리보기 등 포화. 저장소 엔진과 무관 |
| 8 | 만료 없는 정적 QR 생성기 | 무료 생성기가 동적 QR로 만들고 체험 끝나면 끊기는 불만(Trustpilot, MS 커뮤니티 2026) | 탈락 (1): QRCode Monkey·GoQR가 이미 무료 정적 QR. 차별점이 "신뢰"뿐 |
| 9 | SMI↔SRT 자막 변환·깨짐 해결 | TV·Plex 자막 깨짐 질문 | 탈락 (1)(4): 팟플레이어 내장, devcomma·onebit 웹 변환기. 수요 감소 중 |
| 10 | 문자 발송 바이트 계산기(EUC-KR 90/2000) | 마케터 수요 | 탈락 (1): 계산기 다수, 제품으로 너무 작음 |
| 11 | 영업일·D-day 계산기(음력 공휴일·대체공휴일) | 실무 수요 | 탈락 (4): 임시공휴일이 수시 지정돼 표를 계속 고쳐야 함 → 무관리 5년 불가 |
| 12 | 스미싱 링크 해부기(urlguard·idnaguard 기반) | 스미싱 피해 | 탈락 (4)+위험: 진짜 판정엔 평판 데이터가 필요(KISA 118·보호나라 무료). 구조 분석만으로 "안전해 보임"이라 말하면 해가 됨 |

## 3. 실측 (research/nondev/probes/)

| 프로브 | 무엇을 | 결과 |
|---|---|---|
| P1 `p1_excel.py` | 2,000행 한국형 주문서 CSV(UTF-8)를 LibreOffice 기본 가져오기로 열어 저장, 원래 문자열과 비교. 그리고 "안전한 숫자만 숫자, 나머지는 문자열" XLSX를 직접 써서 재판독 | 6,765/22,011칸(30.7%) 변경: 주문번호(20자리) 100% 끝자리 손실, 휴대폰 100% 앞 0 삭제, 상품코드 82%(`1E5`→100000, `00123`→123), 우편번호 39%, 옵션 17%(`1-2`→날짜). **엑셀은 15자리 초과(카드번호 16자리)도 끝자리를 0으로 바꾸므로(MS 문서) 이 수치는 하한.** 텍스트 보존 XLSX: openpyxl 0, LibreOffice 재출력 0 불일치, 177 KB, 33 ms |
| P2 `p2_cp949.py` | 브라우저가 쓰는 WHATWG index-euc-kr, Microsoft CP949.TXT, Python cp949를 2바이트 조합 전수 비교 | 셋 다 17,048쌍 **완전 일치**, 한글 11,172자 전부 포함. 조밀 디코드 표 47,880 B + 역표 68,192 B. CP949로 못 쓰는 흔한 문자: 이모지, `✔`, `•`, `‧`, `—`(em dash), `–`, `©`, `⑳` → "메모장 ANSI 저장" 해법이 이 문자들을 `?`로 잃는다 |
| P3 `p3_zip.py` | 맥 Finder식(UTF-8 NFD, 플래그 없음, `__MACOSX`·`._`·`.DS_Store`)과 한국어 윈도우 탐색기식(CP949, 플래그 없음) 압축을 만들어 판독기별 이름 확인, 이름만 재작성 | Python zipfile은 맥식 5/5, 윈도우식 3/3 깨짐. Info-ZIP unzip은 CP949 이름 깨짐. 재작성(NFC UTF-8 + 비트 11, 찌꺼기 제거) 후 모두 정상, `testzip()` CRC 정상. 200 MB·1,000항목 526 ms(381 MB/s, Python) |
| P4 `p4_pii.py` | 주민번호(2020년 10월 이후 무작위 뒷자리 30% 포함)·휴대폰·카드 6,000건 + 비개인정보 번호 10,000건(상품 바코드 880…, 운송장, 주문번호, 사업자번호, 무작위 16자리) | 단순 정규식: 재현율 100%, **오탐 60.4%**. 검증 규칙: 재현율 100%, **오탐 1.0%**(남은 것은 Luhn이 우연히 맞는 16자리, 문맥어로 더 줄일 수 있음). 핵심 함정: 한국 상품 바코드 `880…`(13자리)는 날짜·성별자리 검사를 통과해 주민번호처럼 보인다 → EAN-13 검사로 제외. 2020-10 이후 주민번호는 검증숫자가 없어 체크섬을 필수로 하면 놓친다. Python 21 MB/s |
| P5 `p5_wasm_in_artifact.html` | Rust cdylib WASM을 base64로 HTML에 넣어 아티팩트로 게시, 실제 뷰어로 열기 | `WASM OK` 출력, 콘솔 오류 0 → 각 제품의 라이브 데모를 아티팩트로 낼 수 있다. 내려받기는 `downloads` 기능 선언으로 |
| P6 `p6_sendcheck.py` | 보이는 시트는 평범하고, 숨김·매우 숨김 시트, 숨긴 열, `;;;` 서식, 메모, 작성자 속성에 개인정보를 둔 xlsx | 6곳 모두 탐지, 개인정보 형태 803건, 7 ms. 첫 시도의 정규식은 openpyxl의 속성 순서·네임스페이스 선언 때문에 숨김 시트와 작성자를 놓쳤다 → 제품은 XML 토크나이저로 읽어야 한다 |

---

## 4. 선정 제품 상세

### ① 엑셀 깨짐 해결 — `csvfix` (1순위)

**1. 한 줄 정의 및 엔진-도구 결합.** CSV(어느 인코딩이든)를 넣으면 무엇이 깨질지 먼저 보여 주고, 한글과 모든 값이
그대로인 엑셀 파일(.xlsx)이나 목적지에 맞는 CSV(엑셀용 UTF-8 BOM, 옛 업로드 시스템용 CP949, 웹용 UTF-8)로 바꿔 주는 오프라인 도구.
엔진: `hanenc`(인코딩 판별, CP949 코덱 전수 검증, Unicode 17 NFC/NFD), `ooxml`(텍스트 보존 SpreadsheetML 작성기), `zipkit`(zip+deflate, ④가 만듦),
`csvguard`(구분자 일반화 리더의 차분 기준).

**2. 레드팀 통과 근거.** 상위 노출 해법은 인코딩만 다룬다(메모장 ANSI 저장 4단계, 문자열 인코딩 변환기). 앞자리 0·15자리·날짜 변형은
"텍스트 가져오기 마법사에서 열마다 텍스트 지정"이라는 비개발자에게 어려운 절차뿐이다. CP949 저장 시 사라지는 문자를 알려 주는 도구는 없다.
고객 명단·주문서를 올리는 온라인 변환기는 개인정보 처리 위탁 문제다.

**3. Micro-PoC.** P1, P2 참고. 텍스트 보존 규칙("정규형 10진수이고 유효숫자 15자리 이하일 때만 숫자, 나머지는 원문 문자열")으로 2,000행 0칸 불일치.

**4. 자동 판정 게이트 (`make verify.csvfix`, `make verify.hanenc`, `make verify.ooxml`).**
- hanenc: 2바이트 32,256쌍 디코드와 유니코드 스칼라 전체 인코드가 WHATWG index-euc-kr와 일치(기록된 다이제스트, verify-full은 원본 재다운로드 + Python cp949 + Node TextDecoder 재대조).
  모든 코드포인트의 NFC/NFD가 UCD 17.0과 일치, NormalizationTest-17.0 전 줄 통과(verify-full). 인코딩 판별 코퍼스 정답률 기록.
- ooxml: 무작위 표 1만 개(제어문자, 리터럴 `_x000D_`, 앞뒤 공백, 32,767자 셀, CJK·이모지)를 xlsx로 쓰고 자체 리더 + (verify-full) openpyxl·LibreOffice로 다시 읽어 **0칸 불일치**.
- csvfix: 진단기(앞자리 0, 12자리 이상 지수 표시, 15자리 초과 손실, 날짜·시각·지수·퍼센트처럼 바뀔 값, 수식 시작 문자, CP949 불가 문자, 열 수 불일치)가
  고정 코퍼스의 기대 결과와 일치. 쉼표 입력에서 리더가 csvguard와 전수(짧은 문서) 일치. 결과 HTML 하나를 Node로 띄워 픽스처 왕복 바이트 일치.
  verify-full: Playwright로 파일 놓기 → 변환 → 내려받기 바이트 비교, 네트워크 요청 0건.

**5. 핵심 반복 루프.** (a) 적대적 표 생성 → xlsx → 3개 판독기 재판독 → 이스케이프·타입 규칙 수정. (b) 실제와 닮은 CP949/UTF-8 혼합 파일(짧고 모호한 것 포함)
→ 판별 오답 → 규칙 수정. (c) LibreOffice 가져오기가 바꾸는 값 목록과 진단기 예측의 차이 → 진단 규칙 보정(엑셀 고유 규칙은 MS 문서 근거로 따로 표기).

### ② 개인정보 가리개 — `kmask` (2순위)

**1. 정의.** 글이나 CSV를 붙여 넣으면 한국 개인정보를 검증해서 찾고 세 방식으로 가린다: 표시제한(`홍*동`, `010-****-5678`, `900101-1******`),
전체 가리기(`[주민번호]`), 복원 가능한 가명(`[이름_1]`, 같은 값은 같은 토큰). AI 답을 "복원" 칸에 넣으면 원래 값으로 되돌린다. 대응표는 그 탭 메모리에만 있다.
엔진: `kpii`(정규식 크레이트 없이 손으로 쓴 스캐너 + 검증기), 주소·IP 등은 저장소 `ipcanon` 활용 가능.

**2. 레드팀 통과 근거.** 해외 도구는 한국 식별자를 검증하지 않아 오탐이 커서(P4: 60%) 실무에서 쓰기 어렵고, 한국 바코드·운송장·주문번호가 주민번호·카드로 잡힌다.
국내는 기업 DLP(설치·유료). 개인정보위가 2025-08 생성형 AI 안내서, 2026-05 AI 입력 정보 책자를 내며 "입력 전 가명처리"를 권고 → 수요가 제도로 뒷받침된다.

**3. Micro-PoC.** P4. 주민번호: 날짜 유효 + 7번째 자리 1~8 + (검증숫자 일치 시 높은 확신, 2020-10 이후 번호는 불일치가 정상이라 필수 아님) + 880 바코드 제외.

**4. 게이트 (`make verify.kpii`, `make verify.kmask`).** 종류별 합성 코퍼스(검증숫자가 맞는 생성기)와 음성 코퍼스(바코드, ISBN, 운송장, 주문번호, 날짜, 금액, 사업자번호)에서
검증 범주 재현율 100%, 범주별 오탐 상한(예: 1%)을 기록값으로 고정. `restore(mask(x)) == x`를 무작위 문서 10만 개로. 토큰 변형(공백, 전각 괄호) 복원 허용 테스트.
WASM 처리량 하한(예: 20 MB/s). 표시제한 형식이 안내서 예시와 일치.

**5. 반복 루프.** 새 음성 패턴(실무 번호 체계) 수집 → 오탐 → 문맥어·형식 규칙 추가 → 재현율 유지 확인. 범주: 주민·외국인등록번호, 휴대전화·일반전화(+82),
이메일, 카드(Luhn+IIN), 계좌(은행별 형식+문맥), 사업자등록번호(검증숫자), 여권(구·신형), 운전면허(지역코드), 차량번호, IP, 도로명·지번 주소, 이름(문맥·CSV 머리글 기반).

### ③ 보내기 전 점검 — `sendcheck` (3순위)

**1. 정의.** 엑셀(.xlsx) 파일을 놓으면 눈에 안 보이는 곳(숨김·매우 숨김 시트, 숨긴 행·열·너비 0 열, 필터로 가린 행, `;;;` 서식, 흰 글씨, 메모·스레드 메모,
피벗 캐시에 남은 원본 데이터, 외부 링크, 문서 속성의 작성자·회사, 포함된 개체·이미지 위치정보)을 모두 열어 개인정보가 있는지 보여 주고,
그 부분을 걷어 낸 "보내도 되는 사본"을 만든다. 이어서 .docx/.pptx(변경 내용 추적, 숨긴 글자, 발표자 메모), HWPX(OWPML)로 넓힌다.
엔진: `ooxmlscan`(XML 토크나이저 + 부분별 검사기), `zipkit`(inflate, ④), `kpii`(②).

**2. 레드팀 통과 근거.** 실제 사고(숨긴 탭 학생 409명, 2024-03)와 개인정보위 노출방지 수칙이 같은 점검 목록을 요구하는데, 무료·무설치로 "숨은 곳 + 그 안의 개인정보"를
한 번에 보여 주는 도구가 없다. MS 문서 검사는 숨은 곳을 지울 뿐 내용 판정이 없고, 피벗 캐시는 다루지 않으며, 한셀·웹 사용자는 쓸 수 없다.

**3. Micro-PoC.** P6. 6곳 전부 탐지 7 ms. 정규식 스캔의 실패(속성 순서) → 토크나이저 필요성 확인.

**4. 게이트 (`make verify.ooxmlscan`, `make verify.sendcheck`).** 숨김 장소별 픽스처(openpyxl, LibreOffice, 손으로 쓴 XML로 생성; 피벗 캐시·외부 링크·스레드 메모 포함)에서 탐지 100%.
깨끗한 사본을 다시 검사하면 제거 대상 0건이고, LibreOffice headless 변환과 openpyxl 열기가 성공. XML 토크나이저·inflate 퍼징 무패닉, 압축 폭탄 상한(해제 크기·비율).

**5. 반복 루프.** 숨김 장소 목록(엑셀 기능별) × 생성기 → 놓친 곳 → 검사기 추가. 사본 생성 시 수식이 참조하는 숨김 시트 등 깨지는 경우 → 경고·대안(값 마스킹) 규칙.

### ④ 압축파일 한글 이름 해결 — `zipfix` (4순위)

**1. 정의.** 압축파일을 놓으면 항목마다 이름 인코딩을 판별(UTF-8 플래그, Info-ZIP 유니코드 경로 0x7075, 유효 UTF-8, CP949, CP437)해 전후를 보여 주고,
데이터는 한 바이트도 건드리지 않은 채 이름만 NFC UTF-8(+플래그) 또는 옛 윈도우용 CP949로 다시 쓴다. `__MACOSX`·`._*`·`.DS_Store`·`Thumbs.db` 제거,
윈도우 금지 문자·예약 이름(`: * ? " < > |`, 끝 마침표, `CON` 등) 정리, `../`·절대 경로 항목 무력화. 폴더를 놓으면 NFC 이름으로 새 압축을 만든다.
엔진: `zipkit`(리더·재작성기·작성기·deflate·inflate, ZIP64), `hanenc`(①).

**2. 레드팀 통과 근거.** 수요는 크지만 반디집(윈도우)·The Unarchiver·파일닉·zip-porter(맥)가 설치형으로 상당 부분 덮는다 → 4순위. 그래도 설치가 막힌 회사 PC,
받는 사람이 고치는 경우와 보내는 사람이 고치는 경우를 한 페이지에서 모두 푸는 도구는 없다.

**3. Micro-PoC.** P3.

**4. 게이트 (`make verify.zipkit`, `make verify.zipfix`).** 재작성 후 모든 항목 데이터 바이트 동일(CRC 재계산), Python zipfile·Info-ZIP unzip(+있으면 bsdtar·7z)이 의도한 이름을 나열.
deflate 출력이 무작위 입력 1만 개 + 코퍼스에서 zlib 해제로 원본과 동일. 잘리거나 악의적인 아카이브 퍼징 무패닉, 메모리 상한. ZIP64(4 GiB 초과, 희소 파일로 합성)는 verify-full.

**5. 반복 루프.** 실제 프로그램이 만든 압축 형태(맥 Finder, 윈도우 탐색기, 알집·반디집, 7-Zip, Info-ZIP, Python, Java) 재현 → 판별 오답·판독기 거부 → 규칙 수정.

---

## 5. 네 스레드 공통 규약

**묶음 이름과 약속.** 안올림(Anollim): "파일을 올리지 않는 사무 도구". 화면 머리에 묶음 이름, 도구 이름, "파일이 이 컴퓨터 밖으로 나가지 않아요" 표시.
한국어 화면이 기본. 큰 파일 놓기 영역 → 진단 요약(무엇이 왜 문제인지 평이한 말로) → 전후 미리보기 → 결과 받기. 같은 구조로 네 도구가 한 가족처럼 보이게 한다.

**저장소 배치.**
- 엔진(외부 의존 0, `no_std`+alloc, `forbid(unsafe_code)`, wasm32 빌드, CLI 하나, README, Makefile verify/verify-full):
  `crates/hanenc`, `crates/ooxml`(작성기), `crates/zipkit`, `crates/kpii`, `crates/ooxmlscan`(판독·검사기).
- 제품(번들, `[package.metadata.proofworks] bundle = true`, 워크스페이스 크레이트에만 의존): `crates/csvfix`, `crates/kmask`, `crates/sendcheck`, `crates/zipfix`.
  각 제품 크레이트에 CLI와 WASM 내보내기 모듈(`#![deny(unsafe_code)]`, 내보내기 모듈만 `allow`, k8squantity-ffi 방식)을 둔다.
- 앱: `apps/<제품>/src/`(index.html, app.js, style.css), `apps/<제품>/build.py`(WASM base64 + CSS + JS를 넣어 `apps/<제품>/dist/<제품>.html` 한 파일 생성),
  `apps/<제품>/tests/`(Node로 dist 안의 WASM과 같은 글루 코드를 돌리는 테스트, Playwright e2e). 루트 Makefile은 `crates/*/Makefile`만 찾으므로 제품 크레이트의 `verify`가 앱 빌드·테스트까지 부른다.

**WASM 호출 규약.** `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, 연산마다 `op_<이름>(in_ptr, in_len, opt_ptr, opt_len) -> u64`(상위 32비트 포인터, 하위 32비트 길이).
결과 버퍼는 `[u32 LE: JSON 길이][JSON 메타데이터][이진 결과]`. JS 글루는 `call(op, bytes, opts) -> { meta, data }` 하나로 감싼다.
제품 크레이트는 wasm32-unknown-unknown에서 std를 써도 된다(엔진은 no_std).

**배포와 "안 올림" 증명.**
- 단독판 `dist/<제품>.html`: 외부 주소 0개, `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; img-src data: blob:">`로
  네트워크를 아예 막는다. file://로 열어도 동작. verify-full의 Playwright가 요청 0건을 확인.
- 아티팩트판 `dist/<제품>.artifact.html`: CSP 메타 없이(뷰어가 자체 CSP를 씀) 같은 내용. 게시 후 `downloads` 기능을 선언하고
  `await window.claude?.use?.('downloads')`가 있으면 `save({filename, data})`, 없으면 blob `<a download>`.
- 크기 예산: dist HTML 1.5 MB 이하.

**게이트 공통.** 빠른 `verify`는 네트워크·LibreOffice 없이(기록된 다이제스트로) 4 vCPU 60초 이내. 살아 있는 오라클(Python zipfile·openpyxl, LibreOffice headless,
Info-ZIP, Node TextDecoder, unicode.org·WHATWG 원본)과 Playwright e2e는 `verify-full`. 오라클 생성 스크립트는 `research/<크레이트>/`.

**소유와 순서(스레드 간 충돌 방지).** 남의 크레이트는 고치지 않고, 필요한 변경은 그 스레드에 요청한다. 엔진은 작은 PR로 먼저 병합하고 기다리는 스레드에 알린다.

| 스레드 | 소유 | 먼저 병합할 것 | 기다리는 것 |
|---|---|---|---|
| A 엑셀 깨짐 해결 | hanenc, ooxml, csvfix, apps/csvfix | hanenc (B·D가 씀) | zipkit 작성기·deflate (D) |
| B 개인정보 가리개 | kpii, kmask, apps/kmask | kpii (C가 씀) | hanenc (CP949 CSV 읽기, 선택) |
| C 보내기 전 점검 | ooxmlscan, sendcheck, apps/sendcheck | ooxmlscan | zipkit inflate (D), kpii (B) |
| D 압축파일 한글 이름 | zipkit, zipfix, apps/zipfix | zipkit (A·C가 씀) | hanenc (A) |

기다리는 동안 할 일이 충분하다: A는 hanenc·ooxml·진단기, B는 kpii 전체, C는 XML 토크나이저·검사기(부분 이름→바이트 맵 위에서), D는 zipkit 전체.

## 출처

- CSV 한글 깨짐 해법(메모장 ANSI 저장): https://bluesharehub.com/excel-csv-korean-fix/
- 인코딩 변환 웹 도구(숫자 변형 미처리): https://tools.devcomma.com/tools/string-encoding-converter
- 엑셀 앞자리 0·큰 숫자: https://support.microsoft.com/excel/keeping-leading-zeros-and-large-numbers , https://www.oppadu.com/formulas/number-e-notation-fix/ , https://support.cafe24.com/hc/ko/articles/8466598379545
- 맥 자소분리: https://discussions.apple.com/thread/256199408 , https://discussionskorea.apple.com/thread/256236528 , 파일닉(App Store) https://apps.apple.com/kr/app/id6740508269 , zip-porter https://github.com/nlink-jp/zip-porter , https://dev.classmethod.jp/articles/mac-zip-character-corruption-ocp932/
- 개인정보위 생성형 AI 안내서: https://www.korea.kr/news/policyNewsView.do?newsId=156641502 , https://byline.network/2025/08/6-277/ ; AI 입력 정보 책자(2026-05): https://v.daum.net/v/20260519222300715
- 해외 AI 입력 전 가리기 도구: https://addons.mozilla.org/firefox/addon/privatiser/ , https://dev.to/moxno/how-i-built-a-zero-server-pii-scrubber-for-chatgpt-it-works-in-airplane-mode-21gl , https://chromewebstore.google.com/detail/rescriber/oglddlncokahjddccgjnnpdlgdbijcbl
- 숨긴 탭 유출 사고: http://www.boannews.com/news/articleView.html?idxno=127774 ; 노출방지 수칙: https://www.korea.kr/multi/visualNewsView.do?newsId=148974733
- QR 만료 불만: https://techcommunity.microsoft.com/discussions/windows11/what-is-the-best-qr-code-generator-without-expiration/4505070/replies/4548989
- 사진 위치정보: https://m.boannews.com/html/detail.html?idx=139579
- 자막 변환기: https://www.onebit.co.kr/143
- 표준 자료: https://encoding.spec.whatwg.org/index-euc-kr.txt , https://www.unicode.org/Public/MAPPINGS/VENDORS/MICSFT/WINDOWS/CP949.TXT , https://www.unicode.org/Public/17.0.0/ucd/
