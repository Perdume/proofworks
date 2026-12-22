# minmax-sort: 값을 정렬하는 데 min/max가 최소 몇 번 필요한가 (OP-14)

## 질문

비교-교환(CE) 하나는 SIMD에서 `min` 하나와 `max` 하나다. 그래서 크기 S인 정렬 네트워크는 min/max 2S개로 n개 값을
정렬한다(3-피연산자 명령, 예: AVX `vpminsd dst, a, b` 기준. 복사 명령은 세지 않는다). 하지만 min/max 직선 프로그램은 CE
네트워크보다 넓은 클래스다. 한 값을 여러 번 읽을 수 있고(팬아웃 자유), min만 쓰고 max는 버릴 수도 있다.
**팬아웃 자유 min/max 프로그램으로 n개 값을 정렬하는 최소 연산 수 M(n)이 2 x (최적 CE 수)보다 작을 수 있는가?**

0-1 원리로 이 질문은 "n입력 문턱 함수 THR_1, ..., THR_n을 모두 계산하는 팬인 2 AND/OR 단조 회로의 최소 크기"와 같다.
`sort_cnf.py`는 "정확히 g개 연산" 인스턴스를 만들고, `prove_lower_bound.sh`는 h = g-1 ... n을 각각 DRAT로 반박해 하한을
인증한다. 인코딩과 대칭 깨기는 `research/medianet/exact/maj_cnf.py`(MAJ_n 정확값)와 같다.

선행 연구: 최적 CE 네트워크 크기(n <= 12, Codish 외 2014)는 CE 클래스 안의 결과다. Ullrich 외("sorting kernels",
Saarland)는 2-피연산자 x86 min/max 명령 + 레지스터 복사를 함께 세는 모형에서 n = 3, 4의 최소 길이를 확인했고 n = 5에서
네트워크보다 1개 짧은 26개를 찾았다. 그 이득은 복사 명령에서 나온 것이라 여기서 세는 3-피연산자 min/max 수와는 다른 지표다.
3-피연산자 min/max 수의 정확값 표는 찾지 못했다(2026-12-09).

## 결과 (4 vCPU, kissat 4.0.4, drat-trim 2e3b2dc)

| n | 최적 CE 수 | 2 x CE | M(n) | 증거 |
|---:|---:|---:|---:|---|
| 3 | 3 | 6 | **6** | `certs/SORT3_lb6.cert`: h = 5..3 UNSAT, DRAT VERIFIED (각 0.1초 이하) |
| 4 | 5 | 10 | **10** | `certs/SORT4_lb10.cert`: h = 9..4 UNSAT, DRAT VERIFIED (h = 9: 0.6초 풀이, 0.6초 검사) |
| 5 | 9 | 18 | **18** | 하한 18: 17개 이하 프로그램이 없음을 함수 수준 전수 탐색으로 확인(`fsearch/`, 4게이트 접두 궤도 442개 모두 반박, 아래). 하한 17은 순위 {2,3,4} 분해로 DRAT 사슬도 있다(`certs/SORT5_lb17.cert`, 모든 단계 drat-trim VERIFIED). 상한 18: CE 9개 네트워크(`fsearch/circuits/n5_1,2,3,4,5_g18.txt`) |

n = 3, 4, 5에서는 팬아웃 자유가 이득이 없다: CE 네트워크가 min/max 프로그램 중에서도 최적이다.

## n = 5: 함수 수준 전수 탐색 (`fsearch/`)

게이트 순서와 피연산자를 변수로 두는 CNF는 17개에서 풀리지 않았다(30분 큐브, 아래 기수 제약을 넣은 kissat도 30분에
결과 없이 DRAT 1.7 GB). 그래서 회로를 "지금까지 계산한 서로 다른 함수(32비트 진리표)의 집합"으로 보고 전수 탐색하는
`fsearch/msearch3.cpp`를 만들었다. 가지치기 규칙과 그 근거는 [`fsearch/METHOD.md`](fsearch/METHOD.md)에 있다. 핵심은
순위 부분집합 J마다 최소 비용 M_m(J)를 작은 문제부터 표로 쌓아(`fsearch/TABLE.txt`) 큰 문제의 하한으로 쓰는 것이다.
정렬 회로를 J의 관심 행(k in J에 대해 1의 개수 k-1, k인 행)으로 제한하면 그 행에서 상수인 다른 목표 게이트는 지울 수
있고 남은 회로가 J를 계산하므로(슬라이스 원리), 예를 들어 M(5) >= M_5({2,3}) + 3이다.

