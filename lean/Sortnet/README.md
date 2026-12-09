# Sortnet — `crates/sortnet` 네트워크의 Lean 4 증명

`crates/sortnet`이 내보내는 정렬 네트워크가 **모든 입력을 정렬한다**는 것을 Lean 4로 증명한다.
키 타입은 아무거나, 비교는 아무 전순서(total preorder)나 된다. 유한 검사까지 전부 Lean 커널이
검사하며(`decide +kernel`), `native_decide`도 `sorry`도 쓰지 않는다.

## 정리

| 정리 | 내용 |
|---|---|
| `Sortnet.zero_one_principle` | 0-1 입력을 전부 정렬하는 네트워크는 모든 입력을 정렬한다 |
| `Sortnet.run_perm` | 네트워크 출력은 입력을 채널 전단사로 읽은 것(순열)이다 |
| `Sortnet.Sorted.le_of_le` | 인접 순서가 맞으면 모든 `i ≤ j`에서 순서가 맞다 |
| `Sortnet.kcheck_sound` | 커널용 체커가 `true`면 그 네트워크는 정렬한다 |
| `Sortnet.check_sound` | 컴파일 코드용 체커가 `true`면 그 네트워크는 정렬한다 |
| `Proofs.n28_sorts` … `n32_sorts` | `networks/n28…n32*.txt` 다섯 개 (n=28 깊이 13, n=29~32 깊이 14) |
| `Proofs.batcher8_sorts`, `batcher16_sorts`, `batcher32_sorts` | `fixed.rs`의 8·16·32키 직선 코드 네트워크 |
| `Proofs.batcher8_dropLast_rejected`, `batcher16_dropLast_rejected`, `n28_minus_one_rejected` | 비교기 하나 빠진 네트워크는 체커가 거부한다(체커가 공허하지 않음) |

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
모든 정리가 Lean 표준 공리(`propext`, `Classical.choice`, `Quot.sound`)만 쓴다. 믿어야 하는
것은 Lean 커널, 그리고 위 정의(`Sorts`, `run`, `Sorted`)가 "정렬한다"를 제대로 말한다는 것뿐이다.

네트워크 데이터 `Sortnet/Networks.lean`과 증명 모듈 `Sortnet/Proofs/N*.lean`,
`Batcher*.lean`은 `scripts/sortnet_networks.py`가 `crates/sortnet/networks/*.txt`와
`src/kernels/fixed.rs`에서 생성하고, `make verify`가 `--check`로 Rust 쪽과 같은지 확인한다.

증명하지 않은 것: Rust 커널 코드 자체(AVX2 전치, 직선 코드 min/max)가 비교기 목록을 그대로
실행한다는 것. 그쪽은 crate의 `selftest`(0-1 전수 + 무작위 10^7 배열 차분)가 맡는다.

## 커널 체커 (`Sortnet/KChecker.lean`, 건전성은 `Sortnet/KSoundness.lean`)

1. 첫 층의 비교기들이 서로 다른 채널을 쓰면, 첫 층 뒤의 모든 0-1 벡터는 각 쌍에서
   `w i ≤ w j`를 만족한다(`first_layer_ordered`). 그래서 나머지 비교기가 그런 벡터만
   정렬하면 된다: 쌍마다 4가지 대신 3가지, n=32에서 2^32 대신 3^16.
2. 커널은 `Nat` 연산을 GMP로 계산한다. 그래서 채널마다 큰 `Nat` 하나를 두고 비트 하나를
   레인(0-1 벡터 하나)으로 쓴다. 첫 층 쌍 14개의 모든 상태(3^14 = 4,782,969 레인)를 한 번에
   담고, 비교기 하나는 두 수의 `&&&`와 `|||`다. 모든 레인이 첫 층 조건을 만족하는 벡터라
   마스크가 필요 없고, 정렬 판정은 인접 채널마다 `x k &&& x (k+1) = x k` 하나다.
3. 한 상자에 들어가지 않는 쌍·채널은 바깥에서 나열한다(n=32는 쌍 2개, 상자 9개). 상자마다
   별도 선언으로 증명해서 커널 캐시가 상자 사이에 풀린다(`kcheck_of_boxes`).

어떤 조각을 상자에 넣을지(`kplan`)는 증명이 필요 없다. `kcheckWith`가 받은 분할을 다시
검사한다(쌍은 첫 층에서 왔는가, 모든 채널이 덮였는가, 비교기가 `i < j < n`인가).

`Sortnet/Checker.lean`의 `check`는 같은 축약을 컴파일 코드에 맞춘 판(54레인 워드, 깊이 우선
탐색)이고 따로 건전성 증명이 있다. 새 네트워크를 빠르게 확인할 때 쓴다.

## 실행

```sh
make lean      # 저장소 루트. 4 vCPU에서 처음부터 약 17초, lean 프로세스 합계 최대 약 5.4GB
python3 lean/scripts/sortnet_networks.py   # 네트워크를 바꾼 뒤 생성 파일 재생성
```

| 네트워크 | 상자 | 커널 시간 |
|---|---|---|
| n28 | 1 | 1.5초 |
| n29 | 2 | 4.9초 |
| n30 | 3 | 5.7초 |
| n31 | 6 | 8.8초 |
| n32 | 9 | 14초 |
| batcher8 / 16 / 32 | 1 / 1 / 9 | 0.3초 / 0.5초 / 13초 |
