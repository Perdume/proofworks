# ramsey

외부 의존성 0개의 작은 램지 수 도구. 램지 그래프 검증기, 정확한 한 정점 확장 탐색(해가 없으면 RUP 반박 증명까지),
정규 표지(동형 판정), 대칭을 가정한 램지 CNF 생성기, 스트리밍 DRAT 증명 검사기를 한 엔진에 묶었다.
R(5,5) 연구 기록과 결과표는 [research/ramsey](../../research/ramsey/README.md)에 있다.

- **그래프** `ramsey::graph`: 64정점 이하 그래프를 정점마다 `u64` 이웃 마스크 하나로 저장. graph6 읽기·쓰기, 비트셋 클리크 탐색·계수, `(s,t)`-그래프 판정.
- **한 정점 확장** `ramsey::extend`: 새 정점의 이웃 집합 S는 "S 안에 K_{s-1} 없음, 여집합 안에 독립 (t-1)-집합 없음"을 만족해야 한다. 이 CNF를 단위 전파 + 분기(DPLL)로 전부 나열하고, 해가 없으면 닫힌 탐색 노드마다 결정 경로의 부정을 RUP 보조정리로 남겨 반박 증명을 만든다.
- **다정점 재확장** `ramsey::swap`: `k`개 정점을 지운 부분그래프에 `r`개 정점을 다시 붙이는 모든 방법. 새 정점끼리 이루는 클리크·독립집합 조건까지 포함한 필요충분 조건으로 나열한다.
- **정규 표지** `ramsey::iso`: 불변량 색칠 → 등분 세분(1-WL) → 개체화 분기, 잎 중 사전순 최소 인접행렬. 자기동형군이 작은 그래프(여기서 다루는 램지 그래프는 |Aut| ≤ 2)를 위한 구현.
- **CNF** `ramsey::cnf`: DIMACS 입출력, 소수 차수 자기동형 σ(길이 p 순환 k개 + 고정점 f개)를 가정한 `(s,t,n)` 램지 공식(정점쌍 궤도마다 변수 하나), Sinz 순차 카운터 차수 제약, 사전순 대칭 깨기.
- **DRAT 검사기** `ramsey::drat`: 텍스트·이진 DRAT를 스트림으로 읽어 RUP/RAT를 전진 검사하고 삭제를 반영한다. 빈 절을 유도해야만 통과.
- **큐브 인증서** `ramsey::cube`: `c cube L1 .. Lm 0` 줄로 나뉜 DRAT 스트림. 큐브마다 "공식 + 큐브 단위 절"의 반박을 따로 (병렬로) 검사하고, 큐브들이 완전한 이진 결정 트리의 잎인지 확인한다.

`unsafe` 없음(`#![forbid(unsafe_code)]`), 라이브러리는 wasm32로도 빌드된다.

## CLI

```text
ramsey check S T FILE.g6...                 모든 그래프가 (S,T)-그래프인지
ramsey extend S T FILE.g6 [--certify] [--complements]
                                            한 정점 확장 개수, 없으면 RUP 반박을 만들어 DRAT 검사기로 확인
ramsey canon FILE.g6 [--aut] [--complements]  정규 graph6 (+ |Aut|)
ramsey enumerate S T NMAX                   (S,T)-그래프 전부를 차수별로 생성(동형 제거)해 개수 출력
ramsey swap K S T FILE.g6                   K개 삭제 후 K개(그리고 K+1개) 재확장, 알려진 집합 밖 그래프 출력
ramsey sym-cases N                          N정점 위 소수 차수 순열의 순환 유형
ramsey sym-cnf N S T P K [--degree LO HI] [--sb|--sb2|--sb3]   대칭 램지 공식(DIMACS)
ramsey sym-check N S T P K PROOF [...]      같은 공식을 직접 다시 만들어 DRAT 증명 검사(PROOF는 - 가능)
ramsey cube-check N S T P K PROOF [...]     같은 공식의 큐브 분할 인증서 검사(--threads N)
ramsey cube-cover RECIPE                    레시피의 큐브들이 완전한 결정 트리인지
ramsey drat FORMULA.cnf PROOF               일반 DRAT 검사
```

```console
$ ramsey extend 5 5 data/r55_42some.g6 --complements --certify
656 graphs: 656 have no one-vertex extension, 0 extensions in total; 29896 search nodes, 0.49s
refutations: 656 checked by the DRAT checker, 29896 RUP lemmas in total (largest 53)
$ ramsey enumerate 4 4 18 --threads 1 | tail -2
n=18: 0 (178.4s)
R(4,4) = 18: no (4,4)-graph on 18 vertices
```

`data/r55_42some.g6`는 McKay의 [Ramsey graphs](https://users.cecs.anu.edu.au/~bdm/data/ramsey.html) 페이지에 있는
(5,5,42)-그래프 328개(여집합까지 656개, McKay–Radziszowski 1997)를 그대로 옮긴 것이다.

## 게이트

`make verify` (crate 폴더에서, 4 vCPU 약 40초):

1. `unsafe` 감사, wasm32 빌드
2. `cargo test`: 확장 탐색과 다정점 재확장을 무차별 대입과 대조, RUP 반박을 DRAT 검사기로 확인, DRAT 검사기(RUP·RAT·삭제·두 형식, 거짓 보조정리 거부), 정규 표지(무작위 재표지 불변, C_n·Petersen 자기동형군 크기), 순차 카운터·사전순 제약의 정확성, 대칭 깨기가 모든 동형류의 대표를 남기는지
3. 656개 (5,5,42)-그래프 검증, 서로 비동형, |Aut| 분포 212×1 + 116×2 (논문 값과 일치)
4. 656개 모두 43정점으로 확장 불가, 반박 656개를 DRAT 검사기로 확인
5. 1정점 교체 폐포: 새 (5,5,42) 그래프 0, (5,5,43) 그래프 0
6. `certs/sym/MANIFEST`의 DRAT 인증서 전부: 공식을 매개변수에서 다시 만들어 검사
7. 음성 검사: 유효한 증명도 만족 가능한 공식(41정점 순환 그래프)에는 거부, 빈 절을 뺀 증명도 거부
8. 큐브 인증서: 19:2를 큐브 4개로 나눈 인증서 통과, 큐브 하나를 빼거나 한 큐브의 증명을 비우면 거부,
   `certs/cubes/*.tree` 레시피(3:10, 3:11, 5:8)의 큐브가 완전한 결정 트리인지

`make verify-full`: 위에 더해 2정점 교체(약 40초)와 3정점 교체(4 vCPU 약 11분) 폐포를 다시 계산해 기록과 대조.

`make cubes-rebuild` (게이트 밖, python-sat 필요): 레시피의 잎을 기록된 시드로 다시 풀어 인증서를 만들고 `cube-check`로
검사한다(증명은 디스크에 한 번만 쓰고 검사기로 바로 흘려 보낸다). 풀이 CPU·검사 CPU·디스크: 3:10은 5분·21분·1 GB,
3:11은 27분·95분·4.5 GB, 5:8은 70분·4.4시간·11 GB.
