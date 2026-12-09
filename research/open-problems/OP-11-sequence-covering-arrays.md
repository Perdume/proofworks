# OP-11. 순서 커버링 배열(SCA): 작은 정확값과 상한 기록 + 이벤트 순서 테스트 생성기 `seqcov`

- 크레이트: 새 `seqcov` · 브랜치: `claude/seqcov-core` · 공통 규칙: [`_common.md`](_common.md)
- covarr(값 조합 커버링 배열, 다른 스레드 소유)와는 다른 대상이다. 코드는 공유하지 않고 새 크레이트로 둔다.

## 1. 문제와 근거

순서 커버링 배열 SCA(N; t, v)는 v개 이벤트의 순열 N개로, 서로 다른 이벤트 t개의 **모든 순서**(v!/(v-t)!가지)가 어느 한
순열에 부분열로 나타난다. N이 곧 "이벤트 순서 버그를 t개 단위로 다 잡는 테스트 수"다(설치 순서, API 호출 순서, UI 조작 순서,
장치 연결 순서). NIST가 "event sequence testing"으로 소개하고 Java 생성기를 낸 영역이다.

알려진 것(2026-12-09 확인, 스레드 시작 시 표로 다시 정리):

- 하한 SeqCAN(t, v) >= t!. SeqCAN(3, v) = 6은 v = 3, 4에서만(Chee·Colbourn·Horsley·Zhou, SIAM J. Discrete Math 2013).
- t = 3 정확값은 v = 5..10에서 ASP로 확정: 7, 8, 8, 8, 9, 9 ([TU Wien ASP 논문](https://haendel.kr.tuwien.ac.at/projects/mmdasp/iaria.pdf), "Event-sequence testing using answer-set programming").
  **v >= 11은 하한 9만 있다.** 같은 논문의 단일 ASP 인코딩 상한은 v = 11: 10, v = 20: 12, v = 30: 15, v = 50: 18, v = 80: 23.
- 곱 구성(Chee 외 2013)은 t = 3, v = 80에서 17. t = 4는 v = 20에서 92(DR, D 열)가 표의 최선이고, ASP 탐욕은 t = 4에서 금방 한계.
- Rust 생태계에 SCA 생성기는 없다(스레드가 crates.io를 다시 확인).

## 2. 할 일

1. **기준표.** arXiv·공개 PDF(위 두 논문, Murray·Colbourn 2014, Banbara 외 2017 incidence-matrix ASP, 이후 인용 논문)에서
   t = 3(v <= 100), t = 4(v <= 40)의 최선 상한과 정확값을 모아 `research/seqcov/bounds.tsv`로 커밋한다(출처·확인 날짜 열 포함).
2. **작은 정확값 (난제 축).** SeqCAN(3, 11)이 9인가 10인가. 각 행이 11개 이벤트의 순열이고 990개 순서 삼중쌍이 모두 덮이는
   9행 배열의 존재를 SAT로 묻는다(첫 행 고정, 행 순서·이벤트 이름 대칭 깨기). UNSAT이면 DRAT 인증서로 SeqCAN(3, 11) = 10을
   확정하고, SAT이면 9행 배열이 새 정확값이다. 이어서 v = 12, 13. t = 4 작은 v(5~8)도 같은 방식으로.
3. **상한 (기록 축).** 탐욕 + 담금질 + 곱 구성 + (가능하면) 큐브로 나눈 SAT 완성으로 기준표의 상한보다 작은 배열을 찾는다.
   찾은 배열은 `research/seqcov/records/`에 파일로, `records.toml`에 출처 상한과 함께.
4. **도구 (실용 축).** `crates/seqcov`: 의존성 0, `no_std`+`alloc`, wasm32. 라이브러리 + CLI(`seqcov gen --events a,b,c,... -t 3`,
   `seqcov verify FILE`). 금지 순서 제약(예: "로그인 전 로그아웃 없음")과 이미 있는 테스트를 시드로 받는 기능. 출력은
   CSV/JSON. 이미 기록 표에 있는 크기는 저장된 최선 배열을 바로 내고, 없으면 생성한다.

## 3. 검증 게이트 (`make verify.seqcov`)

- 검증기: 배열의 모든 행이 순열인지, 모든 t-순서가 덮이는지 전수(t = 4, v = 40도 수 초). Rust와 Python 두 구현.
- `records.toml`의 모든 항목: 배열 검증 + 출처 상한보다 엄격히 작음.
- 정확값 주장: DRAT 인증서 재검사(오래 걸리면 `verify-full`), CNF 해시 일치.
- CLI 차분: 무작위 이벤트 집합·제약 1만 개에서 출력이 항상 검증기 통과, 제약 위반 0.
- NIST 생성기(공개 Java jar가 받아지면)와 같은 입력에서 행 수 비교표.

## 4. 완료 기준

- 크레이트 + 검증기 + 기준표 + SeqCAN(3, 11) 판정(정확값 또는 시간 초과 기록) + 상한 시도 결과.
- 중단 규칙: 정확값 SAT 4시간, 상한 탐색 4시간.