| 순위 J (n = 5) | M_5(J) | 근거 |
|---|---:|---|
| {1}, {5} | 4 | 탐색 NONE <= 3 + 회로, DRAT VERIFIED |
| {2}, {3}, {4} | 10 | 탐색 NONE <= 9 + 회로, DRAT VERIFIED (medianet의 s(k, 5) 인증서와 일치) |
| {1,5} | 8 | 탐색 NONE <= 7 + 회로, DRAT VERIFIED |
| {1,2}, {4,5} | 11 | 탐색 NONE <= 10 + 회로, DRAT VERIFIED |
| {1,3}, {3,5} | 12 | 탐색 NONE <= 11 + 회로, DRAT VERIFIED |
| {1,4}, {2,5} | 12 | 탐색 NONE <= 11 + 회로, DRAT VERIFIED |
| {2,3}, {3,4} | 13 | 탐색 NONE <= 12 (138초) + 회로, DRAT VERIFIED (h = 12: kissat 463~594초, 검사 715~839초) |
| {2,4} | 14 | 탐색 NONE <= 13 (1,304초, 2스레드) + 회로(1,983초). {2,3}보다 하나 비싸다. DRAT는 h = 13이 10분 안에 안 풀림 |
| {1,2,3}, {3,4,5} | 14 | 하한 M_5({2,3}) + 1 + 회로, DRAT VERIFIED |
| {2,3,4} | 15 이상 | 탐색 NONE <= 14 (4,279초, 2스레드), DRAT VERIFIED (h = 14: kissat 2,279초, 검사 2,827초). 15개 회로는 100분 탐색으로 못 찾음 |
| {1,2,3,4}, {2,3,4,5} | 16 이상 | M_5({2,3,4}) + 1 |
| {1,2,3,4,5} | **18** | 탐색 NONE <= 17(접두 궤도 442개, 아래) + 회로 |

m <= 4 표 25개 항목도 같은 방식(탐색 NONE + 회로)으로 얻었고 medianet의 s(k, n) 값과 일치한다. 회로는 모두
`check_circuit.py`(탐색기와 코드 공유 없음)가 n! 순열 전부로 다시 확인한다(`fsearch/circuits/`).

**M(5) >= 17, 두 경로.**

1. 직접: {2,3,4} 줄이 들어가기 전의 표(`TABLE.txt` 앞 42줄)로 `msearch3 5 16 -D 4`가 NONE <= 16을 낸다.
   4게이트 접두 442개 궤도(S_5 x 쌍대), 노드 5,530만 개, 1,884초(2스레드). 로그 `fsearch/logs/sort5_N16.log`.
2. 분해: M_5({2,3,4}) >= 15이고 THR_1, THR_5는 1의 개수 1..4인 행에서 상수이므로 M(5) >= 15 + 2 = 17.
   표 전체로 돌리면 16개는 뿌리에서 바로 반박된다(0.1초).
3. DRAT: 같은 분해를 SAT로 따라간 사슬(아래 "M(5) >= 17의 DRAT 사슬"). 탐색기와 코드를 공유하지 않는다.

**17이 되는 조건.** 최소 회로에서 THR_1과 THR_5 게이트는 피연산자가 되지 않는다(METHOD.md P2). 둘을 지운 나머지
15개는 THR_2, THR_3, THR_4를 계산한다. 따라서 M(5) = 17은 "15개짜리 {2,3,4} 회로 가운데 입력과 게이트에서 OR 하나로
THR_1을, AND 하나로 THR_5를 만들 수 있는 것이 있다"와 같다. 특히 M_5({2,3,4}) >= 16이 나오면 M(5) = 18이다.

**17개 탐색: M(5) = 18.** 같은 탐색을 17개로 돌리면 접두마다 비용이 크게 는다. 16개에서
0초였던 앞쪽 접두(0~21)가 17개에서는 각각 수백~수천 초 걸렸고, 표본 접두 4개(100~103)는 2스레드 1,718초에 반박됐다
(노드 2,970만 개, 같은 접두에서 16개의 105배, `fsearch/logs/sort5_N17_p100-104.log`). 접두 궤도는 서로 독립된 경우라
(METHOD.md E1) 세 번에 나눠 돌렸다.

1. 2026-12-09: 4스레드 한 번(다른 작업과 CPU 공유, 낮은 우선순위, 3시간 17분)으로 111개 [0,108), [109,111), [112,113)
   반박(`fsearch/logs/sort5_N17_partial.log`).
