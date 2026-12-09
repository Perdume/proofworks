# sortnet

외부 의존성 0개의 정렬 네트워크 크레이트. 증명(전수 검증)과 탐색(SAT)과 제품(정렬 커널)을 한 엔진으로 묶는다.

- **검증기** `sortnet::verify`: 0-1 원리 전수 검사. 256개 입력을 한 워드(`[u64; 4]`, AVX2 레지스터 하나)에 비트슬라이스로 넣고, 첫 층 비교기가 `00, 01, 10, 11`을 `00, 01, 11` 세 상태로 접는다는 점을 이용해 2^n 입력 대신 첫 층 이후 상태(완전 매칭이면 3^(n/2))만 센다. 판정, 반례, "한 번도 교환하지 않는 비교기" 집합은 전수 검사와 같다.
- **탐색** `sortnet::search`: 접두부 출력 집합(성분 곱으로 계산), 반사 대칭 빔 확장(Wang 2025의 탐욕 층), 다단 접두부 성장, 중첩 접두부, 창 축약 단방향 SAT 인코딩(DIMACS/raw 출력, 모델 디코딩, 접합 후 untangle과 전수 재검증).
- **커널** `sortnet::kernels`: 분기 없는 `sort_small`(길이 0~64), 배열 묶음을 레인으로 전치해 비교기 하나를 벡터 min/max 한 쌍으로 처리하는 `batch_sort`, 출력 앞 k개만 남기도록 가지친 네트워크로 하는 `batch_top_k`. 키: 정수 전부, `f32`/`f64`(IEEE 754 totalOrder). 8·16·32키 32비트 키(u32, i32, f32)는 네트워크를 직선 코드로 펼쳐 AVX2 레지스터 블록 위에서 돌린다.
- **저장 네트워크** `sortnet::networks`: `networks/*.txt`(n=28 깊이 13, n=29~32 깊이 14, 모두 현 상한과 같음)와 Batcher 생성기. `best_depth(n)`, `best_size(n)`이 둘 중 나은 것을 돌려준다.

`unsafe`는 `src/arch.rs` 하나에만 있다(런타임 AVX2 분기, 8x8/4x4 전치, 직선 코드 커널의 레지스터 min/max). 같은 네트워크의 스칼라 경로가 기준이고, 테스트와 `selftest`가 둘을 대조한다.

## CLI

```text
sortnet verify <net.txt>... [--threads T] [--redundant]   2^n 전수 검사 (반례 출력)
sortnet records <net.txt>...                               검사 + 2026-11-20 기록표와 비교
sortnet info | prune | drop | untangle | gen batcher|bitonic <n>
sortnet selftest [--n ARRAYS]                              커널 대 sort_unstable 차분 검사
sortnet bench [--quick]                                    커널 처리량 대 sort_unstable
sortnet search outputs|prefix|grow|orient|encode|decode    탐색 파이프라인 (research/sortnet/README.md)
```

네트워크 텍스트 형식은 Dobbelaere 표와 같다: 한 줄에 한 층, `[(0,1),(2,3)]`.

## 게이트

`make verify` (crate 폴더에서, 60초 이내):

1. `unsafe`가 `src/arch.rs` 밖에 없는지 검사
2. `cargo test` (검증기를 n≤14 모든 비교기 삭제 변이에서 무차별 대입과 대조, untangle, 커널)
3. `networks/*.txt` 전부 2^n 전수 통과, 기록표 대비 분류 출력
4. 커널 차분: n≤16의 모든 0-1 입력, 무작위 10^7 배열(u32, i32, f32 totalOrder, u64; 8·16·32 묶음, top-k, 길이 0~64 단일 정렬)
5. 성능: 32키 u32 배치 정렬이 `sort_unstable`의 5배 이상 (2^16 배열, 캐시 안. 실측 7.3~8.1배)

`make verify-full`: 2^20 배열 전체 벤치(메모리 대역폭 한계, 참고용), 1스레드 재검증, `research/sortnet/reproduce.py --quick`(n=16 깊이 9, n=28 깊이 13을 이 파이프라인으로 처음부터 재도출, 약 1분).

루트에서 `make verify.sortnet`은 의존성 검사(hygiene) 뒤에 같은 게이트를 돈다. 4 vCPU에서 빌드 포함 약 21초.

## Lean 증명

`lean/Sortnet/`(`make lean`): 0-1 원리와 이 검증 전략(첫 층 축약 + 비트 슬라이스)을 따르는 체커의 건전성을 Lean 4로 증명하고, `networks/*.txt` 다섯 개와 `fixed.rs`의 8·16·32키 네트워크가 모든 키 타입·모든 전순서에서 정렬한다는 정리를 얻는다. 유한 검사도 전부 Lean 커널이 한다(`native_decide` 없음, 표준 공리만). 정리 목록과 신뢰 기반은 `lean/Sortnet/README.md`.

## 실측 (4 vCPU Xeon 2.3GHz, AVX2)

| 항목 | 결과 |
|---|---|
| n=32 Batcher(191 CE) 2^32 입력 전수 검증 | 0.05초 (4스레드), 0.22초 (1스레드). Phase 0 C++ 프로브 0.68초 |
| 저장 네트워크 n=28~32 1스레드 전수 검증 | 0.03초(n=28) ~ 0.23초(n=32) |
| 비교기 하나 지운 n=32 변이 | 0.002초에 NOT SORTING과 반례 |
| n=28 깊이 13 재현 (자체 접두부 → SAT → 검증) | SAT 60초, 2^28 검증 0.06초 |

| `batch_sort` u32 x32 (2^16 배열) | 21.0 ns/배열, `sort_unstable` 169.3 ns, 8.07배 |
| `batch_sort` u32 x16 / x8 | 13.1배 / 12.0배 |
| `batch_top_k` u32 x32, k=4 | `select_nth_unstable` + 정렬 대비 4.2배 |

커널 처리량 전체 표와 2^20 배열 결과는 `research/sortnet/RESULTS.md` 7절.
