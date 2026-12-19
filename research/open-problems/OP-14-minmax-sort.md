# OP-14. 팬아웃 자유 min/max로 n개 값을 정렬하는 최소 연산 수 M(n)

- 위치: `research/minmax-sort/` (결과가 커널로 이어지면 `crates/sortnet`과 조율) · 브랜치: `claude/minmax-sort-exact` · 공통 규칙: [`_common.md`](_common.md)
- 지금까지: [`research/minmax-sort/README.md`](../minmax-sort/README.md) (이 폴더를 만든 스레드의 결과)

## 1. 문제

크기 S인 정렬 네트워크는 3-피연산자 SIMD min/max 2S개로 n개 값을 정렬한다. 팬아웃이 자유로운 min/max 직선 프로그램은 더 넓은 클래스다.
M(n) < 2 x (최적 CE 수)인 n이 있으면 SIMD 소형 정렬 커널이 짧아지고, 없으면 "작은 n에서는 CE 네트워크가 min/max 프로그램 중에서도
최적"이라는 정리가 된다. 0-1 원리로 M(n)은 THR_1..THR_n을 모두 계산하는 AND/OR 단조 회로의 최소 크기와 같다.

| n | 최적 CE | 2 x CE | M(n) | 상태 |
|---:|---:|---:|---:|---|
| 3 | 3 | 6 | 6 | DRAT 증명 (`research/minmax-sort/certs/SORT3_lb6.cert`) |
| 4 | 5 | 10 | 10 | DRAT 증명 (`SORT4_lb10.cert`) |
| 5 | 9 | 18 | **18** | 2026-12-18 확정: 17개 이하 없음(함수 수준 전수 탐색, 접두 궤도 442개 전부 반박, `research/minmax-sort/fsearch/logs/sort5_N17_*.log`). 하한 17은 DRAT 사슬(`SORT5_lb17.cert`). 18 SAT(kissat 482초). SAT 인코딩으로는 17이 단일 kissat 10분, 둘째 게이트 큐브 4개 각 30분, 셋째 게이트까지 고정한 큐브(142개) 4개 각 6분 모두 미해결 |
| 6~8 | 12, 16, 19 | 24, 32, 38 | 미상 | |

## 2. 할 일

1. **sort5 = 17 판정.** 지금 인코딩(`sort_cnf.py`)은 S_n x 쌍대성 대칭을 첫 게이트·입력 첫 사용 순서·인접 독립 게이트 colex로만 깬다.
   - 큐브를 구문이 아니라 **함수 수준 정규형**으로 줄인다: 앞 k개 게이트가 계산한 함수 집합의 S_5 x 쌍대성 궤도 대표만 남긴다(5변수 단조
     함수 7,581개, 대칭 류 210개라 정규형 계산이 싸다).
   - 대안: 함수 집합 위의 반복 심화 탐색(상태 = 계산된 단조 함수 집합, 정규형 해시로 중복 제거, 남은 목표 함수 수로 가지치기). SAT보다 빠를 수 있다.
   - 결과는 DRAT(큐브별) + 큐브 덮개 확인, 또는 탐색이면 탐색 로그를 재현하는 독립 검사기.
2. **sort6 이상.** sort5에서 효과가 확인된 방법으로 sort6 = 23 가능 여부부터.
3. **부분 문제(도구 쪽).** SIMD에서 실제로 쓰는 것: 상위 k개(top-k), 최솟값+최댓값 동시, 두 정렬 벡터 병합. `sort_cnf.py --ranks`가 이미
   임의의 순위 집합을 받는다. 작은 n에서 CE 기반 방법보다 짧은 경우가 있으면 `crates/sortnet`에 커널로 제안한다.

## 3. 검증 게이트

- `research/minmax-sort/prove_lower_bound.sh`로 만든 인증서는 drat-trim VERIFIED여야 한다. 큐브 방식이면 큐브 목록 + 큐브별 해시 + 덮개 확인 스크립트.
- 새 프로그램(SAT 해)은 n <= 8이면 2^n 0-1 전수로 검증(즉시).

## 4. 완료 기준

- M(5) 확정(또는 시도한 큐브·시간·남은 인스턴스 목록) + README 표 갱신. 중단 규칙: 8시간.
- 2026-12-18: M(5) = 18 확정(함수 수준 탐색, `research/minmax-sort/README.md`). 탐색과 코드를 공유하지 않는 두 번째 증명(SAT 인코딩을 큐브 399개로 나눠 모두 LRAT 검사, `research/minmax-sort/certs/SORT5_split.cert`)도 끝났다. 남은 것은 sort6 이상과 부분 문제(M_5({2,3,4})가 15인지 16인지).
