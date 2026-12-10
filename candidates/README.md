# candidates/: 무엇을 만들지 고른 기록

이 폴더는 회차마다 "무엇을 만들까"를 조사하고 고른 보고서를 모은다. 보고서는 62개다.
개발자 도구·연구 회차는 `CANDIDATES.md`(1차)와 `CANDIDATES-<N>.md`(2~50차)다.
비개발자용 도구 회차는 `CANDIDATES-NONDEV.md`(1회차)와 `CANDIDATES-NONDEV-<N>.md`(2~12회차)다.
처음 읽는다면 아래 "지금 열려 있는 후보"만 보면 된다. 어느 회차가 무엇을 골랐는지는 "회차별 목록"에 있다.
실측과 근거가 궁금할 때만 회차 파일을 연다. 구현 현황은 [PROGRESS.md](../PROGRESS.md), 남은 빈틈은 [GAPS.md](../GAPS.md)에 있다.

상태는 네 가지로 적는다.

- `main`: 크레이트가 main에 있다. 이름을 누르면 `crates/<이름>`으로 간다.
- `진행 중`: 다른 브랜치(`claude/<이름>-core`)에서 만들고 있다.
- `시작 전`: 회차가 골랐지만 아직 크레이트가 없다.
- `보류`·`탈락`: 보고서가 미루거나 뺐다. 이유는 보고서에 있다.

## 지금 열려 있는 후보

2026-12-10 기준 17개이고, 모두 비개발자용 도구다. 개발자 도구·연구 회차(1~50차)가 고른 후보는 전부 main에 있다.
작업 번호(R4-05 등)와 브리프 파일 이름은 [CANDIDATES-NONDEV-INDEX.md](CANDIDATES-NONDEV-INDEX.md)에 있다.

| 후보 | 회차 | 무엇 | 종류 | 상태 |
|---|---|---|---|---|
| icskit | [비개발 4회차](CANDIDATES-NONDEV-4.md) | 달력 파일(.ics)을 쓰고 읽고 검사한다 | 엔진 | 진행 중 |
| vcardkit | [비개발 4회차](CANDIDATES-NONDEV-4.md) (2·3회차가 다음으로 미룸) | 연락처 파일(.vcf)을 쓰고 읽는다 | 엔진 | 진행 중 |
| pwko | [비개발 4회차](CANDIDATES-NONDEV-4.md) (2·3회차가 다음으로 미룸) | 한국 사용자에 맞춘 비밀번호 강도 검사와 데모 | 엔진 | 진행 중 |
| treeflat | [비개발 4회차](CANDIDATES-NONDEV-4.md) (3회차가 다음으로 미룸) | JSON·XML을 표로 펼친다 | 엔진 | 진행 중 |
| mailmerge | [비개발 3회차](CANDIDATES-NONDEV-3.md) | 이름을 넣은 문자·메일 문구를 만든다. 조사는 자동 | 앱 | 시작 전 |
| tophone | [비개발 4회차](CANDIDATES-NONDEV-4.md) (2·3회차가 다음으로 미룸) | 엑셀 일정·명단을 휴대폰 달력·연락처로 | 앱 | 시작 전 (icskit·vcardkit 다음) |
| labelprint | [비개발 4회차](CANDIDATES-NONDEV-4.md) (2·3회차가 다음으로 미룸) | 주소 라벨·봉투 인쇄 | 앱 | 시작 전 |
| apidata | [비개발 4회차](CANDIDATES-NONDEV-4.md) (3회차가 다음으로 미룸) | 공공데이터 JSON·XML을 엑셀로 | 앱 | 시작 전 (treeflat 다음) |
| filelock | [비개발 6회차](CANDIDATES-NONDEV-6.md) | 파일 암호 열기·걸기 | 앱 | 시작 전 |
| payslip | [비개발 6회차](CANDIDATES-NONDEV-6.md) | 급여명세서를 사람별로 나눠 보낸다 | 앱 | 시작 전 |
| shipform | [비개발 6회차](CANDIDATES-NONDEV-6.md) | 주문서를 택배 양식으로 | 앱 | 시작 전 |
| depositmatch | [비개발 6회차](CANDIDATES-NONDEV-6.md) | 입금 내역과 주문을 맞춘다 | 앱 | 시작 전 |
| pdfshrink | [비개발 7회차](CANDIDATES-NONDEV-7.md) | PDF 용량 줄이기·스캔 정리 | 앱 | 시작 전 |
| copycheck | [비개발 8회차](CANDIDATES-NONDEV-8.md) | 과제끼리 베낀 곳을 찾는다 | 앱 | 시작 전 |
| pdftable | [비개발 9회차](CANDIDATES-NONDEV-9.md) | PDF 표를 엑셀로 | 앱 | 시작 전 |
| piscan | [비개발 9회차](CANDIDATES-NONDEV-9.md) | 내 PC에서 개인정보가 든 파일을 찾는다 | 앱 | 시작 전 |
| docfill | [비개발 9회차](CANDIDATES-NONDEV-9.md) | 명단으로 워드·한글 문서를 채운다 | 앱 | 시작 전 |

