# OP-15. Rust `compiler_builtins`의 정수 <-> 실수 변환 전 범위 증명 (u128 as f64 등, .NET Int128 공유)

- 크레이트: `floatproof` (새 모듈 `conv`) · 브랜치: `claude/floatproof-intconv` · 공통 규칙: [`_common.md`](_common.md)

## 1. 문제와 근거

- 하드웨어 명령이 없는 변환(128비트 정수 <-> f32/f64 전부, 32비트 타깃의 64비트 정수 <-> 실수 등)은 Rust에서
  `compiler_builtins`의 `__floatuntidf`, `__floattisf`, `__fixunsdfti` 같은 함수가 한다. 2022년 Mara Bos가 이 변환을 분기 없는
  비트 연산으로 다시 썼고(["Converting Integers to Floats Using Hyperfocus"](https://blog.m-ou.se/floats/)), 그 코드가
  `rust-lang/compiler-builtins`에 병합됐으며 **.NET 런타임의 `Int128`/`UInt128` 변환에도 들어갔다**(글의 2022-05-31 갱신).
- 글이 보여 주는 검증은 손으로 고른 `assert_eq!` 몇 개이고("나머지 340282366920938463463374607431768211452개 정수의 시험은
  독자에게 맡긴다"), compiler-builtins의 시험(`builtins-test/tests/conv.rs`)은 경계값과 무작위 표본이다(2026-12-09 확인).
  128비트 입력 전체에 대한 증명은 공개된 것을 찾지 못했다.
- 도구 가치: 모든 Rust 프로그램의 `as` 변환 중 소프트웨어 경로 전부와 .NET의 같은 코드에 대한 인증서. floatproof가 "출력 문자열"
  밖의 실수 기반 연산으로 넓어진다.

## 2. 할 일

1. **대상 고정.** 최신 compiler-builtins 릴리스(crates.io tarball SHA-256)의 `src/float/conv.rs`에서 정수 -> 실수(u32/u64/u128,
   i32/i64/i128 -> f32/f64, 있으면 f16/f128)와 실수 -> 정수(포화·NaN 규칙 포함) 함수를 목록으로 만든다. .NET 런타임의 대응
   C# 코드(UInt128/Int128 변환)를 찾아 같은 알고리즘인지 적는다.
2. **명세.** 정수 -> 실수: 최근접 짝수 반올림(IEEE 754 기본), 실수 -> 정수: 0 방향 절삭 + Rust의 포화 규칙(NaN -> 0, 범위 밖 -> 최솟값/최댓값).
   `floatproof::reference` 스타일의 big-integer 정의 구현을 둔다.
3. **증명 방법 (둘 중 닫히는 쪽, 가능하면 둘 다).**
   - **비트벡터 SMT**: z3(pip)로 "함수(x) == 명세(x)"를 128비트 x 전체에 대해. 곱셈이 없고 시프트·clz·덧셈뿐이라 풀릴 가능성이
     높다. 각 함수의 SMT 질의와 결과(unsat = 반례 없음)를 `proofs/conv/*.smt2`로 커밋하고, 질의 생성 스크립트가 모델 코드에서
     기계적으로 만든다.
   - **경우 분할 인증서**: 선행 0 개수(0..127)마다 결과는 (상위 유효 비트, 반올림 비트, 끈적 비트)만의 함수다. 클래스별로 그
     세 값의 조합을 전수하고, 클래스 안에서 결과가 그 조합에만 의존함을 보인다. Rust·Python 두 검사기.
   - 32비트 이하 입력의 변환은 전수(2^32)로 확정한다.
4. **실제 코드와 연결.** 모델은 고정 소스의 전사본이다. 고정 tarball을 별도 하네스(`research/floatproof/intconv/`, 크레이트
   의존성 0 유지)에서 컴파일해 인증서 경계값 전부 + 무작위 1억 개를 모델과 대조하고, x86-64 하드웨어 변환(`cvtsi2sd` 등, 64비트
   이하)과도 대조한다.
5. **변이 시험**: 반올림 비트·끈적 비트 처리, 포화 경계를 하나씩 바꾼 변이 5개 이상이 각각 반례로 거부돼야 한다.
6. 반례가 나오면 정확성 결함으로 기록(최소 입력, 기대값, 실제값). 업스트림 보고는 사용자 승인 뒤.
7. **(선택) f128 산술.** compiler-builtins의 f128 덧셈·곱셈(`__addtf3`, `__multf3`)은 다음 단계 후보로 범위와 방법만 적는다.

## 3. 검증 게이트

- `make -C crates/floatproof verify`: 경우 분할 인증서 재유도(Rust·Python), 32비트 전수의 결과 해시, 변이 거부. z3 질의 재실행은
  z3가 있으면 `verify-full`에서(없으면 UNVERIFIED).

## 4. 완료 기준

- 함수별 "증명됨/반례" 표가 floatproof README와 REPORT.md에 들어간다.
- 중단 규칙: 6시간. 닫히지 않은 함수는 남은 클래스와 시간 추정을 남긴다.
