# unitdist

단위거리 그래프에 대한 주장(“이 점들은 모두 서로 거리 1로 이어진다”, “이 그래프는 4색으로 칠할 수 없다”)을 만든 프로그램을 믿지 않고 직접 확인하는 도구다. 외부 의존성은 없다.

평면 색칠 수 문제(Hadwiger–Nelson)의 기록 그래프는 대부분 원분체 `Q(ζ_n)` 안에 좌표가 있다. 부동소수점으로 거리 1을 판정하면 “거의 1”과 “정확히 1”을 구분할 수 없으므로, 이 도구는 `Z[ζ_n]`의 정수 계수로 정확히 계산한다. 색칠 불가능성은 SAT 증명(DRUP/DRAT)을 자체 검사기로 확인한다.

> English summary: a zero-dependency checker for unit-distance graph claims (Hadwiger–Nelson problem). Exact arithmetic in cyclotomic rings decides every unit distance; a forward DRUP/DRAT checker (with clause-core extraction) checks that coloring formulas are unsatisfiable; symmetry case splits are checked for coverage. Used here to re-verify, independently of the authors' toolchain, that the 449-vertex graph G449 of Heule and Przybocki (November 2026) is not 4-colorable.

## 무엇을 확인하나

| 명령 | 확인하는 것 |
|---|---|
| `unitdist graph FILE [--exact-all-pairs] [--colors K]` | 점이 서로 다른지, 거리 1인 쌍(정확 계산), 삼각형 수, 최대 차수, 파일에 든 색칠이 올바른지. `--colors K`는 색칠이 K색 이하인지까지 요구한다(χ ≤ K 인증서) |
| `unitdist rotation FILE --step K` | `ξ^K` 회전이 점 집합을 자기 자신으로 보내는 그래프 자기동형인지, 궤도 크기 |
| `unitdist star FILE --colors K --step R --ring-start U --cubes CUBES` | 대칭 케이스 분할이 모든 색칠을 덮는지 (아래), 각 케이스의 단위 리터럴 |
| `unitdist cnf FILE --colors K [--units '...']` | k-색칠 CNF (G449 저장소의 `build.py`와 같은 변수 번호 `k·v + c`) |
| `unitdist drup CNF PROOF\|- [--core OUT] [--trim OUT]` | DRUP/DRAT 증명이 빈 절을 유도하는지. `--core`는 반박에 실제로 쓰인 CNF 절 번호, `--trim`은 쓰인 보조정리만 남긴 증명 |
| `unitdist critical FILE --colors K --step R --certs CERTS` | 정점-임계성 인증서: 각 줄 `v c_0 … c_{V-1}`이 G − v의 올바른 K-색칠인지, 회전 `ξ^R`로 옮긴 인증서가 모든 정점을 덮는지 |

좌표 파일 형식은 G449 저장소의 `.k21` 형식을 일반화한 것이다: 첫 줄 `<이름> <n> <d> <D> <V>`, 이어서 V줄에 정수 d개(와 선택적으로 색). 한 줄이 점 `(c_0 + c_1 ξ + … + c_{d-1} ξ^{d-1}) / D`, `ξ = exp(2πi/n)`, `d = φ(n)`이다.

## 정확성의 근거

- **거리 1**: 두 점의 차 `e`에 대해 `e · conj(e) = D²`를 `Z[ξ]/Φ_n` 안에서 정수로 계산한다(`i128`, 모든 곱셈·덧셈에 오버플로 검사). 격자 + 부동소수점은 후보를 고르는 데만 쓰고, `--exact-all-pairs`는 모든 쌍을 정확히 판정해 거르기가 놓친 간선이 없음을 보인다.
- **대칭 분할**: 중심 `c`를 고정하는 회전 자기동형 `ρ`와 `c`의 이웃 `u`의 궤도(고리)를 잡는다. 색 치환으로 `c`의 색을 1로 둘 수 있고, 고리의 색 단어는 `{2..k}^m`에 있다. `ρ`를 적용하면 단어가 순환 이동하고 색 `{2..k}`를 치환하면 단어가 바뀌므로, `Z_m × S_{k-1}` 궤도마다 대표 하나만 반박하면 된다. `star`는 회전이 실제로 자기동형인지, 고리가 궤도인지, 주어진 단어 목록이 `{2..k}^m` 전체를 덮는지 모두 확인한다. 한 케이스를 정점 하나의 색 1..k로 더 쪼갠 분할 트리도 검사한다.
- **DRUP 검사기**: 순방향 검사로 모든 보조정리를 확인한다(건너뛰는 것 없음). RUP가 아니면 첫 리터럴에 대한 RAT를 시도한다. 삭제는 적용하되, 최상위 할당의 이유 절은 삭제하지 않는다(절 집합을 키우는 것은 건전성을 해치지 않고, 최상위 할당이 언제나 절 집합에서 유도됨을 보장한다). 텍스트와 바이너리 DRAT를 모두 읽는다.
- **코어**: `--core`는 각 보조정리의 RUP 충돌에서 쓰인 절(이유 절 포함)을 기록하고, 빈 절에서 거꾸로 따라가 반박이 실제로 쓴 원래 절만 남긴다. RAT 단계가 있으면 코어를 내지 않는다.

## 게이트

`make verify` (crate 폴더, 1초 남짓):

1. `forbid(unsafe_code)` 확인, `cargo test` (원분 다항식, 단위근, DRUP 양성·음성 사례, RAT, 바이너리 형식, 코어, 대칭 단어 수에 대한 번사이드 계산, 분할 트리)
2. 모저 스핀들을 `Q(ζ_33)`에서 처음부터 만든 `examples/moser.k33`: 간선 11개·삼각형 4개, 3-색칠 CNF의 손으로 쓴 DRUP 반박 통과, 같은 증명이 4-색칠 CNF는 반박하지 못함
3. G449(커밋·SHA-256 고정으로 내려받음): 모든 쌍 정확 판정 2198 간선, 7회 회전 자기동형(궤도 1 + 64×7), 53개 케이스가 모든 4-색칠을 덮음, 정점-임계성 인증서 65개가 449개 정점을 모두 덮음
4. 탐욕 확장 P27·P35·P50·P75(4691정점, 모든 쌍 정확 판정)의 5-색칠 인증서, 5-색칠이 4-색 인증서로 통과하지 않는 음성 검사

`make verify-full`: 53개 케이스를 CaDiCaL(pysat)로 다시 풀어 DRUP 증명을 만들고 이 crate의 검사기로 전부 확인한다(4 vCPU에서 수 시간, 증명 약 8 GB). 결과와 수치는 `research/hadwiger-nelson/RESULTS.md`.
