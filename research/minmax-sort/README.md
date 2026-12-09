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
| 5 | 9 | 18 | 18 이하 | 18개 SAT(kissat 482초). 17개는 진행 중(아래) |

n = 3, 4에서는 팬아웃 자유가 이득이 없다: CE 네트워크가 min/max 프로그램 중에서도 최적이다.

## 재현

```sh
research/medianet/tools/build_solvers.sh                 # kissat, CaDiCaL, drat-trim (고정 커밋)
research/minmax-sort/prove_lower_bound.sh 3 6 /tmp/out   # SORT3_lb6.cert
research/minmax-sort/prove_lower_bound.sh 4 10 /tmp/out  # SORT4_lb10.cert
python3 research/minmax-sort/sort_cnf.py 5 18 -o s.cnf && kissat s.cnf   # SAT
```
