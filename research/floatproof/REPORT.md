# floatproof 구현 보고서

floatproof는 외부 의존성 없는 실수 출력 라이브러리이자 검사 도구다. 세 가지를 낸다.

1. f16, bf16, FP8(E4M3, E5M2)을 std와 같은 규칙으로 최단 출력하는 포맷터. 모든 비트 패턴을 정의 그대로의 큰 정수 레퍼런스와 대조해 증명했다.
2. serde_json 1.0.157이 쓰는 zmij 1.0.23의 f64/f32 출력이 모든 유한값에서 최단 왕복 + 짝수 동률임을 보이는 지수별 인증서, 그 십진수를 문자열로 바꾸는 단계의 클래스별 렌더링 인증서, 그리고 두 인증서를 실제 zmij 소스에 잇는 기계적 연결(비트에서 텍스트까지). Rust와 Python이 각자 다시 유도해 바이트 단위로 같아야 통과한다.
3. 판정 경계에 가장 가까운 값만 모은 코퍼스. 이 코퍼스로 Rust 실수 포맷터 9종을 돌려 lexical-core와 teju의 결함을 찾았다.

4. (OP-06, 2026-12-09) ssrJSON이 쓰는 C++ 출력기 xjb의 f64/f32 결정 코드에 대한 같은 방식의 인증서와, 실제 C++ 14개 빌드를 링크해 대조하는 하네스. 아래 "xjb" 절.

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

`make verify`는 37초(렌더링 인증서·실제 zmij 연결 포함, 이전 23초), `make verify-full`은 3분 26초(4 vCPU, 하네스 빌드 캐시 있음; 이전 2분 43초)다.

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

## 비트에서 텍스트까지: 렌더링 증명과 실제 zmij 연결 (OP-04)

지수별 인증서는 floatproof의 모델(`src/zmij.rs`)에 대한 것이고, 렌더링은 시험만 했었다. 이번에 두 빈틈을 닫았다. 자세한 논증은 [PROOF.md 7절, 8절](../../crates/floatproof/PROOF.md).

**렌더링 인증서** (`crates/floatproof/proofs/zmij_render.cert`, 22,905줄). zmij의 `write`는 `to_decimal` 결과를 `to_digits`로 자릿수 바이트로 바꾼 뒤, 클래스(자릿수 c, 끝자리 유무 l, 마지막 0 아닌 자리 m, 과학 지수 E)만 보고 바이트를 옮긴다. 그래서 클래스 안에서는 모든 출력 바이트가 상수이거나 자릿수 하나의 복사다(복사-또는-상수 보조정리). 클래스마다 분리 벡터(모든 자유 자리가 두 값 이상, 어느 두 자리도 늘 같지 않음) 4~5개를 돌리면 템플릿 하나가 확정되고, 그 템플릿이 클래스 전체의 출력이다.

| 항목 | f64 | f32 |
|---|---:|---:|
| 클래스(위치 표기 / 과학 표기) | 20,889 (693 / 20,196) | 2,016 (456 / 1,560) |
| 정의역 보조정리 (지수별 정수부 범위) | 2,046구간, 0 실패 | 254구간, 0 실패 |
| 서브노멀 정규화 경로 클래스 | 153 | 36 |
| `to_digits` 실행 | 하위 절반 10^8개 전부, 상위 절반 10^6..10^8 전부(하위 0, 비0), 무작위 100만 쌍 | 10^8개 전부 |

같은 파일을 세 경로가 바이트 단위로 낸다: 서술한 형식 규칙 4개를 구현한 floatproof `zmij_style`, 같은 규칙에서 템플릿을 바로 만드는 `tools/check_render.py`, 그리고 실제 zmij의 `write`. 렌더링 결함 3개(위치 표기 경계 하나 앞당김, `0.` 뒤 0 채우기 누락, 음수 지수에 `+`)를 심으면 각각 57, 252, 11,463개 클래스가 달라져 거부된다. 실제 `write`는 24바이트 버퍼의 24번째 바이트를 넘어 쓰지 않는다.

**기계적 연결** (`research/floatproof/link/`). `mkprobe.py`가 고정한 crates.io 타르볼(sha256 `29666d0a...`)의 `src/lib.rs`를 바이트 그대로 두고 `probe` 모듈만 덧붙여 컴파일한다. 자식 모듈이라 비공개 함수를 고치지 않고 부른다.

