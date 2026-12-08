# Track C 보고서: 검증된 결정론적 코어 (Phase 0)

작성 2026-12-08, 실측 환경은 4 vCPU Xeon 2.3GHz(AVX-512), rustc 1.97, g++ 13.3, Python 3.13, z3 5.5.0(pip).
Lean 4, Kani, CBMC는 없다(Kani 설치는 시도하지 않음). 형식 증명은 z3(Python)로, 전수 검증은 C++/Rust로 대신했다.
모든 수치는 이 디렉터리의 `*.log` 원문에서 옮겼고, `run_probes.sh` 한 번으로 전부 재현된다(외부 코드는 `/tmp/track-c`에 받으며 저장소에 넣지 않음).

## 결론 (Track C 내부 순위)

| 순위 | 후보 | 한 줄 정의 | 레드팀 4기준 | 판정 |
|---|---|---|---|---|
| 1 | **dec754** | 무의존성 순수 Rust IEEE 754-2008 decimal64/decimal128(BID) 코어. dectest 공식 스위트 100% 통과와 커널 상수 LIA 증명이 핵심 엔진 | (1) 통과 (2) 통과 (3) 통과 (4) 통과 | **4선 후보로 추천** |
| 2 | fixcr | 고정소수점 Q16.16/Q32.32 정확반올림(CR) 초월함수 + 전수/증명 인증서 | (1) 탈락 위기 (2) 조건부 (3) 약함 (4) 통과 | 보류. "인증서 검증기"로 축소해 Track D 쪽에 합칠 여지 |
| 3 | crdt-sec | 유계 전수 수렴 검사기 + 그것으로 인증한 시퀀스 CRDT 엔진 | (1) 탈락 (2) 약함 (3) 탈락 (4) 통과 | 탈락 |

핵심 실측 세 가지:
- **실제 결함**: 유일한 순수 Rust Intel BID 포팅인 `decmathlib-rs` 0.4.0은 dectest decimal128 FMA 1,371건 중 **461건(33.6%)에서 패닉**한다. 최소 재현은 `fma(9, 9, 9)`이고, `bid128_fma.rs:3408`의 번역되지 않은 C `goto`(`panic!("goto delta_ge_zero;")`)가 원인이다. 같은 실행에서 add/subtract/multiply/divide/quantize 3,257건은 모두 통과했다.
- **기존 주장 확인(결함 없음)**: `g_math` 0.7.8의 Q16.16 sin·sqrt·ln·exp는 정의역 전수(sin 2^32, sqrt·ln 2^31, exp는 포화하지 않는 전 구간)와 동점 근처 177,303건을 mpmath 300비트로 재검사한 결과 **불일치 0**이다. Q32.32 무작위 200만 건도 불일치 0이다. fixcr의 "최초" 주장은 성립하지 않는다.
- **증명 방법론**: BID 라이브러리의 핵심인 역수 곱셈 나눗셈 `(x*M)>>s == x/10^k`는 선형 정수 산술(LIA)로 u128·10^34까지 **각 0.01초 이내에 증명**된다. 같은 성질을 비트벡터로 비트 블라스팅하면 u32/10조차 60초 안에 끝나지 않는다. 일부러 상수를 1 틀리게 만든 변이는 두 방식 모두 0.1초 이내에 반례를 찾는다.

---

## 후보 1. dec754: 검증된 IEEE 754 decimal 원장 코어

### 1) 한 줄 정의와 난제-도구 결합
`#![no_std]`, `#![forbid(unsafe_code)]`, 의존성 0개인 순수 Rust decimal64/decimal128(BID 인코딩, DPD 변환 포함) 라이브러리(C ABI와 WASM 포함). 원장·결제·SQL DECIMAL·BSON Decimal128·스마트 컨트랙트처럼 비트 결정론과 정확한 반올림이 필요한 곳에 쓴다.
- 명성 축: (a) 공식 General Decimal Arithmetic dectest 스위트(dd* 14,429건, dq* 14,799건)를 결과와 플래그까지 비트 단위로 100% 통과한다. (b) 모든 커널 상수(10^k 역수, 반올림 경계)를 LIA로 기계 증명한 인증서를 둔다. (c) 기존 Rust/WASM decimal 구현의 실제 결함을 공개한다(이번에 decmathlib-rs FMA 패닉 1건 확보). 제3자는 `make verify` 1초 안에 판별할 수 있다.
- 실용 축: 위 검증 산출물이 곧 라이브러리의 품질 보증이다. 돈 계산 라이브러리는 정확성이 곧 경쟁력이다.

