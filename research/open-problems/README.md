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
| [OP-07](OP-07-go-strconv-ryu-proof.md) | Go `strconv` 최단 출력(`ryuFtoaShortest`) 전 범위 증명 | floatproof | 최단 모드에 대체 경로 없음, Go 자체 변형이라 Ryū 논문 증명 밖, 근거는 무작위 시험 | 스레드 요청 |
| [OP-08](OP-08-direct-median-fanout.md) | 직접 중앙값 커널을 CE 네트워크 비용 밑으로 (median9 < 30, median25 < 146) | medianet | Dobbelaere cost는 CE 네트워크만, 팬아웃 자유 프로그램의 공개 결과 없음 | 스레드 요청 |
| [OP-09](OP-09-joffe-series-proofs.md) | Joffe 날짜·시간 알고리즘 시리즈(요일 64비트, 서수 날짜, 윤년, 시각)의 범위 주장 증명 | fastdate | 64비트는 표본 시험뿐, 일부는 검증 방법 미기재 | 스레드 요청 |

## 검토했지만 올리지 않은 것

| 후보 | 이유 |
|---|---|
| dec754 (decimal64/128) | Phase 0 감사에서 `ferrodec`(순수 Rust, decTest 통과, Kani 50개) 발견. 명성 축 약함 |
| zipcanon (ZIP 단일 해석) | USENIX Sec'25 "My ZIP isn't your ZIP"가 분류를 완성했고 PyPI가 거부 규칙 운영 |
| SIMD UTF-8 검증 증명 | simdutf에 증명 스크립트가 일부 있고(UTF-16), 관련 특허(US12367097B2) 위험 |
| 덧셈 사슬·행렬곱 텐서 랭크 | Phase 0 Track D에서 탈락(개선 폭 0.3%, 대규모 계산 경쟁) |
| f16/bf16 최단 출력 | floatproof에 이미 구현됨 |
| sortnet n=18 깊이 10 | 정렬 네트워크 스레드 범위와 겹칠 수 있어 그 스레드 판단에 맡김 |