- 결정 지점: 인증서의 S줄 전부, K류마다 처음·끝·한 주기 안쪽 4개, I줄 전부, 갭×짝홀마다 갭 안쪽 가수 하나(O(log D) 탐색)를 실제 `to_decimal`과 `write`에 넣는다. f64 61,921개, f32 10,453개, 불일치 0, 누락 0. 가수가 없는 (갭, 짝홀) 쌍 206개는 D가 작은 2^-11~2^10 지수 17개에 몰려 있다.
- 상수: 지수마다 zmij의 십진 지수, 시프트(표 또는 계산), 128비트 10의 거듭제곱(표 또는 압축)이 모델과 같다.
- 토큰 대조: 실제 `to_decimal`과 보조 함수 6개의 토큰 1,185개를 `align.txt` 45항목(same 9, equiv 18, const 4, exhaust 1, shape 10, debug 2, barrier 1)이 빠짐없이 덮고, 각 항목의 모델 쪽 코드가 `src/zmij.rs`에 실제로 있다.
- 빌드 구성 6개: x86_64 SSE2(기본), SSE4.1(f32 셔플 표 경로), 이식 코드(wasm32·riscv64가 컴파일하는 코드, `--cfg miri`로 선택), 각각의 `opt-level = "s"`. 모두 위 검사 전부 통과. 실행하지 않은 것: aarch64 NEON, Apple 타깃(다른 정수 공식 2개는 단위 시험으로 전 범위 확인), 빅엔디언·32비트.
- 검사의 검사: 탐침 소스에 `FIXED_DEC_EXP` 상한 14, `biased_half`의 `+6` 제거, 서브노멀 루프 `threshold / 10`을 심으면 각각 실패한다.

## 다른 언어의 최단 출력기 (경계 코퍼스)

경계 코퍼스(f64 48,587개, f32 5,837개)를 다른 언어 출력기로 돌리고 Python Fraction으로 분류했다(`research/floatproof/oracles/langs/`, `make verify-full`의 `langs`, 표가 한 줄이라도 다르면 실패, 도구가 없으면 UNVERIFIED로 실패).

| 출력기 | 알고리즘 | f64 | f32 |
|---|---|---|---|
| Go 1.24.7 `strconv.FormatFloat` | Ryu | 48,587 전부 최단·최근접 | 5,837 전부 |
| Go 1.26.12 | Dragonbox | 전부 | 전부 |
| Go 1.27.5 | uscale | 전부 | 전부 |
| Node 22 `Number#toString` | V8 | 전부 | (f32 출력기 없음) |
| CPython 3.13 `repr` | Gay dtoa mode 0 | 전부 | (없음) |
| Java 21 `Double/Float.toString` | Schubfach | 전부 | 전부 |
| libstdc++ 13 `std::to_chars` | Ryu | 48,266 + 정확한 정수 321 | 5,517 + 정확한 정수 320 |

libstdc++의 "정확한 정수"는 C++ 표준의 최소 문자 수 규칙(`[charconv.to.chars]/2`)에 따른 것으로 결함이 아니다(`2^54 + 8`을 `1801439850948199e1` 대신 `18014398509481992`로 쓴다). 왕복 실패, 최단보다 긺, 최근접 아님은 어느 출력기에서도 0건이다. 이번 대조에서 새 결함은 없다.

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

## Go `strconv` 실수 출력·파싱 (uscale, OP-07)

Go 1.27부터 `strconv`는 Russ Cox의 "빠른 비반올림 스케일링"으로 실수를 출력·파싱한다(커밋 71300e80, 2026-05-20, 첫 릴리스 go1.27rc1, go1.27.0~1.27.5와 2026-12-08 master에서 `uscale.go`·`pow10tab.go`·`ftoa.go` 동일). 저자 증명은 알고리즘(`Scale`)에 대한 손 증명 + Ivy 계산이고, 출하된 코드의 최적화(`hi<<64 - lo` 표, `hi` 하위 비트 빠른 경로, `mid-mid2 > 1` 스티키)는 본문에서 말로 연결한다. 여기서는 출하 코드 자체를 확인했다. 자세한 내용은 [crates/floatproof/GOUSCALE.md](../../crates/floatproof/GOUSCALE.md).

- **보조정리 U**: Go의 `uscale`은 스케일된 값의 소수부 `f`가 0이거나 `2^-64 < f <= 1 - 2^-63`이면 정확한 비반올림 값을 낸다. 손 증명(단어 크기 `w` 일반)이고 `w = 2..8`에서 1억 5천만 경우를 전수로 확인한다.
- **인증서 4개**: 구간마다 `uscale` 호출의 `f`가 두 창에 드는 입력을 floor_sum으로 세고 나열해 하나씩 정확히 계산한다.

| | f64 출력 | f32 출력 | f64 파싱 | f32 파싱 |
|---|---:|---:|---:|---:|
| 구간 | 2,098 | 277 | 2,453 | 1,576 |
| 창에 든 호출 / 틀린 호출 | 0 / 0 | 0 / 0 | 932 / 0 | 111 / 0 |
| 결과 | 모든 유한값 인증 | 모든 유한값 인증 | `d < 2^64`, `p` -345..310 인증 | `d < 2^64`, `p` -70..40 인증 |