시작 전인 앱 13개 중 11개는 쓰는 엔진이 이미 main에 있다. 일부는 엔진에 API를 더해야 한다(회차 문서의 작업 표).
tophone은 icskit·vcardkit을, apidata는 treeflat을 기다린다.
개발자 도구 쪽에 남은 일(요청 단위 `http` 검사, 웹 플레이그라운드, 느린 엔진 네 곳)은 후보가 아니라 빈틈이라 [GAPS.md](../GAPS.md) G33에 있다.

### 보류해 둔 후보

보고서가 고르지 않고 미뤄 둔 것이다. 다시 고를 때 해당 회차 문서에서 시작한다.

| 후보 | 회차 | 무엇 | 미룬 이유 |
|---|---|---|---|
| zipcanon | [1차](CANDIDATES.md) 예비 1순위 | ZIP을 한 가지로만 읽게 하는 검증기 | ZIP 해석 차이는 논문과 PyPI 규칙이 이미 정리했다 |
| dec754 | [1차](CANDIDATES.md) 예비 2순위 | IEEE 754 decimal64·128 | 같은 일을 하는 `ferrodec`가 이미 있다 |
| 그룹 순환 편성 | [2차](CANDIDATES-2.md) | 같은 사람끼리 다시 만나지 않게 모둠을 돌린다 | 개발자 실무와 거리가 멀다 |
| yamldiff | [4차](CANDIDATES-4.md) 예비 | YAML 엔진끼리 다르게 읽는 곳을 잡는 린터 | 잘 알려진 문제라 난제 축이 약하다 |
| CPE | [31차](CANDIDATES-31.md), [32차](CANDIDATES-32.md) | 취약점 피드의 제품 식별자(cpe:2.3) | 믿을 만한 오라클이 없다 |
| blockplan | [비개발 12회차](CANDIDATES-NONDEV-12.md) | 고교학점제 선택과목 블록·분반 편성 | 사용자가 스레드를 줄이라고 해 구현을 요청하지 않았다. 실측은 [probes12](../research/nondev/probes12/) |
| examslot | [비개발 12회차](CANDIDATES-NONDEV-12.md) | 지필고사 시간표 | blockplan과 같다 |
| 학점제 편성 도우미 | [비개발 12회차](CANDIDATES-NONDEV-12.md) | 위 둘을 묶은 앱 | blockplan과 같다 |

비개발 회차 문서에는 "다음 회차 후보"나 "미룬 후보"가 더 있다(대진표, 주소 정제 등). 이유는 각 문서에 있다.

## 회차별 목록

### 개발자 도구·연구 회차 (1~50차)

날짜는 2026년이다. 크레이트 이름에 링크가 있으면 main에 있다.

