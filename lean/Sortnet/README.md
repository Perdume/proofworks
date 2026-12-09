# Sortnet — `crates/sortnet` 네트워크의 Lean 4 증명

`crates/sortnet`이 내보내는 정렬 네트워크가 **모든 입력을 정렬한다**는 것을 Lean 4로 증명한다.
키 타입은 아무거나, 비교는 아무 전순서(total preorder)나 된다. 0-1 원리와 체커 건전성은 커널이
검사한 증명이고, 32채널 크기의 유한 검사는 `native_decide`로 돌린다(아래 "신뢰 기반").

## 정리

| 정리 | 내용 | 유한 검사 |
|---|---|---|
| `Sortnet.zero_one_principle` | 0-1 입력을 전부 정렬하는 네트워크는 모든 입력을 정렬한다 | 없음 |
| `Sortnet.run_perm` | 네트워크 출력은 입력을 채널 전단사로 읽은 것(순열)이다 | 없음 |
| `Sortnet.Sorted.le_of_le` | 인접 순서가 맞으면 모든 `i ≤ j`에서 순서가 맞다 | 없음 |
| `Sortnet.check_sound`, `checkFlat_sound` | 체커가 `true`면 그 네트워크는 정렬한다 | 없음 |
| `Proofs.n28_sorts` … `n32_sorts` | `networks/n28…n32*.txt` 다섯 개 (n=28 깊이 13, n=29~32 깊이 14) | `native_decide` |
| `Proofs.batcher8_sorts` | `fixed.rs`의 8키 직선 코드 네트워크 | 커널(`decide +kernel`) |
| `Proofs.batcher16_sorts`, `batcher32_sorts` | `fixed.rs`의 16·32키 직선 코드 네트워크 | `native_decide` |
| `Proofs.batcher8_dropLast_rejected`, `n32_minus_one_rejected` | 비교기 하나 빠진 네트워크는 체커가 거부한다(체커가 공허하지 않음) | 커널 / `native_decide` |

`Sorts n net`의 뜻 (`Sortnet/Network.lean`):

```lean
def Sorts (n : Nat) (net : List Comparator) : Prop :=
  ∀ (α : Type u) (le : α → α → Bool), TotalPreorder le →
    ∀ v : Nat → α, Sorted le n (run le net v)
```

비교기 `(i, j)`는 `le (v i) (v j)`이면 그대로, 아니면 두 채널을 바꾼다. `run`은 비교기를
목록 순서대로 적용한다. `Sorted le n w`는 `∀ k, k + 1 < n → le (w k) (w (k+1))`.

## 신뢰 기반

`Sortnet/Audit.lean`이 정리마다 공리 목록을 `#guard_msgs`로 고정한다(바뀌면 빌드 실패).

- 이론(`zero_one_principle`, `check_sound` 등)과 `batcher8_sorts`: Lean 표준 공리
  (`propext`, `Classical.choice`, `Quot.sound`)만.
- `native_decide`를 쓴 정리: 표준 공리 + `…_check._native.native_decide.ax_1_1` 하나.
  "이 `Bool` 식을 컴파일된 코드로 계산하면 `true`"라는 사실 하나를 커널 대신 Lean 컴파일러와
  런타임에 맡긴다는 뜻이다. 그 사실에서 정리까지는 전부 커널이 검사한다.
- `native_decide`를 쓰는 이유: 커널 환원은 16키 Batcher 네트워크 검사에도 약 55초가 걸리고
  32채널(3^16개 상태)은 닿지 않는다. 컴파일된 체커는 n=32를 약 5초에 끝낸다.
- 네트워크 데이터 `Sortnet/Networks.lean`은 `scripts/sortnet_networks.py`가
  `crates/sortnet/networks/*.txt`와 `src/kernels/fixed.rs`에서 생성하고, `make verify`가
  `--check`로 Rust 쪽과 바이트 단위로 같은지 확인한다.

증명하지 않은 것: Rust 커널 코드 자체(AVX2 전치, 직선 코드 min/max)가 비교기 목록을 그대로
실행한다는 것. 그쪽은 crate의 `selftest`(0-1 전수 + 무작위 10^7 배열 차분)가 맡는다.

## 체커 (`Sortnet/Checker.lean`, 건전성은 `Sortnet/Soundness.lean`)

`crates/sortnet/src/verify.rs`와 같은 축약을 쓴다.

1. 첫 층의 비교기들이 서로 다른 채널을 쓰면, 첫 층 뒤의 모든 0-1 벡터는 각 쌍에서
   `w i ≤ w j`를 만족한다(`first_layer_ordered`). 그래서 나머지 비교기가 그런 벡터만
   정렬하면 된다: 쌍마다 4가지 대신 3가지, n=32에서 2^32 대신 3^16.
2. 비트 슬라이스: 채널마다 `Nat` 워드 하나, 같은 비트 위치(레인)끼리 0-1 벡터 하나.
   비교기는 두 워드에 `(a &&& b, a ||| b)`. 워드는 54비트라 컴파일된 코드에서 박싱되지 않는다.
3. 첫 층 쌍 세 개(3^3 = 27)와 외톨이 채널 하나(2)를 54개 레인에 고정 패턴으로 펼치고,
   나머지 채널은 깊이 우선으로 나열한다(쌍은 3갈래, 외톨이 채널은 2갈래).

어떤 채널을 레인에 둘지(`plan`)는 증명이 필요 없다. `checkWith`가 받은 분할을 다시 검사한다
(쌍은 첫 층에서 왔는가, 모든 채널이 덮였는가, 비교기가 `i < j < n`인가).

## 실행

```sh
make lean                       # 저장소 루트. 4 vCPU에서 처음부터 약 12초
python3 lean/scripts/sortnet_networks.py   # 네트워크를 바꾼 뒤 Networks.lean 재생성
```

`precompileModules = true`(lakefile)가 있어야 `native_decide`가 체커를 네이티브 코드로 돌린다.
없으면 IR 인터프리터로 돌아 약 45배 느리다.