반례 0, 닫히지 않은 `p` 0. 변이 8개 모두 거부, Python 독립 재유도 바이트 일치. 실제 go1.27.5는 양의 유한 f32 전부(21억 개, 다이제스트 비교 + 되읽기), 인증서 값 4,350줄, 무작위 600만 줄에서 모델과 같다. 모델은 인증된 zmij f32 모델과도 f32 전부에서 같다. Go 결함은 찾지 못했다. 범위 밖: `fixedWidthFloat`(정밀도 지정 출력), 문자열 → `(d, p)` 읽기, 자릿수 → 문자열 렌더링(시험만).

## SQLite 실수 ↔ 문자열 (OP-16, 2026-12-09)

대상: SQLite 3.55.0(2026-12-07) 아말가메이션, ZIP SHA3-256 `d1ae05ff…b824214`, `sqlite3.c` SHA-256 `d16663a4…1df5a`. 3.52.0에서 실수 변환이 64비트 정수 산술로 다시 쓰였고 `CAST(x AS TEXT)` 기본값이 왕복하는 17자리가 됐다(3.51.3은 `%!.15g`, 더블-더블 곱). 문서(floatingpoint.html)는 "15자리로 반올림, 안 되돌아오면 17자리"라고 설명하지만 3.55.0 코드는 18자리 분해 → 17자리 반올림 → `99`/`000` 꼬리일 때만 SQLite 자신의 재파싱으로 확인해 줄이는 방식이고, 인증은 이 코드에 대해 했다. 자세한 내용은 [crates/floatproof/SQLITE.md](../../crates/floatproof/SQLITE.md).

- **보조정리 W**: `sqlite3Fp10Convert2`(96비트 거듭제곱, 32비트 중간 워드, `mid1 - mid2 > 1` 스티키)의 비반올림 값은 정확한 값에서 `(2 + |pm - P|)·2^-32`(곱의 마지막 비트 단위) 안에 있는 어떤 `t`의 비반올림 값이다. `pm - P`가 `[0, 1)`이고 정확한 값이 정수면 정확하다. 단어 크기 일반 손 증명 + (7, 4)까지 2억 8천만 경우 전수.
- **파싱**: SQLite 표에서 `|pm - P| <= 2.297`이라 오차는 `2^-39.8` ulp 미만이다. 반올림 경계에서 `2^-38` ulp보다 멀거나 경계 위(정확한 동점, `p`가 -4..23일 때만 생기고 그 표 값은 모두 정확값이나 올림값)인 모든 `d < 2^64`, 모든 `p`에서 정확히 반올림된다. 이 창 안의 입력은 인증 범위 밖이다(결과는 비공개 노트).
- **출력·왕복**: 이진 지수 구간 2,729개마다 17자리 출력이 반올림 구간 안에 `2^-38` ulp 여유를 두고 든다는 부등식을 정확한 유리수로 확인하고(최소 여유 반 ulp의 9%), 2의 거듭제곱 2,045개는 하나씩, 줄인 출력은 SQLite 자신의 확인 호출과 읽기 호출이 같거나(정수 고정 표기, 한 자리 지수 표기) 같은 값을 냄을 보였다.

| 질문 | 결과 |
|---|---|
| `CAST(CAST(x AS TEXT) AS REAL) == x` | 모든 유한 double에서 **인증** (`-0.0`만 `+0.0`으로 돌아옴) |
| `sqlite3Fp10Convert2(d, p)` 정확한 반올림 | 동점과 경계 `2^-38` ulp 밖에서 **인증** |
| 경계 창 안의 입력, n자리 `printf` 자릿수 | 인증 범위 밖 (`sqlite-cert counts`로 정확히 셈, 결과는 비공개 노트) |
| 올바르게 반올림한 15자리가 되돌아오는 양의 유한 double | 555,582,171,566,793,542개 / 9,218,868,437,227,405,311개 (6.03%) |

변이 8개 모두 거부, Python 독립 재유도 바이트 일치. 실제 SQLite 3.55.0(기본 빌드와 `SQLITE_DISABLE_INTRINSIC` 빌드)이 인증서 값 42,125줄, f64 코퍼스 97,174줄, 무작위 출력 1,000만 개(되읽기 실패 0), 무작위 십진 문자열 1억 개에서 모델과 같다. 범위 밖: `printf`의 `%f`/`%e`, `round()`.

## xjb (OP-06, 2026-12-09)