| 회차 | 날짜 | 주제 | 고른 후보와 상태 |
|---|---|---|---|
| [1](CANDIDATES.md) | 12-08 | 첫 4선: 난제 결과와 도구를 함께 | [tarsync](../crates/tarsync), [covarr](../crates/covarr), [medianet](../crates/medianet), [sortnet](../crates/sortnet): main. 기록 도전은 [GAPS.md](../GAPS.md) G3(covarr)·G6(sortnet, 보류)과 [OP-01](../research/open-problems/OP-01-maj7-exact.md)(medianet). 예비 zipcanon·dec754: 보류. 예비 dotenv-canon은 2차가 골랐다 |
| [2](CANDIDATES-2.md) | 12-08 | 개발자가 매일 쓰는 포맷의 해석 차이 | [ignorespec](../crates/ignorespec), [fastdate](../crates/fastdate), [cronspec](../crates/cronspec), [patchguard](../crates/patchguard), [dotenv-canon](../crates/dotenv-canon): main. 그룹 순환 편성: 보류. JSON 정규화: 보류했다가 36차가 만듦 |
| [3](CANDIDATES-3.md) | 12-09 | 실수 출력 증명, 글롭 | [floatproof](../crates/floatproof): main. 글롭은 ignorespec에 합쳤다. imgref: 보류했다가 23차가 만듦. JSON 정규화·npm 범위: 탈락(구현끼리 이미 일치)했다가 36차 jcs, 27차 semverreq가 만듦 |
| [4](CANDIDATES-4.md) | 12-09 | Terraform HCL, k8s 수량 | [hclguard](../crates/hclguard), [k8squantity](../crates/k8squantity): main. 예비 yamldiff: 보류(난제 축이 약함) |
| [5](CANDIDATES-5.md) | 12-09 | Dockerfile, git 설정 | [dockerguard](../crates/dockerguard), [gitconfig](../crates/gitconfig): main |
| [6](CANDIDATES-6.md) | 12-09 | URL 호스트 해석 차이(SSRF) | [urlguard](../crates/urlguard): main. JSON Patch: 탈락(이미 해결)했다가 34차가 만듦 |
| [7](CANDIDATES-7.md) | 12-09 | Content-Type 해석 | [mimeguard](../crates/mimeguard): main |
| [8](CANDIDATES-8.md) | 12-09 | data: URL | [dataurlguard](../crates/dataurlguard): main |
| [9](CANDIDATES-9.md) | 12-09 | OS가 실제로 접속하는 IP | [ipresolve](../crates/ipresolve): main. Structured Fields: 탈락(성숙한 파서가 많음)했다가 32차가 만듦 |
| [10](CANDIDATES-10.md) | 12-09 | 도메인 IDNA | [idnaguard](../crates/idnaguard): main |
| [11](CANDIDATES-11.md) | 12-09 | TOML | [tomlguard](../crates/tomlguard): main |
| [12](CANDIDATES-12.md) | 12-09 | CSV | [csvguard](../crates/csvguard): main |
| [13](CANDIDATES-13.md) | 12-09 | base64 정규형 | [b64strict](../crates/b64strict): main |
| [14](CANDIDATES-14.md) | 12-09 | 쿠키 | [cookieguard](../crates/cookieguard): main |
| [15](CANDIDATES-15.md) | 12-09 | 멀티파트 폼 | [multiguard](../crates/multiguard): main. 보안 파서를 묶는 `httpguard` 계획은 [proofkit](../crates/proofkit)이 흡수했다 |
| [16](CANDIDATES-16.md) | 12-09 | 쿼리스트링(파라미터 오염) | [qsguard](../crates/qsguard): main |
| [17](CANDIDATES-17.md) | 12-09 | JSON 숫자 상호운용 | [jsonguard](../crates/jsonguard): main |
| [18](CANDIDATES-18.md) | 12-09 | 경로 정규화 | 고른 것 없음. 탈락: 세 표준 라이브러리가 보안 사례에서 같게 읽는다. 음성 결과는 [LOG](../research/round18/pathnorm/LOG.txt). 경로 검사 우회를 다른 각도로 본 [pathguard](../crates/pathguard)는 뒤에 따로 들어왔다 |
| [19](CANDIDATES-19.md) | 12-09 | 정수 문자열 | [numguard](../crates/numguard): main |
| [20](CANDIDATES-20.md) | 12-09 | 실수 문자열 | [floatparse](../crates/floatparse): main |
| [21](CANDIDATES-21.md) | 12-09 | hex 디코딩 | [hexguard](../crates/hexguard): main |
| [22](CANDIDATES-22.md) | 12-09 | percent 디코딩 | [pctguard](../crates/pctguard): main |
| [23](CANDIDATES-23.md) | 12-09 | 컨테이너 이미지 참조 | [imgref](../crates/imgref): main (3차 보류분) |
| [24](CANDIDATES-24.md) | 12-09 | .editorconfig | [ecfg](../crates/ecfg): main |
| [25](CANDIDATES-25.md) | 12-09 | 버전 문자열(SemVer·PEP 440·Go) | [verdiff](../crates/verdiff): main |
| [26](CANDIDATES-26.md) | 12-09 | CODEOWNERS | [codeowners](../crates/codeowners): main |
| [27](CANDIDATES-27.md) | 12-09 | npm 버전 범위 | [semverreq](../crates/semverreq): main |
| [28](CANDIDATES-28.md) | 12-09 | Package URL | [purl](../crates/purl): main |
| [29](CANDIDATES-29.md) | 12-09 | SPDX 라이선스 식 | [spdx](../crates/spdx): main |
| [30](CANDIDATES-30.md) | 12-09 | SPDX 라이선스 만족 판정 | [spdx](../crates/spdx)에 `satisfies`를 더함: main |
| [31](CANDIDATES-31.md) | 12-09 | URI Template | [uritemplate](../crates/uritemplate): main. CPE: 보류(오라클 없음) |
| [32](CANDIDATES-32.md) | 12-09 | HTTP Structured Fields | [sfield](../crates/sfield): main (9차 탈락분). CPE는 계속 보류 |
| [33](CANDIDATES-33.md) | 12-09 | CBOR 결정론 인코딩 | [cbor](../crates/cbor): main |
| [34](CANDIDATES-34.md) | 12-09 | JSON Patch·Pointer | [jsonpatch](../crates/jsonpatch): main (6차 탈락분) |
| [35](CANDIDATES-35.md) | 12-09 | JSON Merge Patch | [jsonpatch](../crates/jsonpatch)에 `merge_patch`를 더함: main |
| [36](CANDIDATES-36.md) | 12-09 | JSON 정규화(JCS) | [jcs](../crates/jcs): main (2·3차 보류·탈락분) |
| [37](CANDIDATES-37.md) | 12-09 | base32 | [base32](../crates/base32): main |
| [38](CANDIDATES-38.md) | 12-09 | Punycode | [punycode](../crates/punycode): main |
| [39](CANDIDATES-39.md) | 12-09 | IP 주소 정규화 | [ipcanon](../crates/ipcanon): main |
| [40](CANDIDATES-40.md) | 12-09 | CIDR 프리픽스 | [ipcanon](../crates/ipcanon)에 `prefix`를 더함: main |
| [41](CANDIDATES-41.md) | 12-09 | URI 참조 해석 | [uriref](../crates/uriref): main |
| [42](CANDIDATES-42.md) | 12-09 | HTTP 날짜 | [httpdate](../crates/httpdate): main |
| [43](CANDIDATES-43.md) | 12-09 | 체크섬 4종 | [checksum](../crates/checksum): main |
| [44](CANDIDATES-44.md) | 12-09 | 메일 Date 헤더 | [maildate](../crates/maildate): main |
| [45](CANDIDATES-45.md) | 12-09 | base85 | [base85](../crates/base85): main |
| [46](CANDIDATES-46.md) | 12-09 | quoted-printable | [qprint](../crates/qprint): main |
| [47](CANDIDATES-47.md) | 12-09 | 메일 헤더 encoded-word | [mimeword](../crates/mimeword): main |
| [48](CANDIDATES-48.md) | 12-09 | uuencode | [uucode](../crates/uucode): main |
| [49](CANDIDATES-49.md) | 12-09 | FNV 해시 | [fnv](../crates/fnv): main |
| [50](CANDIDATES-50.md) | 12-09 | 셸 단어 분리·인용 | [shlex](../crates/shlex): main |

