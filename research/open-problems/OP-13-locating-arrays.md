# OP-13. 위치 배열(locating array) 최소 크기 확정 + 실패 원인 상호작용을 짚는 테스트 생성기 `locarr`

- 크레이트: 새 `locarr` · 브랜치: `claude/locarr-core` · 공통 규칙: [`_common.md`](_common.md)
- covarr(커버링 배열, 다른 스레드 소유)와 다른 대상이다. 새 크레이트로 두고 covarr 코드는 건드리지 않는다.

## 1. 문제와 근거

커버링 배열은 "모든 t-값 조합을 한 번은 시험"한다. 위치 배열((d̄, t)-LA)은 한 걸음 더 나가 **어느 t-조합이 실패를 일으켰는지
테스트 결과만으로 특정**할 수 있게 한다: 크기 d 이하인 서로 다른 상호작용 집합은 서로 다른 행 집합에서 나타난다. 실패 원인
찾기(fault localization)가 곧 도구 가치다(NIST·Colbourn 계열 연구, 성능 인자 분석).

알려진 것(2026-12-09 확인, 스레드 시작 시 다시 정리):

- [Konishi 외, "Finding minimum locating arrays using a CSP solver"](https://arxiv.org/pdf/1904.07480) (2019): (1̄, 2)-LA 최소 크기를
  SAT(Glucose 16스레드, 12시간 제한)로 구했다. 확정: v = 2, k = 3..12와 v = 3, k = 3..6.
  **미확정**: v = 2, k = 13..23은 찾은 크기 14, 15, 15, 15, 16, 16, 17, 17, 18, 18, 19에 하한 12. v = 3, k = 7..13은 찾은 크기
  23, 25, 27, 28, 31, 33, 35에 하한 18~24. 더 작은 N은 모두 시간 초과.
- 이후 담금질 구성([arXiv 1909.13090](https://arxiv.org/pdf/1909.13090)), 혼합 수준([2001.11712](https://arxiv.org/pdf/2001.11712)),
  빠른 위치 찾기([2310.07448](https://ar5iv.labs.arxiv.org/html/2310.07448))가 있다. 이들이 위 미확정 값을 줄였는지 확인해
  기준표에 반영한다.
- Rust 생태계에 위치 배열 생성기는 없다(스레드가 crates.io 재확인).

## 2. 할 일

1. **기준표.** 위 논문과 인용 논문에서 (1̄, 2)-LA, (2̄, 2)-LA 등 최선 크기·하한을 모아 `research/locarr/bounds.tsv`(출처·날짜 열).
2. **정확값 (난제 축).** v = 2, k = 13부터: "N행 (1̄, 2)-LA가 있는가"를 SAT로. 2019년 인코딩(CSP -> SAT)보다 강한 직접 인코딩
   (행 집합 비교를 열 쌍 단위 보조 변수로), 행·열·기호 대칭 깨기, kissat/CaDiCaL, 큐브 분할 + DRAT. 한 값이라도 확정하면
   새 정확값이다(SAT면 더 작은 배열, UNSAT이면 DRAT로 하한).
3. **상한 (기록 축).** 담금질 + 국소 탐색으로 미확정 칸의 찾은 크기보다 작은 배열. `research/locarr/records/` + `records.toml`.
4. **도구 (실용 축).** `crates/locarr`: 의존성 0, `no_std`+`alloc`, wasm32. 라이브러리 + CLI:
   `locarr gen --factors a=3,b=2,... -t 2 -d 1`(배열 생성), `locarr verify FILE`, `locarr locate ARRAY RESULTS`(테스트 결과 열을 받아
   원인 상호작용 후보를 낸다). CSV/JSON 입출력.

## 3. 검증 게이트 (`make verify.locarr`)

- 검증기: 크기 <= d인 상호작용 집합 쌍마다 행 집합이 다른지 전수. Rust와 Python 두 구현.
- `records.toml` 항목: 검증 통과 + 출처 크기보다 엄격히 작음. 정확값 주장: DRAT 재검사(길면 `verify-full`), CNF 해시.
- `locate` 차분: 무작위 배열·무작위 원인 집합 1만 개에서 원인을 정확히 되찾음.

## 4. 완료 기준

- 크레이트 + 검증기 + 기준표 + 미확정 칸 중 최소 하나의 판정(정확값 또는 시간 초과 기록) + 상한 시도 결과.
- 중단 규칙: 정확값 SAT 4시간, 상한 탐색 4시간.