대상: [xjb](https://github.com/xjb714/xjb) 커밋 `455270ae07ebef7e260ea20bc3b626e207bc95c2`(2026-11-19)의 `src/ftoa.cpp`(일반)와 `src/ftoa_json.cpp`(JSON). 저장소 README의 "algorithm correctness proof" 절은 `bench`의 `make check` 실행을 가리키고 증명 문서는 "추후"라고 적혀 있다(2026-12-09 확인). 논문(preprints.org 202511.1698 v2)은 f32를 2^32 전수로, f64는 무작위 표본으로 확인했고, 한 단계의 증명이 "not-so-perfect"하다고 스스로 적었으며 2의 거듭제곱과 비정규수는 소스로 미뤘다.

사용처(2026-12-09 확인): ssrJSON 0.0.26(`src/xjb/xjb.cpp`, 커밋 `37f1da7`)이 이 코드를 싣는다. NaN/무한대 문자열만 바꿨고 결정 코드는 `ftoa.cpp`와 글자까지 같다. jsoniter-scala(`JsonWriter.scala`, 커밋 `dda4a67`)는 xjb를 출처로 밝히지만 상수가 다른 자체 Scala 이식(오프셋 6, 2의 거듭제곱용 `e10` 식, 짧은 십진수용 부동소수점 빠른 경로)이라 이 인증서 밖이고, Scala 도구가 없어 돌리지 않았다.

### 결과

| 무엇 | 결과 | 근거 |
|---|---|---|
| 결정 코드 인증서 | f64, f32(x86-64 자릿수 식), f32(aarch64 자릿수 식) 세 파일, 실패 0 | `floatproof xjb-cert check`(1.3초), Python 독립 검사기 `tools/check_xjb_cert.py`(2.7초)가 바이트 단위로 같음 |
| 변이 시험 | 8/8 거부 | `floatproof xjb-cert mutate` |
| SIMD의 역할 | 결정(어떤 십진수를 고르나)에는 관여하지 않음. 자릿수의 ASCII 변환과 끝 0 세기에만 쓰임 | `research/floatproof/xjb/README.md`에 줄 번호 |
| 실제 C++와 모델 | 14개 빌드 모두 인증서가 지목한 값 28,456개(부호 둘), 경계 코퍼스 54,424개, 무작위 125만 개에서 불일치 0 | `floatproof-xjb-harness cert/corpus/random` |
| f32 전수 | 13개 빌드(디버그 빌드 제외) 각각 2^32 비트 패턴 전부, 불일치 0. x86-64와 aarch64 모델의 결과 차이 0. 4 vCPU에서 655초. `verify-full`은 이 중 5개 빌드만 돈다 | `floatproof-xjb-harness f32` |
| `ftoa.cpp`의 f64 문자열 | Python `repr()`과 1,112,793개(무작위, 표기 클래스 전부, 코퍼스) 모두 같음. ssrJSON 사본도 같음 | `floatproof-xjb-harness pyrepr` |
| `ftoa_json.cpp`와 ECMAScript | 1,112,793개 중 1,051,914개 같음. 다른 것은 정수값 60,877개(`123.0` 대 `123`)와 0 두 개(`0.0`/`-0.0` 대 `0`)뿐, 그 밖의 차이 0 | `floatproof-xjb-harness ecma`, 기준은 `crates/jcs`와 Node 22 `String(x)`(둘 사이 차이 0) |

인증서 수치(PROOF.md 9절):

| | f64 | f32 x64 | f32 aarch64 |
|---|---:|---:|---:|
| 구간 | 2,047 | 255 | 255 |
| 갭 평가(× 짝홀 2) | 26,607 | 3,311 | 3,311 |
| 하나씩 확인한 경계 가수 | 5,439 | 3,317 | 3,317 |
| 잉여류 | 357류, 20,045,079,245,699,048개 | 114류, 37,333,537개 | 같음 |
| 2의 거듭제곱 | 2,046 × 파일 2 × 아키텍처 2 | 254 | 254 |
| 오차 여유(최소) | 11비트 | 4비트 | 4비트 |
| 실패 | 0 | 0 | 0 |

### 판정

- **최단·최근접·짝수 동률**: 결함 없음. 모든 유한 f64·f32에서 xjb의 결정 코드(두 파일, 두 아키텍처 경로)가 명세의 십진수를 고른다는 인증서가 있고, 실제 C++가 그 십진수를 찍는 것을 위 시험으로 연결했다.
- **`ftoa_json.cpp`의 "ECMAScript 표준 만족" 주장**: 지수 표기 경계(1e21, 1e-7)와 지수 모양(`e+21`, `e-7`)은 ECMAScript와 같지만, 1e21 미만의 정수값에 `.0`을 붙이고 0을 `0.0`/`-0.0`으로 쓴다. RFC 8259 JSON으로는 유효하지만 `Number::toString`/`JSON.stringify`와 같은 문자열은 아니다. 차이 집합은 정확히 "절댓값이 1e21 미만인 정수값과 ±0"이다(표기 클래스 전부와 무작위 100만 개에서 그 밖의 차이 0). 업스트림 제출은 사용자 승인 뒤.
- **두 아키텍처의 f32 자릿수 식**: x86-64는 `floor((5d + 2^34 - 7 + floor(d/2^32)) / 2^35)`, aarch64는 `floor((10d + 2^35 - 7 + floor(d/2^32)) / 2^36)`로 다르다. 각자 인증서가 있고, 2^32 전수에서 두 모델의 결과가 같다.
- **`ftoa_json.cpp`의 irregular 분기**: `dot_one == 2^62` 검사가 분기 뒤에 있어 분기 안에서 새로 선언한 `dot_one`이 아니라 정칙 경로의 값을 본다(`ftoa.cpp`는 분기 안에서 검사). 2의 거듭제곱 2,046개 전부에서 두 파일 모두 명세와 같으므로 지금 상수에서는 출력에 영향이 없다.

### 남은 일 (xjb)

- 렌더링(십진수 → 문자열)은 시험이다(f32 전수, f64 Python 대조). 증명하지 않았다.
- aarch64는 스칼라 경로를 x86-64에서 컴파일해 돌렸다. NEON 자릿수 변환은 aarch64 기계가 없어 돌리지 않았다.
- jsoniter-scala의 Scala 이식은 다루지 않았다.

## Rust `compiler_builtins` 정수 <-> 실수 변환 (OP-15, 2026-12-09)

대상: crates.io `compiler_builtins` 0.1.160(2026-12-09 기준 최신 릴리스, tarball sha256 `6376049c...83612895`)의
`src/float/conv.rs`. rustc 1.97.0의 `library/compiler-builtins` 사본은 `use` 줄만 다르다(`run.sh`가 확인). 하드웨어 명령이
없는 `as` 변환(x86-64에서 128비트 정수 <-> 실수 전부와 `f128` 전부, 32비트 타깃의 64비트 정수 변환)이 이 함수를 부른다.
2022년 Mara Bos가 분기 없는 비트 연산으로 다시 쓴 코드이고, 업스트림 시험(`builtins-test/tests/conv.rs`)은 경계값과
무작위 표본이다. 전 범위 증명은 공개된 것을 찾지 못했다.

명세: 정수 -> 실수는 최근접 짝수 반올림(넘치면 무한대, 0은 +0.0), 실수 -> 정수는 0 방향 절삭 + Rust `as`의 포화
(NaN -> 0, 범위 밖 -> MIN/MAX). 추가로 실행 경로의 `<<`, `>>`, `+`, `-`, 단항 `-`, `cast_from`이 넘치지 않음(디버그
빌드에서도 패닉 없음)을 함께 보였다. 방법은 [PROOF.md 11절](../../crates/floatproof/PROOF.md).

결과: **36개 함수 전부 증명됨, 반례 0.** 증명은 두 갈래다.

1. **경우 분할 인증서** (`proofs/conv/intconv.cert`, 5,589 클래스): 정수 -> 실수는 크기의 최상위 1 위치(0..B-1)와 0,
   실수 -> 정수는 부호와 지수(정수 범위 근처는 지수마다, 나머지는 정렬된 지수 블록)로 나눈다. 클래스 안에서는 모든
   시프트 양이 상수라 전사본을 BDD 비트 벡터 위에서 근사 없이 실행할 수 있고, 정의에서 따로 만든 명세 BDD와 비트마다
   노드가 같아야 한다(축약 순서 BDD는 정규형). Rust 검사기 0.2초, 독립 Python 검사기(자체 전사본·BDD·명세, 덮개는
   구간 산술로 따로 확인)가 4초에 바이트 단위로 같은 인증서를 다시 낸다.
2. **z3 비트벡터 증명** (`proofs/conv/*.smt2`): 같은 전사본을 SMT-LIB 항으로 실행해 만든 질의 36개를 SMT-LIB 부동소수점
   이론(`to_fp`/`to_fp_unsigned` RNE, `fp.to_ubv`/`fp.to_sbv` RTZ + 포화)과 대조한다. 질의마다 결과 불일치, 오버플로
   두 `check-sat`이 모두 `unsat`(z3 5.5.0, 4 vCPU 병렬 3분 39초).

| 함수 | 변환 | 클래스 | 인자 공간 | z3 (초) | 32비트 전수 | 결과 |
|---|---|---:|---|---:|---|---|
| `__floatunsisf` | u32->f32 | 33 | 2^32 | 0.9 | 2^32 전수 일치 | 증명됨 |
| `__floatunsidf` | u32->f64 | 33 | 2^32 | 1.1 | 2^32 전수 일치 | 증명됨 |
| `__floatundisf` | u64->f32 | 65 | 2^64 | 5.5 | - | 증명됨 |
| `__floatundidf` | u64->f64 | 65 | 2^64 | 6.9 | - | 증명됨 |
| `__floatuntisf` | u128->f32 | 129 | 2^128 | 38.5 | - | 증명됨 |
| `__floatuntidf` | u128->f64 | 129 | 2^128 | 57.6 | - | 증명됨 |
| `__floatunsitf` | u32->f128 | 33 | 2^32 | 1.3 | 2^32 전수 일치 | 증명됨 |
| `__floatunditf` | u64->f128 | 65 | 2^64 | 10.9 | - | 증명됨 |
| `__floatuntitf` | u128->f128 | 129 | 2^128 | 104.9 | - | 증명됨 |
| `__floatsisf` | i32->f32 | 64 | 2^32 | 1.2 | 2^32 전수 일치 | 증명됨 |
| `__floatsidf` | i32->f64 | 64 | 2^32 | 1.3 | 2^32 전수 일치 | 증명됨 |
| `__floatdisf` | i64->f32 | 128 | 2^64 | 8.6 | - | 증명됨 |
| `__floatdidf` | i64->f64 | 128 | 2^64 | 11.9 | - | 증명됨 |
| `__floattisf` | i128->f32 | 256 | 2^128 | 72.8 | - | 증명됨 |
| `__floattidf` | i128->f64 | 256 | 2^128 | 108.2 | - | 증명됨 |
| `__floatsitf` | i32->f128 | 64 | 2^32 | 1.8 | 2^32 전수 일치 | 증명됨 |
| `__floatditf` | i64->f128 | 128 | 2^64 | 14.3 | - | 증명됨 |
| `__floattitf` | i128->f128 | 256 | 2^128 | 167.5 | - | 증명됨 |
| `__fixunssfsi` | f32->u32 | 96 | 2^32 | 0.1 | 2^32 전수 일치 | 증명됨 |
| `__fixunssfdi` | f32->u64 | 158 | 2^32 | 0.3 | 2^32 전수 일치 | 증명됨 |
| `__fixunssfti` | f32->u128 | 272 | 2^32 | 0.5 | 2^32 전수 일치 | 증명됨 |
| `__fixunsdfsi` | f64->u32 | 114 | 2^64 | 0.1 | - | 증명됨 |
| `__fixunsdfdi` | f64->u64 | 176 | 2^64 | 0.9 | - | 증명됨 |
| `__fixunsdfti` | f64->u128 | 302 | 2^64 | 3.1 | - | 증명됨 |
| `__fixunstfsi` | f128->u32 | 138 | 2^128 | 0.2 | - | 증명됨 |
| `__fixunstfdi` | f128->u64 | 200 | 2^128 | 1.1 | - | 증명됨 |
| `__fixunstfti` | f128->u128 | 326 | 2^128 | 9.8 | - | 증명됨 |
| `__fixsfsi` | f32->i32 | 96 | 2^32 | 0.4 | 2^32 전수 일치 | 증명됨 |
| `__fixsfdi` | f32->i64 | 158 | 2^32 | 1.0 | 2^32 전수 일치 | 증명됨 |
| `__fixsfti` | f32->i128 | 272 | 2^32 | 1.4 | 2^32 전수 일치 | 증명됨 |
| `__fixdfsi` | f64->i32 | 114 | 2^64 | 0.4 | - | 증명됨 |
| `__fixdfdi` | f64->i64 | 176 | 2^64 | 2.6 | - | 증명됨 |
| `__fixdfti` | f64->i128 | 302 | 2^64 | 5.8 | - | 증명됨 |
| `__fixtfsi` | f128->i32 | 138 | 2^128 | 0.3 | - | 증명됨 |
| `__fixtfdi` | f128->i64 | 200 | 2^128 | 3.0 | - | 증명됨 |
| `__fixtfti` | f128->i128 | 326 | 2^128 | 26.7 | - | 증명됨 |

보강 근거:

- 변이 11개(동률 위로/아래로, 끈적 마스크 3종, 반올림 비트 위치, 지수 1 차이, 포화 경계, NaN 포화, 음수 포화 MAX,
  부호 시프트)를 인증서가 모두 거부(2초), z3도 모두 `sat`으로 거부(약 6분).
- 32비트 인자를 받는 12개 함수는 2^32 전수로 명세와 일치(불일치 0, 오버플로 0, 다이제스트 `proofs/conv/exhaustive32.txt`,
  5분 38초). 빠른 게이트는 256개마다 하나씩 다시 돈다(1초).
- 실제 코드: 고정 tarball을 컴파일한 crate, 실행 중인 툴체인(rustc 1.97.0)의 비맹글 심볼, `as` 캐스트(64비트 이하
  정수와 f32/f64는 x86-64 명령) 세 구현을 모든 클래스 경계값과 함수당 무작위 1억 개에서 명세·모델과 대조, 불일치 0
  (51초, [research/floatproof/intconv](intconv/README.md)).

.NET: 블로그 글(2022-05-31 갱신)은 .NET `Int128`/`UInt128`도 "이 변환"을 쓴다고 하지만, dotnet/runtime main(커밋
`361e9e92`, 2026-12-09)의 C#은 compiler-builtins가 아니라 `m-ou-se/floatconv`의 이식이다(`u128_to_f64_round`는 double
두 개를 더해 한 번 반올림). 그래서 위 증명은 그대로 옮겨지지 않는다. 대신 double 변환 4개(UInt128 -> double,
Int128 -> double, double -> UInt128, double -> Int128)를 C# 전사본 + SMT 부동소수점 이론으로 z3에 물어 모두 `unsat`을
받았다(2분 45초, `intconv/dotnet/`). `float`·`Half` 변환은 이 결과에 넣지 않았다.

