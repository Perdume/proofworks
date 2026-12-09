# research/sortnet: 깊이 13 정렬 네트워크 탐색 (n = 29~32)

목표: 2026-11-20 Dobbelaere 표에서 n=29~32의 깊이 상한은 14다(하한 10). 깊이 13 네트워크 하나를 찾으면 기록이고, 제3자는 `sortnet verify`로 2^n 입력을 1초 안에 전수 검사해 진위를 판별할 수 있다. 결과와 음성 결과 표는 [`RESULTS.md`](RESULTS.md).

## 파이프라인

```text
부분 접두부 성장 (grow)  →  중첩 (nest)  →  탐욕 6층 (prefix, 빔)  →  SAT 7층 (encode + solve.py)  →  디코딩·untangle·2^n 검증 (decode)
```

2차(2026-12-09)부터는 탐욕 6층을 건너뛰고 5층 접두부 뒤 8층을 통째로 SAT에 맡기는 형태(6층도 SAT가 고른다)를 주력으로 쓴다. 탐욕 6층이 좋은 완성을 걸러 낸다는 것이 확인됐기 때문이다([`RESULTS.md`](RESULTS.md) 8절).

1. **부분 접두부**: `sortnet search grow <m> --depth 5 --beam 256 --first-k K`. 반사 대칭 5층 접두부를 층마다 빔으로 키운다. `K`는 첫 층의 자기 거울 비교기 `(c, m-1-c)` 개수로, 대칭 재표기로 서로 바뀌지 않는 첫 층 유형을 나눈다. 12채널에서 Wang 논문의 최선 4개와 같은 출력 수(34, 34, 35, 35)를 찾는다.
2. **중첩**: `nest:<바깥>+<안>`은 바깥 부분의 위 절반, 안 부분 전체, 바깥 부분의 아래 절반 순서로 채널을 놓는다. 두 부분이 각각 대칭이면 전체도 대칭이다(Wang의 16+12 배치).
3. **탐욕 6층**: 비교기와 그 거울상을 하나씩 더하며 출력 집합 크기를 줄이는 빔(폭 64). Wang 논문의 28채널 5층 접두부에서 논문과 똑같은 6층을 찾는다.
4. **SAT 인코딩**: 접두부 출력 집합 중 정렬되지 않은 벡터만, 거울-보수 쌍에서 하나씩. 벡터마다 앞쪽 0과 뒤쪽 1 사이 창의 채널만 변수로 두고, 1을 앞으로만 밀어내는 단방향 절(각 변수는 참값의 상계)과 마지막 출력의 위 `n-w`개 채널을 0으로 고정하는 절을 쓴다. 비교기는 무게를 보존하므로 이것으로 충분하다. 마지막 층은 인접 비교기만, 그 앞 층은 폭 3 이하(Codish 외 2019, Lemma 4·Cor. 2·Lemma 7). 거울 변수는 공유한다.
5. **검증**: 모델을 디코딩해 접두부와 접합하고 untangle(Knuth 5.3.4 연습문제 16)한 뒤 `verify`로 2^n 전수 검사를 통과해야만 결과로 남긴다. UNSAT은 "이 접두부와 이 제약 아래 깊이 d 완성 없음"이라는 조건부 음성 결과다.

## 스크립트

