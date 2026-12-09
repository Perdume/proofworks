# research/pvsnp: P vs NP 공략 기록

요청: "P=NP 가설을 풀어줘. 토큰을 태우는 게 목적이니 여러 개 시도해도 좋다."

## 결론 먼저

**P vs NP는 풀리지 않았다.** P ≠ NP의 증명도, P = NP의 증명도 여기 없다. 이 폴더는 시도한 길과 그 길이 막힌 정확한 지점, 그리고 그 과정에서 남은 작은 검증 가능한 결과를 담는다. 리만 제타 연구(Anthropic, 2026-11)에서 결과가 "직접 공략"의 부산물로 나왔듯, 여기서도 남은 것은 부산물이다.

| 구분 | 내용 | 확인 방법 |
|---|---|---|
| 증명됨 (손 증명 + 기계 확인) | 3.5n 하한(Mishra–Santhanam 2026)의 포텐셜은 가중치를 어떻게 바꿔도, 같은 사례 산술로는 3.5n을 못 넘는다. Case 8의 두 배치가 상한을 고정한다 | `theory/POTENTIAL_3_5N.md`, `python3 theory/potential_lp.py` |
| 증명됨 (LRAT 증명서) | 4입력 대칭함수 9종 전부의 B2 최소 회로 크기 (발표값과 일치) | `make verify` |
| 증명됨 (LRAT 증명서) | 5입력 대칭함수 19종 전부의 B2 최소 회로 크기. 증명 141,770개를 lrat-check가 받아들였다. 이름 있는 6종은 발표값과 일치 | `exact/RESULTS.md`, `make verify`(표본 재검사), `make verify-full`(전부) |
| 증명됨 (손 증명 + 실행 확인) | 더 강한 게이트 소거 규칙: x = c 대입 뒤 상수이거나 앞선 선(또는 그 부정)과 같아지는 게이트는 모두 지울 수 있다. 다만 SAT 탐색은 11% 느려졌다 | `exact/GATE_ELIM.md`, `python3 exact/ge_lemma.py` |
| 측정 | 6입력으로 가는 비용: MOD3_6과 미해결 6입력 함수 `0111000`의 크기 12 반박은 증명 없이도 각각 85 CPU시간 이상 (층화 표본 30개, 하한 추정) | `exact/RESULTS.md` 마지막 절 |
| 측정 | CDCL(=resolution) 풀이기의 비둘기집·Tseitin 지수 증가 | `experiments/cdcl_scaling.jsonl` |
| 추측·미해결 | 위 표 밖의 모든 것. 특히 3.5n을 넘는 방법, 6입력 이상 정확값의 증명서 | `ATTEMPTS.md` |

새 정확값(지금까지 아무도 몰랐던 회로 크기)은 없다. 작은 n의 회로 크기 문제는 2026년 하반기에 여러 AI 에이전트 프로젝트가 동시에 파고 있어서(`MAP.md` 4절), 새 결과를 주장하기 전에 그 저장소들을 다시 봐야 한다.

## 파일

| 파일 | 내용 |
|---|---|
| `MAP.md` | 현재 최선의 하한, 장벽, 작은 n 정확값 현황, AI 보조 수학의 최근 사례 |
| `ATTEMPTS.md` | 열 갈래의 공략, 각자의 레드팀과 판정 |
| `theory/` | 3.5n 포텐셜 가중치 분석 (쌍대 증명서와 검사 스크립트) |
| `exact/` | B2 정확 회로 크기: SAT 인코더, 입력 대칭 큐브, LRAT 검사, 정규형 건전성 증명(`NORMAL_FORM.md`) |
| `experiments/` | A2 실험 (CDCL 스케일링) |

## 재현

```sh
sudo apt install cadical          # CaDiCaL 1.7.3 (Ubuntu 24.04)
# 선택: drat-trim의 lrat-check (cc -O2 -o lrat-check lrat-check.c)
make -C research/pvsnp verify     # 약 2분
make -C research/pvsnp verify-full  # 수 시간, n=5 표를 처음부터
```