범위 밖: ARM VFP 어셈블리 변형(`arm/*.S`), C `compiler-rt` 대체 경로, 다른 타깃의 코드 생성, `as`에서 libcall을
감싸는 LLVM 포화 코드(하네스로 시험만). `conv.rs`에는 `f16` 변환이 없다.

다음 단계 후보(브리프 7, 착수 안 함): compiler-builtins의 `f128` 덧셈·곱셈(`__addtf3`, `__multf3`, `src/float/add.rs`,
`mul.rs`). 같은 전사 + 클래스 분할이 그대로 서지는 않는다: 두 피연산자의 지수 차이(최대 32,767)마다 정렬 시프트가
달라 클래스가 지수 쌍이 되고, 곱셈은 113x113비트 곱이 BDD로 폭발한다. 덧셈은 지수 차이 0..115 + "멀다" 한 묶음으로
z3 비트벡터 질의를 나누는 방법, 곱셈은 SMT 곱셈 + 반올림 단계만 분리해 증명하는 방법이 후보다.

## Swift 표준 라이브러리 실수 출력 SwiftDtoa v2 (OP-12, 2026-12-09)

대상: `stdlib/public/runtime/SwiftDtoa.cpp`(+헤더) swift-6.2.4-RELEASE(C 파일이 들어 있는 마지막 릴리스)의
binary64·float80 경로, 그리고 Swift 6.3에서 그 파일을 대체한 Swift 이식 `FloatingPointToString.swift`
swift-6.4.3-RELEASE의 binary64 경로. 세 파일 모두 SHA-256으로 고정했고, 두 버전의 10의 거듭제곱 표 4개는 단어 단위로
같다(`swiftdtoa/extract_tables.py`). 두 버전의 binary64 결정 코드 차이는 한 곳(2의 거듭제곱에서 "자릿수 과다" 분기의
중점: C는 1/3 지점, Swift는 `d.significand == 0`을 검사해 0이 아닌 값에서는 늘 중점)이고 모델이 둘 다 따른다.