2. 2026-12-11: 접두 108, 113, 115, 116 반박(`fsearch/logs/sort5_N17_partial2.log`).
3. 2026-12-18: 남은 327개를 접두 하나에 작업 하나(`msearch3 5 17 -t TABLE.txt -j 1 -D 4 -v -v -P p:p+1`)로, 4 vCPU
   클라우드 머신(Intel Xeon 2.1 또는 2.3 GHz) 여러 대에서 vCPU마다 하나씩 돌렸다(`fsearch/logs/sort5_N17_2026-12-18.log`,
   접두별 시간과 노드 수는 `fsearch/logs/sort5_N17_prefixes.tsv`). 합계 130 CPU시간, 노드 57억 개,
   접두 하나에 중앙값 1,349초, 최대 4,187초(접두 401).

세 로그를 합치면 442개 접두 궤도가 모두 반박되고 해는 없다(`done_ranges.py`가 `refuted 442 of 442`를 내고 `verify.sh`
4단계가 이를 확인한다). 접두는 로그에 그 접두의 완료 줄이 있을 때만 반박으로 세고, 접두 하나짜리 작업은 여기에 종료 코드
20("해 없음")과 `NONE <= 17` 줄까지 있어야 한다. 1스레드 탐색은 결정적이다: 같은 접두를 다른 머신에서 다시 돌리면 노드 수와
통계 줄이 로그와 같다(`rerun_prefixes.py`, 예: 접두 179). 따라서 M(5) >= 18이고, CE 9개 네트워크가 있으므로 M(5) = 18이다.
이 하한은 탐색 프로그램과 METHOD.md 규칙의 정확성에 기댄다. 탐색과 코드를 공유하지 않는 두 번째 증명은 바로 아래 LRAT 분할이다. {2,3,4}의 15개 회로는
100분(2스레드) 탐색에서 나오지 않았다(`logs/m5_234_N15_timeout.log`).

**M(5) >= 18의 두 번째 증명: LRAT 분할** (`prove_sort5_split.sh`, `certs/SORT5_split.cert`, `check_split.py`).
탐색기와 코드를 공유하지 않는다. 위 "17이 되는 조건"을 SAT 하나로 옮겼다(`split_cnf.py 5 15`): `sort_cnf.py`의 {2,3,4}
15개 인스턴스(대칭 깨기, 입력을 2개까지 고정한 제한 개수 세기, 인증된 표 줄만)에 "신호 두 개 이하의 OR가 THR_1"과
"신호 두 개 이하의 AND가 THR_5"를 더했다(변수 54,928, 절 187,676). 15개짜리 {2,3,4} 회로는 최적이므로
(M_5({2,3,4}) >= 15, `SORT5_lb17.cert`) `sort_cnf.py`의 규칙이 그런 회로 하나를 남기고, 두 조건은 입력 치환과 게이트
순서에 불변이며 쌍대화는 둘을 맞바꾼다. 따라서 이 CNF가 UNSAT이면 M(5) >= 18이다. `split_selftest.sh`: n = 3, 4에서
M(n) - 3개는 UNSAT, M(n) - 2개는 SAT이고 해를 풀면 맞는 회로다(n = 5, 16개도 SAT: kissat 약 2분, `SPLIT_SLOW=1 SOLVER=kissat`).

둘째·셋째 게이트의 피연산자와 종류로 나눈 잎 399개(`split_cubes.py`)를 CaDiCaL 3.1.0이 모두 반박했고, LRAT 증명마다
lrat-check가 VERIFIED를 냈다. 어려운 잎의 증명은 파이프로 쓰는 동안 검사해 디스크에 두지 않았다(`run_cubes_stream.sh`,
파일로 쓴 실행과 같은 해시). 257개는 각 1초 안, 나머지 142개는 개당 중앙값 1,727초, 최대 14,830초이고 풀이 합계는
101 CPU시간(검사는 풀이와 동시에), LRAT 증명은 합계 829 GB다. 잎 399개의 부정을 기저 CNF에 더한 덮개 식도
반박·검사했다(잎이 모든 경우를 덮음). `check_split.py`가 표·기저 CNF·잎을 다시 만들어 기록의 식 해시를 모두 맞추고,
`--solve M`이면 덮개와 빠른 잎 M개를 다시 풀어 검사한다. 이 증명은 인코딩과 대칭 깨기 규칙, 그리고 검사기에 기댄다:
drat-trim과 lrat-check는 둘 다 drat-trim 저장소의 C 프로그램이고 그 자체는 검증되지 않았다.

