# research/collatz: 콜라츠 추측 도전 기록

목표: 콜라츠 추측(모든 양의 정수가 `n -> n/2 | 3n+1`로 1에 도달한다)에 진지하게 도전하되,
**검증되지 않은 증명은 절대 주장하지 않는다.** 추측 자체는 풀지 못했다. 이 폴더에 남긴 것은 제3자가
수 초 안에 다시 확인할 수 있는 부분 결과, 그 결과를 만든 도구, 실패한 시도와 그 이유다.

- 결과 요약과 표: [RESULTS.md](RESULTS.md)
- 증명 시도와 레드팀(왜 막혔는가): [ATTEMPTS.md](ATTEMPTS.md)
- 검사기 크레이트: [crates/srscert](../../crates/srscert) (외부 의존성 0, `no_std`, wasm32)
- Lean 4 증명: [lean/Srscert/Mod16.lean](../../lean/Srscert/Mod16.lean) (6, 12 mod 16 정리, 손으로 씀),
  [lean/Srscert/Avoid.lean](../../lean/Srscert/Avoid.lean) (그래프 증명기의 콜라츠 맵 정리 43건 전부, 자동 생성),
  [lean/Srscert/SMap.lean](../../lean/Srscert/SMap.lean) (S 맵 정리 2건)

## 한 줄 결론

1. **재작성 시스템 경로(Yolcu–Aaronson–Heule 2021/2023)를 독립 재현했다.** 논문 표 1의 11개 부분 시스템
   종료성을 자체 SAT 인코딩으로 다시 찾았고, 증명서 11개를 Rust 검사기와 Python 검사기가 각각 따로
   확인한다(변이 400개 차분 퍼징 불일치 0).
2. **"비수렴 궤적은 어떤 잔여류를 반드시 지나는가"를 정확히 판정하는 그래프 증명기**를 만들었다.
   논문이 증명한 것(mod 4 전부, mod 8의 2·3·4·6, 쌍 {1,5}·{1,7}, S 맵의 3 mod 4)은 모두 증명하고,
   논문이 $500 상금을 건 미해결 문제(mod 8의 1·5·7과 {5,7}, S1·S2)는 모두 "판정 불가"로 남긴다.
   미해결 문제는 전부 **팽창 사이클을 품은 분기형 강연결성분**이라는 같은 구조를 가진다.
3. **새로 증명한 명제(작지만 새것):** 모든 비수렴 콜라츠 궤적은 `6 (mod 16)`, `12 (mod 16)`인 원소를
   무한히 자주 지나고, `{7, 9} (mod 16)`, `{2, 3} (mod 16)` 등 mod 16 최소 쌍 15개, mod 8 쌍 `{0, 1}`,
   mod 32 최소 쌍 15개에 대해서도 마찬가지다. 그래프 증명기의 명제 45건(논문 것 포함, S 맵 2건 포함)은 **전부 Lean 4로
   기계 검증**했고(Mathlib 없음), `6 (mod 16)`은 SAT 증명서로도 따로 확인했다. S 맵에서는
   Prop. 4.6의 `3 (mod 4)`를 `3 (mod 8)`로 강화했다. 반대로 mod 32 이상에서는 단일 잔여류 하나로 되는
   명제가 이 방법으로는 하나도 없다(전부 Collatz형).
4. **미해결 문제는 풀지 못했다.** $500 추측 4.11–4.14와 S1·S2는 그래프 증명기로 판정 불가다. SAT 탐색도
   명제마다 900초 동안 첫 단계조차 찾지 못했다([RESULTS.md](RESULTS.md) 5절). 왜 이 방법이 막히는지(음수 2진 사이클 장벽, 잔여류 리아푸노프 함수 불가능성)를
   [ATTEMPTS.md](ATTEMPTS.md)에 정리했다.

## 문헌 지형 (2026-12 기준, 시도 전에 확인한 것)