정리 A(증명): 모든 유한값에서 출력이 반올림 구간 안에 있고(짝수 가수일 때만 끝점 포함, 즉 다시 읽으면 같은 값),
구간 안의 어떤 십진수보다도 유효숫자가 많지 않다. 같은 길이 중 가장 가까운 것인지는 주장하지 않는다.
방법은 [SWIFTDTOA.md](../../crates/floatproof/SWIFTDTOA.md): 지수 필드마다 위치 `x`의 컷 20개와 오차 반경
`R = 3 * 2^-B * 10^(-p-k-1)`, 반경 안 가수 전부 열거, 큰 창은 컷 위에 정확히 놓인 잉여류, 나머지는 보조정리 S·A2와
절마다 정확히 확인하는 전제 7개.

| | binary64 | float80 |
|---|---|---|
| 닫힌 지수 필드 | 2,047 / 2,047 | 32,767 / 32,767 (닫히지 않은 지수 없음) |
| 하나씩 확인한 가수 | 컷 근처 11,238, 잉여류 1,150, 비정규 2^24 미만 16,777,215 | 컷 근처 6,100, 잉여류 1,490, 비정규 2^10 미만 1,023 |
| 간격 대표(해시) | 85,539 | 1,375,779 |
| 재유도 | Rust 2.3초, 독립 Python 1초(바이트 일치) | Rust 24초, 독립 Python 33초(바이트 일치) |
| 변이 | 6/6 거부 | |
| 실제 코드 대조 | C 6.2.4(g++)와 Swift 6.4.3 `Double.description`: 1,272,443건 | C 6.2.4: 2,417,127건 |