### 2) 레드팀 통과 근거 (기존 SOTA의 빈틈)
| 기존 구현 | 다운로드(crates.io, 2026-12-08) | 빈틈 (확인 방법) |
|---|---|---|
| `rust_decimal` 1.43 | 1.92억 | IEEE가 아님: 96비트 계수, scale ≤ 28, NaN·Inf·지수 범위·서브노멀 없음. 자체 모델 안에서는 정확하다(아래 실측 79만 건 불일치 0). 빈틈은 결함이 아니라 의미론이다 |
| `fastnum` 0.7.5 | 1,320만 | 자체 레이아웃(N비트 정수 + 64비트 scale/flag 블록)으로 IEEE 교환 포맷이 아니다. README는 dectest를 언급하지 않는다 ([README](https://docs.rs/crate/fastnum/0.7.5/source/README.md)) |
| `dec` 0.4.11 | 98만 | C 레퍼런스 libdecnumber 위의 FFI(`decnumber-sys`), 즉 C 툴체인 의존 ([docs](https://docs.rs/dec)) |
| `decmathlib-rs` 0.4.0 | 9,520 (최근 90일 16) | 유일한 순수 Rust BID 포팅. decimal128만 있고 decimal64는 없다. `unsafe` 78곳, no_std 아님, **FMA 33.6% 패닉**(아래 실측), 2025-03 이후 갱신 없음 ([docs](https://docs.rs/decmathlib-rs)) |
| `bson` 3.1.0 `Decimal128` | 3,266만 | 바이트 보관과 문자열 변환만 있고 산술은 없다(`src/decimal128.rs`의 pub fn은 `from_bytes`, `bytes`, Display, FromStr뿐) |

결론: 의존성 0, no_std, dectest 100%, decimal64와 decimal128을 모두 갖춘 순수 Rust 구현은 현재 없다.

### 3) Micro-PoC 실측
`dec754/probe_dectest.py`: libmpdec(CPython `_decimal`)로 dectest dd*/dq* 하네스를 검증하고 게이트 크기를 쟀다.
```
dd: pass=12828 fail=0 skipped=1601
dq: pass=13211 fail=0 skipped=1588
total cases=29228 in 0.19s = 150012 cases/s (libmpdec 4.0.0)
```
skipped는 `#` 16진 인코딩 케이스(DPD/BID 인코딩 테스트)와 `?` 결과이고, 본 구현 단계에서 인코딩 검사기를 따로 붙인다.

`dec754/probe_decmathlib.py` + `probe_decmathlib_eval.rs`: decmathlib-rs에 dq*의 6개 연산을 돌렸다(IEEE 표준 컨텍스트, 결과 코호트와 IEEE 5개 플래그를 비교).
```
dq cases=4628 by-op={'add': 974, 'divide': 685, 'fma': 1371, 'multiply': 471, 'quantize': 609, 'subtract': 518}
results={'ok': 4167, 'panic': 461} failing-by-op={'fma': 461} eval 44084 cases/s
thread 'main' panicked at .../decmathlib-rs-0.4.0/src/bid128_fma.rs:3408:13:
goto delta_ge_zero;
```

`dec754/probe_rust_decimal.py` + `probe_rust_decimal_emit.rs`: rust_decimal 곱셈·나눗셈·덧셈·뺄셈을 정확한 유리수 대비 반올림(half-even, 최대 scale) 정확도로 차분 검사했다.
```
# run 1: uniform random operands        -> checked=389868 mismatches={} 18.3s
# run 2: tie-forcing multiplier/divisor -> checked=399929 mismatches={} 19.7s
```

`dec754/probe_smt_recip.py`: 역수 곱셈 나눗셈 커널 증명 비용을 쟀다.
```
u32 /10^1  M: 32b s= 35 | LIA PROVED 0.01s | mutant M-1 LIA REFUTED 0.00s cex x=10
u32 /10^1              | BV  TIMEOUT 60.01s | mutant M-1 BV  REFUTED 0.05s cex x=1037865470
u64 /10^19 M: 63b s=126 | LIA PROVED 0.00s | mutant M-1 LIA REFUTED 0.00s
u128/10^34 M:128b s=240 | LIA PROVED 0.00s | mutant M-1 LIA REFUTED 0.00s
```
병목 분석:
- 게이트 전체(dectest 29k건)는 서브프로세스 파이프 기준 약 4.4만 건/s이므로 1초 미만이다.
- 비트벡터 증명은 곱셈기 등가성이라 SAT가 막힌다. 커널 명세를 LIA(상수 곱이라 선형)로 쓰고, 레지스터 폭(오버플로 부재)은 비트 길이 산술로 따로 검사하는 2단 구조가 맞다. LIA는 수학적 성질만 증명하므로 폭 검사를 빠뜨리면 안 된다.
- rust_decimal의 결함 헌팅은 소득이 없었다. 결함 헌팅 대상은 IEEE 계열 구현(decmathlib-rs, JS/WASM decimal 라이브러리 등)으로 잡는다.

### 4) 6일 자율 루프용 자동 판정 게이트 (`make verify`)
1. `dectest`: dd*·dq* 전체(인코딩 포함)에서 결과 문자열과 GDA 플래그 7종이 **100% 일치**하고 skip은 명시 목록만 허용한다. 출력은 연산별 pass/fail 표.
2. `proofs`: 모든 역수 상수 테이블 항목(10^k, k ≤ 34, u64/u128)이 LIA로 PROVED이고, 각 항목의 M−1 변이가 REFUTED여야 한다(검사기가 실제로 잡는지 확인). 폭 검사는 `M.bit_length() + w ≤ 레지스터 폭`.
3. `fuzz`: libmpdec 대비 연산별 10^6건(동점 유도 생성기 50%)에서 불일치 0.
4. `hygiene`: `cargo tree -e normal`이 0줄, `#![no_std]`, `#![forbid(unsafe_code)]`, 릴리스 바이너리에 패닉 경로 0(no-panic 링크 검사), wasm32 빌드에서 골든 해시가 일치.

### 5) 토큰을 집중 소모할 핵심 반복 루프
- 루프 A (실패 주도 구현): 하네스 실행, 실패를 (연산 × 반올림 모드 × 조건 플래그)로 군집화, 가장 큰 군집 1개 수정, 재실행. 게이트 1의 pass 수가 단조 증가해야 커밋한다. FMA, 서브노멀 경계 반올림, quantize, DPD 인코딩이 토큰을 가장 많이 쓸 지점이다.
- 루프 B (결함 헌팅): 같은 하네스를 다른 구현(decmathlib-rs 다른 연산, Rust/WASM/JS decimal128 라이브러리)에 돌려 불일치를 최소 재현 케이스로 줄인다. 재현이 확정된 것만 `FINDINGS.md`에 쌓는다.
- 루프 C (증명 확장): 새 커널 상수나 반올림 보조정리가 생길 때마다 LIA 증명과 변이 반증을 추가하고, 시간 초과가 나면 명세를 선형 형태로 재작성한다.

### 레드팀 4기준 자체 평가
- (1) 이미 한계까지 풀렸나: 아니다. 위 표처럼 무의존성·dectest 100%·64/128 동시 지원 구현이 없다. **통과**.
- (2) 6일 탐색 공간: 유한하다. 29k건 오라클과 libmpdec 무한 오라클이 있어 자율 루프의 피드백이 즉각적이다. 계수가 decimal64는 u64, decimal128은 u128이라 구현 규모도 예측 가능하다. **통과**.
- (3) 난제 결과가 경쟁력으로 직결되나: 정확성 인증(공식 스위트 100%와 증명)이 곧 돈 계산 라이브러리의 구매 이유다. **통과**. 단 명성 축의 무게는 중간이다. "미해결 수학"이 아니라 "공식 적합성 + 실제 결함 규명" 유형이다.
- (4) 5년 이상 수요: IEEE 754-2008/2019 decimal은 안정 표준이다. BSON Decimal128, 금융 원장, SQL DECIMAL 엔진, 부동소수점이 금지된 실행 환경([CosmWasm](https://book.cosmwasm.com/basics/fp-types.html))이 수요층이다. **통과**.

---

## 후보 2. fixcr: 인증된 정확반올림 고정소수점 초월함수

### 1) 한 줄 정의와 난제-도구 결합
Q16.16은 2^32 전수, Q32.32는 증명된 오차 한계와 어려운 반올림 사례(hard-to-round) 표로 정확반올림을 인증한 no_std 고정소수점 sin·cos·atan2·exp·ln·sqrt 커널이다. 부동소수점 금지 환경, 락스텝 게임 물리, 임베디드 DSP용이다.
- 명성 축 후보: 고정소수점 포맷의 hard-to-round 최악 사례 표(Lefèvre/SLZ 방식 탐색)와 기존 라이브러리 결함 측정.

### 2) 레드팀: 기존 SOTA와 빈틈
- `g_math` 0.7.x(2026-12-07 최신 0.7.8, 2,442 다운로드, 활발히 개발 중)는 Q16.16부터 Q256.256까지 17개 초월함수를 "전 정의역 정확반올림"으로 주장하고 런타임 의존성이 0이다([docs.rs](https://docs.rs/crate/g_math/0.7.0)). 다만 CONTRACT.md에 따르면 빠른 단계의 오차 한계는 "측정(calibrated), 증명 아님"이다. **아래 전수 실측으로 Q16.16 주장은 사실로 확인됐다.**
- `fixed_analytics`(최신 5.0.0)는 MPFR 대비 상대오차 통계만 내고 CR을 주장하지 않는다([README](https://docs.rs/crate/fixed_analytics/2.0.0/source/README.md)). `alice-det-math`는 f32/f64 결정론 수학이고 ≤ 1~2 ulp다([docs](https://docs.rs/alice-det-math)).
- C 진영 표준인 libfixmath는 아래 실측대로 오차가 크다(CR을 주장하지 않으므로 결함이 아니라 품질 수치다).
- 남은 빈틈은 64비트 이상 포맷의 **증명된** 정확반올림 인증서 하나뿐이고, 이것은 도구가 아니라 검증기 성격이다.

### 3) Micro-PoC 실측
`fixcr/probe_libfixmath.cpp`: libfixmath(커밋 e2d126ab, 기본 설정, `FIXMATH_NO_CACHE`) 정의역 전수를 long double 기준과 비교했다.
```
sqrt  in-range=2147483648 CR=99.9934% 1ulp=141794 >1ulp=0 max=1 ulp
exp   in-range=1467824 CR=55.6367% >1ulp=550272 max=49920 ulp @x=10.366653
log   in-range=2147483647 CR=70.8672% >1ulp=7061340 max=483 ulp @x=0.000015   234.6s 9 Mevals/s
sin   in-range=4294967296 CR=0.0748% >1ulp=4285916781 max=4845 ulp @x=-32763.603973  198.7s 22 Mevals/s
sin |x|<=pi: inputs=411775 CR=46.419% >1ulp=84210 max=508 ulp @x=3.141174
```

`fixcr/probe_gmath.rs` + `probe_gmath64_check.py`: g_math Q16.16 전수(atan은 1/16 간격)를 f64 기준과 비교하고, 동점 ±1e-5 ulp 안의 입력은 mpmath 300비트로 재검사했다.
```
sqrt checked=2147440694 mismatches=0 near-tie-skipped=42954 19.70s 108.999 Mevals/s
exp  checked=1466337    mismatches=0 near-tie-skipped=22    0.60s
ln   checked=2147440694 mismatches=0 near-tie-skipped=42953 233.76s 9.187 Mevals/s
sin  checked=4294882032 mismatches=0 near-tie-skipped=85264 107.01s 40.134 Mevals/s
atan checked=268429346  mismatches=0 near-tie-skipped=6110  27.57s
near-tie re-check (mpmath 300-bit): checked={'sqrt': 42954, 'exp': 22, 'ln': 42953, 'sin': 85264, 'atan': 6110} mismatches={}
```
`fixcr/probe_gmath64_emit.rs`: g_math Q32.32 무작위 200만 건(크기 로그 균등)을 mpmath로 검사했다.
```
checked={'sin': 500000, 'exp': 500000, 'ln': 500000, 'atan': 500000} mismatches={}
g_math Q32.32: 2000000 calls in 0.988s = 2023664 calls/s
```
병목 분석:
- Q16.16 5개 함수 인증(atan은 1/16 간격)은 4 vCPU에서 약 6.5분이다. atan까지 전수로 돌리면 약 7분이 더 든다. "제3자 수 초 판별" 기준을 맞추려면 구간별 구간산술 인증서가 필요하다.
- Q32.32는 2^64라 전수가 불가능하다. 무작위 표본은 hard case를 거의 맞히지 못한다(위 200만 건이 그 한계를 보여 준다). 진짜 성과를 내려면 격자 기반 최악 사례 탐색이 필요한데, 이것은 연구 수준이다.

### 4) 판정 게이트 초안
Q16.16은 6개 함수 전수 불일치 0과 동점 근처 mpmath 재검사 불일치 0. Q32.32는 함수별 hard case 표(거리 하한 증명 포함)와 표의 모든 입력에서 CR이 성립해야 한다. 여기에 의존성 0, no_std, wasm 골든 해시를 더한다.

### 5) 핵심 반복 루프
구간 분할, 다항식 적합(정수 계수), 구간별 오차 한계 증명(LIA/구간산술), 실패 구간 재분할을 반복한다. Q32.32에서는 SLZ 탐색 파라미터를 조정한다.

### 레드팀 4기준 자체 평가
- (1) **탈락 위기**: g_math가 무의존성 CR 고정소수점을 이미 제공하고, 실측으로도 Q16.16에서 틀린 곳이 없었다.
- (2) **조건부**: Q16.16은 이번 PoC 안에서 이미 끝났고, Q32.32 최악 사례 탐색은 6일 안에 결실이 불확실하다.
- (3) **약함**: 인증서는 g_math를 이기는 이유가 되지 못한다. 오히려 g_math 같은 남의 라이브러리를 검증해 주는 도구가 된다.
- (4) **통과**: 부동소수점 금지 환경과 락스텝 게임 수요는 실재한다([CosmWasm](https://book.cosmwasm.com/basics/fp-types.html), [Polkadot 포럼](https://forum.polkadot.network/t/we-should-ban-floating-point-operations-from-parachain-runtimes-or-not/3586)).

결정론적 물리 엔진 자체는 별도 후보로 올리지 않았다. Box2D v3가 부동소수점으로 크로스플랫폼 결정론을 확보했고([box2d.org](https://box2d.org/posts/2024/08/determinism/)), Rapier도 `enhanced-determinism`을 제공해([rapier.rs](https://rapier.rs/docs/user_guides/rust/determinism/)) 기준 (1)에서 탈락한다. 물리에 필요한 것은 fixcr 수준의 수학 커널이다.

---

## 후보 3. crdt-sec: 유계 전수 수렴 검사기 + 시퀀스 CRDT

### 1) 한 줄 정의
R개 레플리카가 K개씩 동시 삽입하는 모든 선택과 모든 전달 순서(출처별 FIFO)를 전수 열거해 수렴을 검사하는 검사기, 그리고 그것으로 인증한 compact RGA/Fugue 엔진이다.

### 2) 레드팀: 기존 SOTA
- 엔진: Yrs 548만, Loro 149만, Automerge 98만 다운로드(crates.io, 2026-12-08)에 diamond-types까지 있다.
- 증명: RGA·OR-Set·카운터의 강한 최종 일관성은 Isabelle로 기계 증명됐다([Gomes et al., OOPSLA 2017](https://arxiv.org/abs/1707.01747)). 매개변수화 자동 검증도 있다([Nagar & Jagannathan, CAV 2019](https://arxiv.org/abs/1905.05684)).

### 3) Micro-PoC 실측 (`crdt/probe_rga_explorer.py`, Python)
```
RGA R=3 K=2: 155520 executions, counterexample=False, 1.09s, 142431 exec/s
mutant (tiebreak w/o replica id): counterexample after 3 executions, 0.1 ms
RGA R=2 K=3: 72000 executions, counterexample=False, 0.45s, 160357 exec/s
mutant (tiebreak w/o replica id): counterexample after 4 executions, 0.2 ms
```
병목: 상태 폭발이다. R=3, K=3이면 레플리카당 지역 이력 60개, 즉 60^3 × 1,680 순서 = 약 3.6억 실행(계산값)이고, Python 속도로 약 42분 걸린다. Rust로 옮기면 수십 배 빨라질 것으로 보지만 측정하지 않은 추정이다. 변이(동점 깨기 누락) 같은 얕은 버그는 즉시 잡지만, 깊은 버그는 R·K가 6을 넘으면 비용이 급증한다.

### 레드팀 4기준 자체 평가
- (1) **탈락**: 엔진과 증명이 모두 포화 상태다.
- (2) **약함**: 유계 탐색은 R·K ≈ 6 근처에서 막힌다.
- (3) **탈락**: 사용자는 수렴 증명이 아니라 성능, 생태계, 풍부한 타입으로 Yrs나 Loro를 고른다.
- (4) **통과**: 로컬 퍼스트 수요는 실재하지만 이미 충족되고 있다.

---

## 재현
```
bash research/track-c/run_probes.sh     # 약 25분, 4 vCPU. W=/tmp/track-c 에 외부 코드와 데이터를 받는다
```
고정 버전: libfixmath e2d126ab, g_math =0.7.8, rust_decimal =1.43.0, decmathlib-rs =0.4.0, z3-solver 5.5.0.0, dectest.zip(speleotrove.com).
프로브 원본은 모두 50줄 이하다(`*/probe_*`).