50차 뒤로는 회차 보고서를 내지 않았다. 51차부터는 크레이트를 더 늘리지 않고 엔진을 [proofkit](../crates/proofkit) 하나로 묶었다.
단계와 상태는 [PROGRESS.md](../PROGRESS.md)의 "통합 제품 레이어"에 있다.

### 비개발자용 회차 (1~12회차)

작업 79개의 작업별 상태와 브리프 이름은 [CANDIDATES-NONDEV-INDEX.md](CANDIDATES-NONDEV-INDEX.md)에 있다. 아래는 회차별 요약이다. 날짜는 모두 2026-12-09다.

| 회차 | 주제 | 작업 | main | 진행 중 | 시작 전 |
|---|---|---|---|---|---|
| [1](CANDIDATES-NONDEV.md) | 파일을 올리지 않는 사무 도구 4종(엑셀 깨짐, 개인정보 가리개, 보내기 전 점검, 압축 한글 이름) | 4 | 4 | | |
| [2](CANDIDATES-NONDEV-2.md) | 엑셀 비교·양식 변환, 생기부·공문서 점검, 사진 규격, 비밀 키, 한글 처리 | 15 | 15 | | |
| [3](CANDIDATES-NONDEV-3.md) | 문서 비교·작성, AI 답변을 문서로, 추첨, 도장 배경 제거, 문구 만들기 | 12 | 11 | | 1 |
| [4](CANDIDATES-NONDEV-4.md) | 근무표·자리 배치(SAT), 휴대폰 달력·연락처, 라벨, 비밀번호, JSON 펼치기 | 11 | 4 | 4 | 3 |
| [5](CANDIDATES-NONDEV-5.md) | 시험 감독 배정, PDF 합치기·사진을 PDF로, 카톡 대화, 사진 정리 | 7 | 7 | | |
| [6](CANDIDATES-NONDEV-6.md) | 잠긴 파일과 옛 엑셀, 급여명세서·택배 양식·입금 대조 | 7 | 3 | | 4 |
| [7](CANDIDATES-NONDEV-7.md) | 동영상·PDF 용량 줄이기, 한글 .hwp | 5 | 4 | | 1 |
| [8](CANDIDATES-NONDEV-8.md) | 파일 이름 정리, 과제 베낀 곳 찾기 | 4 | 3 | | 1 |
| [9](CANDIDATES-NONDEV-9.md) | PDF 표를 엑셀로, 개인정보 파일 찾기, 명단으로 문서 채우기 | 5 | 2 | | 3 |
| [10](CANDIDATES-NONDEV-10.md) | 신분증 사본, 희망 배정, 설문 보고서 | 6 | 6 | | |
| [11](CANDIDATES-NONDEV-11.md) | 가명처리 검사, 면접·심사 위원 배정 | 3 | 3 | | |
| [12](CANDIDATES-NONDEV-12.md) | 고교학점제 편성, 지필고사 시간표 (조사만) | 0 | | | |