| 방향 | 현재 최선 | 상태 |
|---|---|---|
| 수치 검증 | 모든 `n < 2^71` 수렴 (Bařina, J. Supercomput. 2025) | 심사 통과 |
| 비자명 사이클 길이 | 홀수 원소 `K > 1.375·10^11`, 길이 `355,504,839,929` 이상 (Hercher 2023 Cor. 29 + 2^71) | 심사 통과 |
| m-사이클(국소 최소 m개) | `m >= 92` (Hercher, JIS 2023) | 심사 통과 |
| m-사이클, 비심사 주장 | 95 (Wang), 101 (Alick, Lean), 111·127·133 (Marshall), 126 (Ali), 130 (Daley, 2026-12-01), 136 (egbenedict) | AI 보조 비심사, 서로 인용 없음 |
| 거의 모든 궤적 | Tao 2019: 로그 밀도 1에서 거의 유계 | 심사 통과 |
| 재작성 시스템 | `SN(T)`는 미해결. 11개 부분 시스템, mod 4, mod 8의 2·3·4·6 증명. mod 8의 1·5·7, {5,7}에 $500 | 2021년 이후 미해결 |

m-사이클 방향은 이미 비심사 주장이 136까지 쌓여 있어 여기에 하나를 더 보태는 것은 가치가 낮다고
판단했다. 대신 재작성 시스템 방향을 골랐다: 결과가 곧바로 기계 검사 가능한 증명서가 되고, 상금이 걸린
명확한 미해결 문제가 있으며, 그 결과가 범용 도구(종료성 증명서 검사기)로 바로 이어진다.

## 구성

| 파일 | 역할 |
|---|---|
| `srs/systems.py` | 혼합 2·3진 재작성 시스템 생성기(T, S, mod 2^k 잔여류 분할), 규칙 산술 검증 |
| `srs/cnf.py`, `srs/mi.py` | 비트벡터 Tseitin 회로, 자연수·arctic 행렬 해석의 SAT 인코딩과 정수 재검사 |
| `srs/prove.py` | 단계별 상대 종료 증명기(병렬 포트폴리오: CaDiCaL 음수 분기, CaDiCaL, Kissat; 시간 한도 점증) |
| `srs/run_claims.sh` | 명제 목록을 차례로 증명해 `certs/`에 증명서 저장 |
| `srs/pycheck.py` | 증명서 독립 재검사(Rust와 코드 공유 없음) |
| `srs/fuzz_diff.py` | 증명서 변이 → Rust·Python 판정 비교 |
| `srs/graph.py` | 잔여류 전이 그래프 분류기(빠른 탐색용, 부동소수점) |
| `srs/minimal_sets.py` | 그래프 논증으로 증명되는 최소 잔여류 집합 열거 |
| `srs/lean_gen.py` | 증명된 C 맵 명제마다 Lean 증명 생성 → `lean/Srscert/Avoid.lean` |
| `srs/lean_weights.py` | Lean 증명(12 mod 16)에 쓰는 정수 가중치 퍼텐셜 계산 |
| `srs/mixed_graph.py` | 법 `2^k·3^j`로 세분해도 추측 4.14의 분기 구조가 그대로임을 확인(음성 결과) |
| `srs/graph-claims.txt` | Rust 정확 증명기(`srscert graph`)의 회귀 목록: 증명 45건, 미판정 53건 |
| `srs/certs/*.cert` | 종료성 증명서 |
| `srs/logs/` | 증명기 실행 기록(JSON 줄, 단계별 해석 종류·차원·시간) |

## 재현

```sh
pip install python-sat                                  # CaDiCaL 1.9.5 / Kissat 4.0.4 바인딩
cargo build --release -p srscert
./target/release/srscert check research/collatz/srs/certs/*.cert      # 증명서 전부 확인(1초 미만)
./target/release/srscert graph C 4 6                    # 6 (mod 16) 정리, SAT 없이 정확 판정
./target/release/srscert graph C 3 5,7                  # $500 추측 4.14: 미판정과 그 이유
python3 research/collatz/srs/prove.py T-minus "f0>0f"   # 표 1의 한 줄을 처음부터 다시 찾기
python3 research/collatz/srs/prove.py avoid 3 2         # 2 (mod 8) 정리의 SAT 증명서
python3 research/collatz/srs/minimal_sets.py 4 2        # mod 16 최소 증명 가능 집합
make verify.srscert                                     # 게이트
make lean                                               # Lean 4 증명 (elan 필요, lean/README.md)
```
