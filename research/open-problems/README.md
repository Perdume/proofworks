# 미해결 난제 목록 (open-problems)

저장소의 난제 결과 중 끝나지 않은 것과, 새로 찾은 검증 가능한 난제를 한 곳에 모은다. 각 항목은 자기완결 브리프이고
스레드 하나가 맡는다. 공통 규칙은 [`_common.md`](_common.md).

다른 스레드가 이미 맡은 것(여기서 다루지 않음): covarr CA 기록(GAPS G3), sortnet 깊이 기록(G6), tarsync 형식 검증(G10).

## 1라운드: 저장소에 남아 있던 것 (2026-12-09)

| ID | 난제 | 크레이트 | 검증 방법 | 상태 |
|---|---|---|---|---|
| [OP-01](OP-01-maj7-exact.md) | 7개 값의 중앙값에 필요한 최소 min/max 수 (MAJ_7 단조 회로 크기, 상한 20) | medianet | DRAT 하한 인증서, 2^7 전수 | 스레드 요청 |
| [OP-02](OP-02-selection-kernels.md) | 정렬된 열에서 중앙값 고르기 커널 sel3x3(12)·sel5x5(86)·sel7x7(250)의 최적성·축소 | medianet | DRAT, 허용 입력 전수, 교차 벤치 | 스레드 요청 |
| [OP-03](OP-03-5x5-f32-avx2.md) | 5x5 f32 AVX2 경로 OpenCV 대비 0.90배 -> 1.0배 이상 | medianet | 같은 프로세스 교차 벤치 | 스레드 요청 |
| [OP-04](OP-04-floatproof-render-link.md) | serde_json 실수 출력의 렌더링 증명 + 실제 zmij와의 기계적 연결 + 다른 언어 대조 | floatproof | 클래스 전수, 토큰 대조, 변이 시험 | 스레드 요청 |

## 2라운드: 새로 찾은 것 (2026-12-09)