## 중복

- 내용이 같거나 거의 같은 회차 파일은 없다. 63개 파일(색인 포함)을 둘씩 비교했을 때 겹치는 줄이 가장 많은 쌍도 14%였다.
- 같은 대상을 두 회차가 다룬 경우는 위 표에 함께 적었다. 모두 main에 있다.
  dotenv-canon(1차 예비, 2차), 글롭(3차, 2차 ignorespec에 합침), imgref(3차, 23차), JSON 정규화(2·3차, 36차),
  npm 범위(3차, 27차), JSON Patch(6차, 34·35차), Structured Fields(9차, 32차), spdx(29·30차), ipcanon(39·40차).
- 비개발 2·3회차가 미룬 비밀번호 검사·라벨 인쇄·연락처와 3회차가 미룬 JSON 펼치기는 4회차가 골랐다.
  열린 후보 표에는 4회차로 한 번만 적고, 미룬 회차는 괄호에 적었다.

## 다른 기획 문서

- [PROGRESS.md](../PROGRESS.md): 영역별 진행 현황. 회차별 생존 후보 표와 proofkit 통합 단계가 있다.
- [GAPS.md](../GAPS.md): 남은 빈틈과 상태.
- [research/open-problems/README.md](../research/open-problems/README.md): 난제 목록 OP 20개. 모두 결과가 main에 있고, 결론이 안 난 것은 상태 칸에 적었다.
- 이름난 미해결 문제 시도는 넷 다 풀리지 않았다. 남은 부분 결과는 R(5,5) [ramsey](../research/ramsey/RESULTS.md),
  콜라츠 [collatz](../research/collatz/RESULTS.md), 평면 색칠 [hadwiger-nelson](../research/hadwiger-nelson/RESULTS.md),
  P vs NP [pvsnp](../research/pvsnp/README.md)(크레이트 없음, 작은 대칭함수의 최소 회로 크기 증명서와 하한 기법의 한계 분석)에 있다.
- 기획서(브리프)는 저장소에 없다. 프로젝트 파일의 `nondev/briefs*/`에 있고, 작업별 파일 이름은 [CANDIDATES-NONDEV-INDEX.md](CANDIDATES-NONDEV-INDEX.md)의 브리프 칸에 있다.

## 새 후보 문서는 이 폴더에 만든다

- 새 보고서는 저장소 루트가 아니라 여기에 `candidates/CANDIDATES-<N>.md`로 만든다.
  번호는 쓰기 직전에 `ls candidates`로 가장 큰 번호를 확인하고 그다음을 쓴다.
- `candidates/` 밖에 `CANDIDATES*.md`가 있으면 `make layout`(`make verify`에 포함)이 실패한다.
  이미 만들었다면 `git mv CANDIDATES-<N>.md candidates/`로 옮긴다.
- 문서 안의 상대 링크는 이 폴더 기준이다: `../research/<이름>/`, `../crates/<이름>/`.
- 다른 문서에서 가리킬 때는 `candidates/CANDIDATES-<N>.md` 경로로 쓴다
  (`crates/<이름>/README.md` 안에서는 `../../candidates/CANDIDATES-<N>.md`).
- 새 회차를 더하면 이 README의 "회차별 목록"에 한 줄을 넣고, 고른 후보가 끝나지 않았으면 "지금 열려 있는 후보"에도 넣는다.
