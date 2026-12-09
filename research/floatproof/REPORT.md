# floatproof 구현 보고서

floatproof는 외부 의존성 없는 실수 출력 라이브러리이자 검사 도구다. 세 가지를 낸다.

1. f16, bf16, FP8(E4M3, E5M2)을 std와 같은 규칙으로 최단 출력하는 포맷터. 모든 비트 패턴을 정의 그대로의 큰 정수 레퍼런스와 대조해 증명했다.
2. serde_json 1.0.157이 쓰는 zmij 1.0.23의 f64/f32 출력이 모든 유한값에서 최단 왕복 + 짝수 동률임을 보이는 지수별 인증서. Rust와 Python이 각자 다시 유도해 바이트 단위로 같아야 통과한다.
3. 판정 경계에 가장 가까운 값만 모은 코퍼스. 이 코퍼스로 Rust 실수 포맷터 9종을 돌려 lexical-core와 teju의 결함을 찾았다.

코드는 `crates/floatproof/`, 실제 crate를 돌리는 하네스와 오라클은 `research/floatproof/`에 있다. 증명 방법은 [crates/floatproof/PROOF.md](../../crates/floatproof/PROOF.md).

## 게이트 결과 (candidates/CANDIDATES-3.md §1)

| # | 게이트 | 결과 | 근거 |
|---|---|---|---|
| 1 | 외부 의존성 0, `no_std`, wasm32, `forbid(unsafe_code)` | 통과 | `make hygiene.floatproof`, `cargo build --target wasm32-unknown-unknown --no-default-features` |
| 2 | 인증서를 crate 안 검사기가 30초 안에 확인 | 통과 | `zmij-cert check`: f64 1.1초, f32 0.1초, 실패 0, 저장본과 바이트 일치. 독립 Python 검사기도 3초에 바이트 일치 |
| 3 | 최악 가수 코퍼스에서 레퍼런스와 zmij 일치 | 통과 | f64 48,587개, f32 5,837개. 실제 zmij 1.0.23 불일치 0 (`make verify-full`) |
| 4 | 저정밀도 포맷터 전수 대조 불일치 0 | 통과 | f16, bf16, E4M3, E5M2 전 비트 패턴 × 동률 규칙 2개. 외부 오라클(nightly std `f16` 11가지 스타일 720,896건, numpy/ml_dtypes)도 0 |
| 5 | f32 경로 2^32 전수 | 통과 | 실제 zmij 대 모델 64초, 불일치 0 |
| 6 | f16 포맷 10 ns 이하 | 통과 | `small::f16` 자릿수 8.1~8.4 ns. 문자열까지는 42 ns(half 68 ns) |

`make verify`는 23초, `make verify-full`은 2분 43초(4 vCPU)다.

## 인증서 수치

| | f64 | f32 |
|---|---:|---:|
| 구간(이진 지수 + 비정규) | 2,047 | 255 |
| 갭 평가(× 짝홀 2) | 26,607 | 3,311 |
| 하나씩 확인한 경계 가수 | 5,439 | 3,327 |
| 잉여류로 한꺼번에 확인 | 357류, 20,045,079,245,699,048개 | 114류, 37,333,537개 |
| 2의 거듭제곱(비정칙 경로) | 2,046 | 254 |
| 실패 | 0 | 0 |

변이 시험 6/6 거부. zmij의 `+6` 반올림 보정만 빼면 f64에서 정확히 두 값(`raw 209 sig 0x17c0747bd76fa1`, `raw 1239 sig 0x13de005bd620df`)이 틀어진다. 무작위 시험으로는 찾을 수 없는 위치다.

## 정정: 업스트림 Lean 증명

candidates/CANDIDATES-3.md는 "Żmij의 증명은 공개되지 않았다"고 썼다. 구현 중 확인해 보니 C++ zmij 저장소에 2026년 8월 25일 Lean 증명(`test/Zmij.lean`, 커밋 ba6e574)이 들어갔다. 대상은 binary64 정칙 경로이고 `extra_shift = 9`(7월 22일 커밋 45e20ca에서 바뀜)다. 그 전의 Python 검증 스크립트(`verify.py`, `EXTRA_SHIFT = 6`)는 11월 29일에 삭제됐다.

serde_json이 쓰는 Rust 포트 zmij 1.0.23(7월 13일 배포)은 `extra_shift = 6` 상수를 유지하고 f32, 비정규, 2의 거듭제곱 경로를 따로 가진다. 그래서 업스트림 증명은 이 바이너리의 상수를 덮지 않고, floatproof 인증서가 덮는다. 명성 축은 "최초 증명"에서 "배포된 Rust 포트와 그 f32·비정규·비정칙 경로에 대한 독립 인증서"로 좁혀 기록한다.

## 다른 포맷터에서 찾은 결함

경계 코퍼스는 무작위 시험이 거의 밟지 않는 값만 모은다. 결과(`make verify-full`의 `harness-diff`):

| 포맷터 | f64 코퍼스 48,587개 | f32 코퍼스 5,837개 |
|---|---|---|
| zmij 1.0.23, ryu 1.0.23 | 전부 최단·최근접·짝수 | 전부 |
| ryu-js 1.0.4, dragonbox 0.1.12, dragonbox_ecma 0.1.12 | 전부 | (f64만 시험) |
| teju 0.1.1 | 전부 | 82개 출력 끝에 쓰레기 바이트 |
| lexical-core 1.0.6 | 30개가 최단보다 김 | 17개가 최단보다 김 |
| dtoa 1.0.11 (Grisu2) | 17,946개 최근접 아님, 4,001개 최단보다 김 | 1,342개 최근접 아님, 464개 김 |
| std `{}`, `{:e}` | 동률 51개를 올림(설계상 규칙 차이) | 동률 22개 올림 |