| ID | 난제 | 크레이트 | 왜 열려 있나 (확인한 근거) | 상태 |
|---|---|---|---|---|
| [OP-05](OP-05-yy-dtoa-proof.md) | yyjson의 yy 실수 출력 알고리즘 전 범위 증명 | floatproof | 이름·논문·증명 없음, Żmij가 핵심을 yy로 바꿈 (vitaut.net 2026-08) | 스레드 요청 |
| [OP-06](OP-06-xjb-proof.md) | xjb 실수 출력기 증명 + JSON(ECMAScript) 변형 | floatproof | README의 "proof" 절이 `make check` 실행을 가리킴, 문서는 추후 | 스레드 요청 |
| [OP-07](OP-07-go-strconv-ryu-proof.md) | Go `strconv` 실수 변환(uscale: 최단 출력 + 파싱)의 독립 인증서 | floatproof | 저자 증명은 손 증명 + Ivy 계산이고 알고리즘에 대한 것. 우선순위 낮음(2026-12-09 재조정, 처음엔 Ryū 변형 대상) | 스레드 요청 (재조정 통보) |
| [OP-08](OP-08-direct-median-fanout.md) | 직접 중앙값 커널을 CE 네트워크 비용 밑으로 (median9 < 30, median25 < 146) | medianet | Dobbelaere cost는 CE 네트워크만, 팬아웃 자유 프로그램의 공개 결과 없음 | 더 작은 프로그램 없음 ([PR #391](https://github.com/Perdume/proofworks/pull/391), 약 18 프로세스시간: median9 출발점 390개·g=29 kissat 2.5시간 답 없음, median25 재합성 6종). 덤: median25 마지막 10개 연산 최적(DRAT), 그룹 정렬로 시작하는 median9 8개 모양은 30 필요(DRAT, 5,1,1,1,1은 [PR #398](https://github.com/Perdume/proofworks/pull/398)). 4,3,2 모양·꼬리 14개·g=29는 미결 (RESULTS 3.2) |
| [OP-09](OP-09-joffe-series-proofs.md) | Joffe 날짜·시간 알고리즘 시리즈(요일 64비트, 서수 날짜, 윤년, 시각)의 범위 주장 증명 | fastdate | 64비트는 표본 시험뿐, 일부는 검증 방법 미기재 | 스레드 요청 |

## 3라운드 (2026-12-09)

| ID | 난제 | 크레이트 | 왜 열려 있나 (확인한 근거) | 상태 |
|---|---|---|---|---|
| [OP-10](OP-10-go-time-date-proof.md) | Go `time` 날짜 변환 전 범위(±2,922억 년) 증명 | fastdate | Go 1.23 재작성, 시험은 연속 100만 일과 1~9999년뿐 | 완료 (go1.24.0~go1.27.5 대상; 실제로는 1.24.0에서 도입): -292277022400-03-01 ~ 292277026596-12-04T15:30:07Z 전 구간 정확, 범위는 초 단위로 최대. 한 시대(146,097) 잉여류 인증서 Rust+Python, 실제 Go 2개 버전이 1,000만+462건에서 전사본과 일치, 변이 29/36 반례. 범위 밖 동작은 비공개 노트(fastdate-private). 선택 과제 java.time도 완료: JDK 21·25·27의 `LocalDate.ofEpochDay`/`toEpochDay`가 받아들이는 전 입력(LocalDate.MIN~MAX)에서 정확, 틀린 값 없음, 실제 JDK 21이 1,000만+95건에서 일치(PROOF.md 4부) |
| [OP-11](OP-11-sequence-covering-arrays.md) | 순서 커버링 배열: SeqCAN(3, 11)은 9인가 10인가, 상한 기록 + 이벤트 순서 테스트 생성기 `seqcov` | 새 seqcov | t=3 정확값은 v<=10까지, Rust 생성기 없음 | 스레드 요청 |
| [OP-12](OP-12-swiftdtoa-proof.md) | Swift `SwiftDtoa` v2의 Double·Float80 최단 출력 증명 | floatproof | binary64·float80은 무작위 수십억 개 시험뿐 | 스레드 요청 |
| [OP-13](OP-13-locating-arrays.md) | 위치 배열 (1̄,2)-LA 최소 크기 확정(v=2, k>=13 미확정) + 실패 원인 짚는 생성기 `locarr` | 새 locarr | 2019 SAT 탐색이 12시간 제한에서 미확정으로 남김 | 완료 (시간 초과 기록 포함): 상한 기록 22건, 이진 k=13~23 각 1행, k=30·40·50·100은 3~5행 축소(21->18, 24->20, 26->22, 31->26), 삼진 k=7~13 미확정 칸 전부 1행 축소(k=8은 2행, 24->22). 계수 하한으로 이진 k=15~18은 13, k=19~23은 14(종전 12). k=13 N=12 SAT는 1,030개 큐브 중 136개 LRAT 검증 UNSAT 후 4시간 예산 소진(재개 가능). 도구 `locarr` gen/verify/locate, 무의존 no_std+wasm32 |
| [OP-14](OP-14-minmax-sort.md) | 팬아웃 자유 min/max로 n개 값을 정렬하는 최소 연산 수 (CE 네트워크 2배보다 작을 수 있나) | research | sort3 = 6, sort4 = 10 DRAT 증명(이 스레드). sort5 17개는 30분 큐브로 미해결 | 스레드 요청 |
| [OP-15](OP-15-int-float-conv-proof.md) | Rust `compiler_builtins` 정수 <-> 실수 변환(u128 as f64 등) 전 범위 증명, .NET Int128과 같은 코드 | floatproof | 손으로 고른 시험 + 무작위 표본뿐 | 스레드 요청 |
| [OP-16](OP-16-sqlite-float-text-proof.md) | SQLite 3.52 실수 <-> 문자열 변환(정수 산술 재작성, 15/17자리 왕복 규칙)의 증명 | floatproof | 문서가 왕복을 약속하지만 반올림·파서 정확성은 시험뿐 | 스레드 요청 |
| [OP-17](OP-17-protobuf-canonical.md) | protobuf 단일 해석 검증기 `protocanon`: 정규 인코딩 전단사 + 파서 차분 결함 헌팅 | 새 protocanon | 같은 메시지의 여러 바이트열(Cosmos ADR-027·076이 따로 다룸), 스키마 기반 무의존 정규성 검사기 부재 | 스레드 요청 |
| [OP-18](OP-18-db-date-conversions.md) | DB 날짜·시각 변환(PostgreSQL·SQLite·DuckDB·MariaDB)의 문서 범위 전체 검증 + 최대 범위 + UB | fastdate | 범위가 수십억 일 이하라 전수 가능, 범위 끝은 시험 몇 점뿐 | 스레드 요청 |
| [OP-19](OP-19-check-digit-codes.md) | 검사 숫자 1개로 자리바꿈·쌍둥이 오류를 다 잡는 4자리 10진 코드(Verhoeff 1969 미해결) + 검출 프로필 도구 | 새 checkdigit | 6글자판은 불가능을 DRAT로 증명했고 10진판은 큐브 10개로 진행 중 | 길이 4 존재(#286), 5종 4자리·5자리 미결(#299) |
| [OP-20](OP-20-crc64-hd-profiles.md) | 널리 쓰는 CRC-64(xz/Go ECMA, Redis Jones, NVMe)의 HD 표 빈칸(Koopman 64비트 표 "UNDER CONSTRUCTION") 채우기 | checksum | 상한은 증인 하나로 수 밀리초 확인, 하한은 중간에서 만나기 전수 | ECMA HD7~16·Jones HD8~12·14·ISO HD4 확정, NVMe 행 신규(HD3~8·10·12·14), 남은 칸은 구간으로 기록 (#400) |

## 검토했지만 올리지 않은 것

| 후보 | 이유 |
|---|---|
| dec754 (decimal64/128) | Phase 0 감사에서 `ferrodec`(순수 Rust, decTest 통과, Kani 50개) 발견. 명성 축 약함 |
| zipcanon (ZIP 단일 해석) | USENIX Sec'25 "My ZIP isn't your ZIP"가 분류를 완성했고 PyPI가 거부 규칙 운영 |
| SIMD UTF-8 검증 증명 | simdutf에 증명 스크립트가 일부 있고(UTF-16), 관련 특허(US12367097B2) 위험 |
| 덧셈 사슬·행렬곱 텐서 랭크 | Phase 0 Track D에서 탈락(개선 폭 0.3%, 대규모 계산 경쟁) |
| f16/bf16 최단 출력 | floatproof에 이미 구현됨 |
| sortnet n=18 깊이 10 | 정렬 네트워크 스레드 범위와 겹칠 수 있어 그 스레드 판단에 맡김 |