DRAT 두 번째 경로(`prove_table.sh`, 탐색기와 코드 공유 없음): 각 항목의 h = 값-1 ... |J| 인스턴스("정확히 h개
연산이 J를 계산", 표의 더 작은 항목을 기수 제약으로 넣음)를 kissat로 반박하고 drat-trim으로 검사했다. m <= 4 표
22개 항목과 위 표에서 DRAT VERIFIED라고 적은 n = 5 항목 전부, 283개 인스턴스가 UNSAT, drat-trim VERIFIED다
(`certs/TABLE.cert`, CNF와 증명의 sha256 앞 16자리). 이 파일에서 검색 결과에 기대는 줄은 {2,4}의 h = 13(10분 안에 안 풀림)과 {2,3,4}, {1,2,3,4}, {2,3,4,5} 줄이다.

**M(5) >= 17의 DRAT 사슬** (`prove_sort5_lb17.sh`, `certs/SORT5_lb17.cert`). 인증된 줄만 기수 제약으로 넣은 {2,3,4}의
h = 14 인스턴스(변수 15,681, 절 71,829, CNF sha256 앞 16자리 1901722f808a008c)를 kissat가 2,279초에 반박했다(증명
2.2 GB, sha256 788653e5f58fa969). drat-trim이 2,827초에 VERIFIED로 검사했다. h = 13..3은 각 1초 이하로 VERIFIED. 이어서 이 줄({2,3,4} >= 15)을 넣은
sort5 h = 16..5가 각 2초 이하로 UNSAT, drat-trim VERIFIED다. 인증된 줄만 넣고 sort5 h = 16을 바로 푼 시도(CNF
3df68240ff5ee249)는 kissat 1시간에 답이 없었다(증명 3.9 GB에서 중단). 즉 분해가 SAT 쪽에서도 결정적이다.

## 논문

[`paper/minmax-sort5.tex`](paper/README.md)는 이 결과를 저장소 밖 독자에게 설명하는 논문 초안이다: 프로그램에서 단조
회로로의 환원, 최소 회로의 성질과 `msearch3` 가지치기 규칙의 증명, n = 3, 4, 5 결과와 각각의 근거, Lean
라이브러리 `lean/Minmax`(PR #453, 아직 병합 전)가 검증하는 범위. 수치는 두 증명이 모두 끝난 뒤의 값이다
(17개 탐색 2026-12-18, LRAT 분할 2026-12-19). 동료 심사는 받지 않았다.

## 재현

```sh
research/medianet/tools/build_solvers.sh                 # kissat, CaDiCaL, drat-trim (고정 커밋)
research/minmax-sort/prove_lower_bound.sh 3 6 /tmp/out   # SORT3_lb6.cert
research/minmax-sort/prove_lower_bound.sh 4 10 /tmp/out  # SORT4_lb10.cert
python3 research/minmax-sort/sort_cnf.py 5 18 -o s.cnf && kissat s.cnf   # SAT

cd research/minmax-sort/fsearch
./verify.sh                                         # 약 2분: m <= 4 표 재구성, 회로 검사, sort5 16개 반박(표 전체, 표본), 17개 로그 442개
g++ -O3 -march=native -std=c++17 -pthread -o msearch3 msearch3.cpp
head -n 42 TABLE.txt > t42.txt                      # {2,3,4} 줄 이전의 표
./msearch3 5 16 -t t42.txt -D 4 -j 4 -v             # NONE <= 16, 곧 M(5) >= 17 (직접 경로)
./msearch3 5 17 -t TABLE.txt -j 1 -D 4 -v -v -P 179:180   # 접두 하나(약 4분), 442개 전부는 아래 로그
python3 done_ranges.py logs/sort5_N17_*.log         # refuted 442 of 442, 곧 M(5) >= 18
python3 rerun_prefixes.py ./msearch3 logs/sort5_N17_2026-12-18.log 179   # 로그와 같은 통계 줄
./msearch3 5 13 -k 2,4 -t TABLE.txt -j 4 -v         # NONE <= 13
./msearch3 5 14 -k 2,3,4 -t TABLE.txt -j 4 -v       # NONE <= 14, 곧 M_5({2,3,4}) >= 15
python3 check_circuit.py 5 all circuits/n5_1,2,3,4,5_g18.txt
../prove_table.sh TABLE.txt /tmp/drat 5             # 표의 DRAT (certs/TABLE.cert, n = 5 큰 항목은 시간 제한)
../prove_sort5_lb17.sh /tmp/lb17                     # M(5) >= 17 DRAT 사슬 (certs/SORT5_lb17.cert, 약 1.5시간)
python3 ../check_split.py ../certs/SORT5_split.cert --solve 3   # M(5) >= 18 두 번째 증명: 식 해시 대조, 덮개와 잎 3개 재검사
../prove_sort5_split.sh /tmp/split 4                 # 두 번째 증명 전체 재현(풀이만 약 100 CPU시간)
```