같은 크기의 무작위 f64 집합에서는 lexical-core가 0건이라, 코퍼스가 있어야 보이는 결함이다.

### lexical-core 1.0.6: 구간 왼쪽 끝이 정확한 짧은 수일 때 놓침

- 증상: 짝수 가수의 반올림 구간은 양 끝을 포함한다. 왼쪽 끝이 정확히 더 짧은 십진수일 때 lexical은 한 자리 긴 값을 낸다. 예: f64 `0x43d00000000001ba`를 `4.611686018427841e18`로 출력하지만 최단은 `4.61168601842784e18`(Python `repr`도 같음). f32 `0x4c000014`는 `33554512.0`, 최단은 `33554510.0`.
- 규모: f32 양의 유한값 2,139,095,040개 전수에서 **2,313,637개**(이진 지수 2~33). 왕복은 모두 된다.
- 원인(Dragonbox 이식 코드 두 곳, `lexical-write-float/src/algorithm.rs`):
  1. `DIV_BY_5_THRESHOLD = floor_log2_pow10(KAPPA + 1)`. 이 값(f64 9, f32 6)은 Dragonbox의 다른 상수다. 왼쪽 끝이 정수일 수 있는 지수의 상한은 `5^(-k)`가 유효숫자를 나눌 수 있는 범위로, f64 86, f32 39다. 그래서 그 사이 지수에서 정수 판정을 건너뛴다.
  2. f32 `compute_mul_parity`가 `r >> (32 - beta)`에 32비트 마스크를 씌우지 않아, 정수부 비트 때문에 정수 판정이 거의 항상 거짓이 된다(지수 2~6의 실패).
- 확인: 두 줄을 고친 패치([findings/lexical-write-float-1.0.6.patch](findings/lexical-write-float-1.0.6.patch))를 `[patch.crates-io]`로 넣으면 f32 전수 2,313,637 → 0, f64 코퍼스 30 → 0.
- 영향: lexical-core는 crates.io 누적 약 1억 8,700만 회 내려받았고 fast-float, lexical, arrow-cast 등 75개 crate가 의존한다(arrow-cast의 배열 실수 표시는 ryu를 쓴다).

### teju 0.1.1: 안전한 API가 초기화하지 않은 바이트를 `&str`로 반환

- 증상: `Buffer::<f32>::format`/`format_finite`가 1.0000001e14부터 9.0071987e15(2^53 근처)까지의 f32 값을 `"100000020000000."` 뒤에 쓰지 않은 바이트 하나를 붙여 반환한다. 버퍼는 `MaybeUninit`이고 반환은 `from_utf8_unchecked`라, 그 바이트가 유효한 UTF-8이 아니면 safe 코드에서 잘못된 `&str`이 생긴다(정의되지 않은 동작).
- 규모: f32 전수에서 37,398,198개. 한 실행에서는 그중 14,235,422개가 유효하지 않은 UTF-8, 23,162,776개가 파싱 불가였다. 바이트 값은 실행마다 다르다(버퍼의 이전 내용).
- f64 경로는 코퍼스와 무작위 집합에서 문제없다.

### dtoa 1.0.11

Grisu2 이식이라 최단·최근접을 보장하지 않는다. 문서도 최단을 약속하지 않으므로 결함이 아니라 성질로 기록한다. 경계 코퍼스에서 f64 36.9%가 최근접이 아니다.

### half 2.7.1

f16, bf16을 f32로 넓혀 출력한다. 왕복은 되지만 f16 비영 유한값 63,486개 중 51,340개(80.9%), bf16 65,278개 중 63,696개(97.6%)가 최단보다 길다. 예: f16 `0x0001`을 `0.000000059604645`로 출력(최단 `0.00000006`). Arrow의 Float16 배열 표시가 이 경로를 쓴다.

업스트림에 이슈를 올리는 것은 사용자 승인 뒤에 한다. 재현은 `make -C crates/floatproof findings`.

## 재현 경로

| 무엇 | 명령 | 시간(4 vCPU) |
|---|---|---|
| 빠른 게이트 | `make verify.floatproof` | 23초 |
| 전체 게이트 | `make verify-full.floatproof` | 2분 43초 |
| 외부 결함 재측정 | `make -C crates/floatproof findings` | 약 2분 |
| 인증서 재생성 | `floatproof zmij-cert gen proofs` | 1초 |
| 코퍼스 재생성 | `floatproof corpus corpus` | 28초 |

## 남은 일

- 모델(`src/zmij.rs`)과 실제 zmij 바이너리의 연결은 시험(f32 전수, f64 인증서 값 13,281개, 무작위 100만 개)으로만 한다. 기계적 연결(예: zmij 소스를 직접 컴파일해 같은 결정 함수를 뽑는 것)은 하지 않았다.
- 렌더링(자릿수 → 문자열)은 시험만 했다.
- 코퍼스를 다른 언어 포맷터(C++ fmt, Go strconv, JavaScript)에도 돌리면 도구의 쓸모가 커진다.