| 파일 | 역할 |
|---|---|
| `solve.py PREFIX D` | 인코딩 → pysat CaDiCaL 1.9.5 → 디코딩·검증, JSON 한 줄 로그 |
| `scan.py --outer ... --inner ...` | 부분 접두부 조합을 6층 후 출력 수로 순위화 |
| `loop.py --scan T --n N` | 스캔 상위 접두부를 차례로 SAT에 넣는 기록 루프 (병렬, 발견 시 중단) |
| `reproduce.py [--quick]` | n=16 깊이 9, n=28 깊이 13을 처음부터 재도출 (보정) |
| `table.py LOG...` | 로그를 결과표로, 접두부 파일을 `results/prefixes/`에 보관 |
| `batch.py JOBS.tsv --jobs K --log L` | 접두부·깊이·인코딩 옵션 목록을 병렬로 `solve.py`에 넣는다 (작업마다 별도 작업 디렉터리) |
| `partial.py SPEC OUT (--keep K \| --fixed "i,j;...")` | 마지막 층을 일부만 고정한 접두부를 만든다 (`--merge-last`용) |
| `enumerate.py PREFIX D --count K --out DIR` | 같은 인스턴스의 해를 여러 개, 첫 SAT 층이 서로 다르게 모은다 (SAT가 고르는 층 연구용) |
| `cubes.py PARTIAL.txt C OUTDIR` | 채널 C의 6층 짝으로 큐브 분할: C를 쉬게 두는 큐브 하나와 짝 p·방향마다 하나(거울 비교기도 함께 고정). `batch.py` 작업 목록을 출력한다 |
| `cegar.py PREFIX D [--init K] [--add K]` | 반례 유도 풀이: 출력 벡터를 일부만 넣고 풀어, 접미부가 정렬하지 못하는 벡터만 더해 가며 같은 솔버로 다시 푼다 (`encode --groups` 사용) |
| `phase0_probe/` | Phase 0 프로브 원본 (트랙 A) |
| `calibration/` | Wang 2025의 28채널 네트워크(인코더 보정용)와 자체 재현 결과 |

탐욕 층 빔(`sortnet search prefix`)은 `--extend-last`(접두부의 부분 마지막 층을 마저 채운다)와 `--nowithin "A;B"`(그룹 사이 비교기만 더한다)를 받는다.

인코더 옵션(`sortnet search encode`, `solve.py --enc-flags=...`):

| 옵션 | 뜻 |
|---|---|
| `--asym` | 대칭 제약 없음 |
| `--tau refl\|hyperK\|list` | 반사 대신 다른 대합을 거울로 |
| `--sym-layers K` | 앞 K개 SAT 층만 대칭, 나머지 자유 (쌍대 축약 끔) |
| `--merge-last` | 첫 SAT 층이 접두부의 부분 마지막 층을 채운다 (전체 깊이 = 접두부 + SAT − 1) |
| `--fix c=1,d=0` | 입력 채널을 +∞(1)/−∞(0)로 고정한 출력만 정렬. 디코딩이 그 채널을 지워 n−k채널 네트워크를 검증한다 |
| `--idle c,...` | 첫 SAT 층이 채널 c(와 거울)를 쓰지 못하게 한다 (`--merge-last`와 함께 큐브 분할용) |
| `--groups` | `<base>.groups`에 벡터마다 첫 절 번호와 벡터 값을 쓴다 (`cegar.py`용) |
| `--first-nowithin "0-7,22-29;8-21"` | 첫 SAT 층이 같은 그룹(`;`로 나눔) 안의 두 채널을 비교하지 못한다. 예: 두 중첩 부분을 가로지르는 비교기만 (RESULTS.md 8.10절) |

`solve.py --config "elimreleff=10,stabilizeonly=1,subsumereleff=60,seed=3"`처럼 CaDiCaL 옵션을 줄 수 있고, `batch.py` 작업 목록의 다섯 번째 열도 같은 값이다. 풀이 시간의 시드 편차가 커서(RESULTS.md 8.9절) 시드 목록을 적당한 제한 시간으로 돌리는 편이 낫다.

필요한 것: `cargo build --release -p sortnet`, `pip install python-sat numpy`.

```sh
python3 research/sortnet/reproduce.py --quick           # 약 1분: n=16 d9, n=28 d13
python3 research/sortnet/solve.py research/sortnet/results/prefixes/<file> 7   # 표의 한 줄 재실행
python3 research/sortnet/solve.py research/sortnet/results/prefixes/<partial file> 8 --enc-flags=--merge-last
```
