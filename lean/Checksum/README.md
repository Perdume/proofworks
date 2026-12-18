# Checksum — CRC-64 해밍 거리 표(OP-20)의 Lean 4 증명

`research/checksum-hd/RESULTS.md`의 표(ECMA-182, Jones, NVMe, ISO의 HD별 최대 데이터 길이)를
Lean 4로 정리로 적는다. 코어 Lean만 쓰고(Mathlib 없음) `lake build --wfail`로 약 40초(4코어)에
검사된다. `sorry`도 `native_decide`도 없다.

## 명세 (`Checksum/Spec.lean`, 믿어야 하는 유일한 파일)

나머지(remainder)는 `2^64` 미만 자연수, `x`를 곱하는 것은

```lean
def mulx (p u : Nat) : Nat :=
  ((u <<< 1) % 2 ^ 64) ^^^ (if u.testBit 63 then p else 0)
```

(생성다항식 `g = x^64 + p`). `syn p e = x^e mod g`는 1에서 `mulx`를 `e`번, 오류 패턴은
비어 있지 않은 순증가 위치 목록이고 그 나머지 `synSum p E`는 `syn p e`의 XOR이다.

| 정의 | 뜻 |
|---|---|
| `HDAtLeast p n h` | `n`비트 코드워드 안의 `1 .. h-1`비트 오류는 전부 검출 |
| `Entry p h k` | Koopman 표의 칸: `k`비트 데이터는 HD ≥ `h`, `k + 1`비트는 아님 |
| `EntryIn p h lo hi` | 칸이 존재하고 `[lo, hi]` 안에 있음 (구간으로만 아는 칸) |
| `MultipleAt p w D` | 무게 `w`, 최저항 `x^0`, 차수 `D`인 `g`의 배수가 있음 (증거) |
| `NoneBelow p w N` | 무게 `w`, 최저항 `x^0`인 배수는 모두 차수 ≥ `N` (전수 탐색이 보이는 것) |

## 정리

| 정리 | 내용 |
|---|---|
| `crc_undetected_iff` | 비트 단위 CRC 알고리즘(초깃값·최종 XOR 아무거나)에서, 위치 `E`의 비트(메시지·검사 비트)를 뒤집은 오류를 수신 측 비교가 놓치는 것은 `synSum p E = 0`일 때뿐 — 명세가 실제 CRC 검사와 같다는 증명 |
| `crc_detects` | `HDAtLeast p n h`이면 `n`비트 코드워드의 `1 .. h-1`비트 오류는 전부 수신 측 비교에서 걸림 |
| `check_ecma182`, `check_we`, `check_xz`, `check_redis`, `check_nvme`, `check_go_iso` | 그 알고리즘이 `"123456789"`에서 카탈로그(RevEng) 검사값을 그대로 냄 — 바이트를 최하위 비트부터 읽고 끝에 레지스터를 뒤집는 반사형(XZ·Redis·NVMe·Go)도 같은 레지스터 (`Catalogue.lean`) |
| `hdAtLeast_iff` | `p`가 홀수면 `HDAtLeast p n h ↔ ∀ w < h, NoneBelow p w n` (HD를 최소 배수로 환원) |
| `entry_of`, `entry_le`, `le_entry`, `entry_exists`, `entry_unique` | 증거와 탐색이 칸을 정하는 방식 |
| `hdAtLeast_64` | 64비트 이하 코드워드의 오류는 전부 검출 |
| `synPow_eq`, `multipleAt_of_check` | 제곱-곱셈으로 `x^e mod g`를 `e < 2^64` 전체에서 바르게 계산 → 증거를 커널 계산 하나로 검사 |
| `orderCheck_sound`, `isPrime_of_check` | `x`의 위수 증명서(소인수분해 + 소수 판정)로 무게 2를 증명 |
| `noneBelow_odd` | `p`의 1비트 수가 홀수(`x+1`이 `g`를 나눔)면 홀수 무게 배수는 없음 (ECMA-182) |
| `Gf.F` (`Gf.lean`) | `GF(2^15) = GF(2)[x]/(x^15 + x + 1)`을 `Lean.Grind.CommRing`으로: `x`의 위수 32,767과 모든 0 아닌 원소가 `x`의 거듭제곱임을 커널이 확인, 영인자 없음 |
| `Bch.ecma_w6` (`Bch.lean`) | 탐색 없이: ECMA-182의 `g`는 차수 65,534 미만에 무게 6 배수가 없음. `g`는 `α`, `α^3`, `α^5`(GF(2^15))와 `1 + ε`(`(x+1)^2 \| g`)에서 0이고, 뉴턴 항등식(`grind`)으로 위치가 `n = 32,767` 간격 쌍으로 묶여 위치 합이 홀수가 되는데 `(x+1)^2 \| g`가 이를 막음 |
| `Bch.ecma_w4` (`Bch.lean`) | 탐색 없이: 차수 126,765 미만에 무게 4 배수가 없음. 위치는 `{0, kn, b, b + jn}`(`k, j ≤ 3`, `k + j` 짝수), `g`의 차수 17 인수 `p₁₇`(여기서 `x`의 위수는 소수 `2^17 - 1`)로 보면 `x^b (1 + x^{jn}) = 1 + x^{kn}`이 `b`를 하나로 정함 → 기준 아래 해는 없고 `(1, 3)`의 해가 차수 정확히 126,765인 증거 |
| `Checksum.Ecma.table` … `Iso.table` | 생성기별 표 한 행 전체 |

표 파일 `Checksum/{Ecma,Jones,Nvme,Iso}.lean`은 `research/checksum-hd/gen_lean.py`가 증거 파일과
탐색 로그에서 만든다(`make verify`의 `checksum-sync`가 최신인지 확인). 각 파일은 증거 전부를
`decide +kernel`로 검사하고, `x`의 위수를 증명하고, 전수 탐색 결과를 구조체 `Searches`의
필드로 모은다.

## 신뢰 기반

- 무조건 증명: 모든 칸의 상한과 칸의 존재, 무게 2(위수)와 ECMA-182의 홀수 무게, ECMA-182의
  무게 4(126,765 미만)·무게 6(65,534 미만), 그리고 이것만 쓰는 칸(네 생성기의 HD 3,
  ECMA-182의 HD 3~8: `Ecma.hd5 : Entry p 5 126701`, `Ecma.hd7 : Entry p 7 65470`은 가정 없음).
- 가정: 나머지 칸의 하한은 `Searches`(로그에 남은 전수 탐색)를 가정으로 받는다. 큰 탐색은
  `10^12 ~ 10^13`개 후보를 훑어서 커널로는 돌릴 수 없다. 탐색 프로그램은
  `research/checksum-hd/cross_check.py`·`hdfast_brute.py`가 무차별 대입, 독립 Python 탐색,
  Koopman 공개값, 서로 다른 엔진끼리 비교한다.
- 공리: `propext`, `Classical.choice`, `Quot.sound`만 (`#guard_msgs`로 고정).