실제 코드 대조 입력은 인증서가 모델에 넣은 모든 값(binary64 272,934, float80 1,417,158)과 형식마다 무작위 비트 패턴
1,000,000개(시드 20261209)다. 출력 텍스트가 전부 같다(`make verify-full`의 `harness-swiftdtoa`, Swift 툴체인
`swift-6.4.3-RELEASE-ubuntu24.04.tar.gz` SHA-256 `9456e95b…a202`; `swiftc`가 없으면 Swift 부분은 UNVERIFIED로 표시).
float80 인증서는 C 파일이 대상이다.

## 재현 경로

| 무엇 | 명령 | 시간(4 vCPU) |
|---|---|---|
| 빠른 게이트 | `make verify.floatproof` | 약 60초(렌더링 인증서·실제 zmij 연결·xjb 인증서·Go uscale 인증서·변이·Python 검사 포함) |
| 전체 게이트 | `make verify-full.floatproof` | 3분 26초 + xjb 하네스 5분 6초 + Go 대조 약 5분 |
| 외부 결함 재측정 | `make -C crates/floatproof findings` | 약 2분 |
| 인증서 재생성 | `floatproof zmij-cert gen proofs` | 1초 |
| 렌더링 인증서 재생성 | `floatproof zmij-render gen proofs` | 0.1초 |
| 실제 zmij 연결 (구성 6개) | `research/floatproof/link/run.sh crates/floatproof/proofs sse2 sse41 portable opt-s sse41-opt-s portable-opt-s` | 약 30초(빌드 포함 1분 이내) |
| 다른 언어 대조 | `research/floatproof/oracles/langs/run.sh crates/floatproof/corpus` | 약 1분 |
| 코퍼스 재생성 | `floatproof corpus corpus` | 28초 |
| xjb 인증서 재생성 | `floatproof xjb-cert gen proofs` | 1.3초 |
| xjb 하네스(실제 C++) | `make -C crates/floatproof harness-xjb` | 5분 6초(f32 전수 5개 빌드 294초 포함) |
| Go uscale 인증서 재생성 | `floatproof gouscale-cert gen proofs` | 0.6초 |
| 실제 Go 대조 (go1.27.5) | `sh research/floatproof/gouscale/run_go.sh BIN proofs full` | 약 5분 |
| SQLite 인증서 재생성 | `floatproof sqlite-cert gen proofs` | 0.2초 |
| 실제 SQLite 대조 (3.55.0, 빌드 2개) | `make -C crates/floatproof harness-sqlite` | 약 50초 |
| 정수 <-> 실수 변환 인증서 재유도 | `floatproof conv-cert check proofs/conv` | 0.2초 (Python 4초) |
| 정수 <-> 실수 z3 질의 | `python3 -I crates/floatproof/tools/run_z3_conv.py crates/floatproof/proofs/conv` | 3분 39초 |
| 32비트 변환 전수 | `floatproof conv-cert exhaustive proofs/conv` | 5분 38초 |
| compiler-builtins 하네스 | `sh research/floatproof/intconv/run.sh` | 51초 + 빌드 |
| SwiftDtoa 인증서 재유도 | `floatproof swiftdtoa-cert check proofs all`, `python3 tools/check_swiftdtoa.py proofs [--f80]` | Rust binary64 2.3초, float80 24초; Python 1초, 33초 |
| SwiftDtoa 실제 코드 대조 | `make -C crates/floatproof harness-swiftdtoa` (`SWIFTC=.../swiftc`) | 약 35초 + 빌드 |

## 남은 일

- 실제 zmij와 모델의 연결은 토큰 대조 + 결정 지점 실행이다. `equiv` 18항목의 근거는 사람이 읽는 서술이고 증명기로 확인하지 않았다(PROOF.md 8.4).
- aarch64 NEON, Apple, 빅엔디언, 32비트 빌드는 실행하지 않았다. 같은 소스라는 데 기댄다(NEON용 `to_digits`와 셔플 표는 이 환경에서 돌릴 수 없다).
- 다른 언어 대조에서 결함은 나오지 않았다. C++ `{fmt}`, Rust 외 SIMD 구현(simdjson 계열) 등으로 넓힐 수 있다.
- Go의 이전 경로(go1.24 Ryū, go1.26 Dragonbox·Eisel-Lemire)와 `fixedWidthFloat`는 인증하지 않았다. Go 1.27의 최단 출력·파싱은 위 uscale 인증서로 다뤘다.
- SQLite: 반올림 경계 `2^-38` ulp 창 안의 파싱과 n자리 `printf` 자릿수는 인증하지 않았다(개수는 셀 수 있고 결과는 비공개 노트). aarch64 빌드는 실행하지 않았다(같은 `__uint128_t` 분기).
