# research/hadwiger-nelson

평면 색칠 수 문제(Hadwiger–Nelson)에 대한 탐색·검증 스크립트. 검사 엔진은 `crates/unitdist`(Rust, 무의존)이고, 여기의 Python은 SAT 풀이(pysat의 CaDiCaL)와 탐색 실험을 맡는다. 결과와 판단 근거는 [RESULTS.md](RESULTS.md).

| 파일 | 내용 |
|---|---|
| `fetch_g449.sh` | G449.k21(Heule–Przybocki 2026)을 고정 커밋에서 내려받고 SHA-256 확인. 원 저장소에 라이선스가 없어 이 저장소에는 넣지 않는다 |
| `cyclo.py` | `Z[ζ_n]` 정확 산술 (Python 참조 구현, Rust `cyclo.rs`와 독립) |
| `g449_cubes.py` | G449의 대칭 케이스 분할: 원점(중심) 색 1, 7회 회전 궤도인 이웃 7개(고리)의 색 단어를 `Z7 × S3`로 줄여 53개 |
| `g449_solve.py` | 53개 케이스를 CaDiCaL 1.9.5(pysat)로 풀고 DRUP 증명을 gzip으로 저장 |
| `g449_check.py` | `unitdist star`로 분할 덮개 확인 → 케이스마다 `unitdist cnf` + `unitdist drup --core`로 증명 검사 |
| `g449_cores.py` | 케이스 코어를 모아 어떤 간선이 반박에 쓰이는지 집계 |
| `closure.py` | Heule–Przybocki의 탐욕 최대차수 확장 `P_t` 재구성 (씨앗: 헵타그램 {7/2}, {7/3}, 단위벡터: H21의 호 84개와 켤레 = 126개) |
| `ihs.py` | 회전 대칭 부분그래프 중 4-색 불가인 최소 것을 찾는 암묵적 히팅셋 탐색 (실험, 결론은 RESULTS.md) |
| `g449_table.py` | `solve.tsv`·`check.tsv`·코어에서 RESULTS.md의 케이스 표를 만든다 |
| `crit_tabu.cpp` | 타부 탐색으로 단색 간선이 하나뿐인 색칠을 모은다. 간선 (a, b) 하나만 단색이면 G − a, G − b의 올바른 색칠이 된다(정점-임계성 인증서) |
| `g449_critical.py` | 같은 인증서를 CDCL로 찾는 비교용 (느려서 최종 결과에는 안 씀) |
| `scan5.py` | P_t가 5-색 가능한지 CaDiCaL로 판정하고 5-색칠을 인증서 파일로 쓴다 |
| `g449_probe.py` | G449 구조를 `cyclo.py`로 따로 확인하는 첫 프로브 (간선, 파일의 5-색칠, 회전·반사 대칭) |
| `pt_cubes.py` | P_t의 5-색칠을 중심+고리 대칭 케이스(5색이면 103개)로 나눠 병렬 탐색. SAT 케이스가 나오면 인증서를 쓴다 |
| `pt_vertex.py` | P_t − v가 4-색 가능한지(정점 v가 "필수"인지) G449 궤도마다 CDCL로 판정 |
| `orbit_search.py` | P_t의 회전 궤도 부분집합 중 4-색 불가인 작은 것 탐색: 선택 변수 + 실패 가정 코어로 축소, SAT면 그 궤도는 필수(단조) |
| `orbit_core.py` | P_t를 53개 대칭 케이스로 나눠 DRUP 증명과 함께 풀고 `unitdist drup --core`의 코어로 궤도를 고르는 축소 실험 (결과: 코어가 너무 커서 신호 없음, RESULTS.md) |
| `grow5.py` | P_t의 5-색칠을 다음 P_{t+s}의 초기 위상으로 넘겨 5-색칠 인증서를 키워 간다 |
| `lns5.py` | 5-색칠을 새 정점 근처만 다시 칠해 다음 P_t로 넓히는 시도 (P76에서는 실패, RESULTS.md) |
| `tabucol.cpp` | TabuCol 국소 탐색 (색칠 찾기 비교용) |
| `results/` | 게이트가 확인하는 인증서: `g449-cubes.txt`(53개 케이스), `g449-critical.txt`(정점-임계성 65개), `P27/P35/P50/P75-5col.k21`(5-색칠, P75가 앞의 것을 모두 포함) |
| `expect_fail.sh` | 게이트의 음성 검사용 (반드시 실패해야 하는 명령) |

## 재현

```sh
bash fetch_g449.sh                                   # data/G449.k21
cargo build --release -p unitdist
python3 g449_solve.py data/G449.k21 /tmp/g449        # 53 cases, DRUP proofs (~8 GB)
python3 g449_check.py data/G449.k21 /tmp/g449        # cover + every proof with unitdist
python3 g449_cores.py data/G449.k21 /tmp/g449        # edge usage across the case cores
```

pysat는 `pip install python-sat`로 설치한다(CaDiCaL 1.9.5가 들어 있다).
