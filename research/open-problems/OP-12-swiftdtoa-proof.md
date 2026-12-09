# OP-12. Swift 표준 라이브러리 실수 출력(SwiftDtoa v2)의 Double·Float80 전 범위 증명

- 크레이트: `floatproof` · 브랜치: `claude/floatproof-swiftdtoa` · 공통 규칙: [`_common.md`](_common.md)
- 같은 방법의 선례: `crates/floatproof/PROOF.md`(zmij 1.0.23 인증서)

## 1. 문제와 근거

- Swift의 `Double.description`·`debugDescription`(그리고 `print(x)`)은 런타임의 `SwiftDtoa.cpp`가 만든다. v2(Tim Kientzle,
  [swiftlang/swift#35299](https://github.com/swiftlang/swift/pull/35299), 2021)는 binary16·32·64·float80을 지원한다.
- PR 설명의 검증: binary16·binary32는 전수, **binary64와 float80은 고정밀 기준값 파일(Errol 유래 임계값, 중점, 2의 거듭제곱,
  10의 거듭제곱 근처)과 형식마다 수십억 개 무작위 값의 교차 비교**. 형식 증명은 없다(2026-12-09 확인). v1 헤더도 Double·Float80은
  "Errol 논문 결과에 기대고 무작위 10^14개로 확인"이라고 적었다.
- 도구 가치: Swift 프로그램 전체(Apple 플랫폼 포함)의 실수 출력. 특히 **float80 인증서는 다른 어떤 최단 출력기 증명도 다루지
  않는 형식**이라 floatproof 방법의 일반성을 보여 준다(64비트 유효숫자, 지수 32,767개).

## 2. 할 일

1. **대상 고정.** swiftlang/swift의 최신 릴리스 태그에서 `stdlib/public/runtime/SwiftDtoa.cpp`(+ 헤더)를 SHA로 고정. binary64와
   float80 경로의 결정 함수(구간 계산, 곱셈 폭, 마지막 자릿수 보정)를 읽고 적는다.
2. **모델.** `crates/floatproof/src/swiftdtoa.rs`에 정수 전사. float80은 유효숫자 64비트(명시적 정수 비트)와 비정규·의사 비정규
   인코딩 처리를 원문대로.
3. **인증서.** binary64: PROOF.md 방법 그대로 `proofs/swiftdtoa_f64.cert`. float80: 이진 지수 32,767개 각각에 같은 방법을 적용
   (`proofs/swiftdtoa_f80.cert`). 필요한 곱셈 폭이 커지면 `bigint.rs`를 확장한다. `reference.rs`(정의의 big-integer 구현)를
   float80으로 일반화한다.
4. **실제 코드와 연결.** 고정한 C++ 소스를 `g++`로 직접 빌드(SwiftDtoa.cpp는 Swift 런타임 없이 C로 호출 가능한 함수
   `swift_dtoa_optimal_double` 등을 내보낸다; 빌드 방법을 확인해 적는다). x86-64 `long double`이 float80이므로 float80 경로도
   이 컨테이너에서 돌린다. 인증서 결정점 전부 + 무작위 100만 개를 모델과 대조.
5. **변이 시험** 결함 5개 이상 주입 시 거부. 결함이 나오면 정확성 결함으로 기록, Swift 이슈는 사용자 승인 뒤.

## 3. 검증 게이트

- `make -C crates/floatproof verify`: swiftdtoa 인증서 재유도(Rust·Python), 변이 거부, 기존 게이트 유지(합계 60초 이내.
  float80 재유도가 길면 `verify-full`로).
- `verify-full`: C++ 하네스 대조.

## 4. 완료 기준

- binary64 인증서, float80 인증서(또는 닫히지 않은 지수 목록), 실제 코드 대조가 README·REPORT.md에 들어간다.
- 중단 규칙: 6시간.

## 5. 겹치지 않게

OP-05(yy)·OP-06(xjb)·OP-07(Go)과 같은 크레이트. 자기 파일만 추가하고 공용 부분(`cert.rs`, `bigint.rs`, `reference.rs`의
일반화)은 main을 자주 병합해 먼저 끝낸 쪽을 따른다.
