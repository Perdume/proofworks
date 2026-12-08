# research/sortnet: 깊이 13 정렬 네트워크 탐색 (n = 29~32)

목표: 2026-11-20 Dobbelaere 표에서 n=29~32의 깊이 상한은 14다(하한 10). 깊이 13 네트워크 하나를 찾으면 기록이고, 제3자는 `sortnet verify`로 2^n 입력을 1초 안에 전수 검사해 진위를 판별할 수 있다. 결과와 음성 결과 표는 [`RESULTS.md`](RESULTS.md).

## 파이프라인

```text
부분 접두부 성장 (grow)  →  중첩 (nest)  →  탐욕 6층 (prefix, 빔)  →  SAT 7층 (encode + solve.py)  →  디코딩·untangle·2^n 검증 (decode)
```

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
| `phase0_probe/` | Phase 0 프로브 원본 (트랙 A) |
| `calibration/` | Wang 2025의 28채널 네트워크(인코더 보정용)와 자체 재현 결과 |

필요한 것: `cargo build --release -p sortnet`, `pip install python-sat numpy`.

```sh
python3 research/sortnet/reproduce.py --quick           # 약 1분: n=16 d9, n=28 d13
python3 research/sortnet/solve.py research/sortnet/results/prefixes/<file> 7   # 표의 한 줄 재실행
```
