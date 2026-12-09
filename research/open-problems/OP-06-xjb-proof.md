# OP-06. xjb 실수 출력기(ssrJSON 등) 전 범위 증명 + JSON(ECMAScript) 변형 검증

- 크레이트: `floatproof` · 브랜치: `claude/floatproof-xjb` · 공통 규칙: [`_common.md`](_common.md)
- 같은 방법의 선례: `crates/floatproof/PROOF.md`(zmij 1.0.23 인증서)

## 1. 문제와 근거

- [xjb](https://github.com/xjb714/xjb)는 Schubfach 기반에 yy·Dragonbox·Grisu 아이디어를 섞은 C++ float/double ->
  십진 문자열 변환기다(Apache-2.0, 핵심 `src/ftoa.cpp`, JSON용 `src/ftoa_json.cpp`는 RFC 8259와 ECMAScript
  `Number::toString`에 맞추는 변형). README의 "algorithm correctness proof" 절은 벤치 폴더의 `make check` 실행을
  가리키고, 상세한 증명 문서는 나중에 쓴다고 적혀 있다(2026-12-09 확인). 즉 지금 근거는 시험이다.
- 사용처로 ssrJSON(Python JSON)과 jsoniter-scala가 거론된다. 스레드 시작 시 실제로 어느 버전이 이 코드를 싣는지
  확인하고 README에 적는다(확인 못 하면 "거론됨"으로만).
- 도구 가치: SIMD·저분기 설계라 기존 증명이 그대로 옮겨지지 않는다. 인증서가 생기면 floatproof는 세 번째 실전
  출력기를 판별하고, JSON 변형은 이 저장소의 `crates/jcs`(ECMAScript 숫자 포맷을 정확 big-integer로 재현)와 대조된다.

## 2. 할 일

1. **대상 고정.** xjb 저장소 커밋 SHA 고정. `ftoa.cpp`의 double·float 경로와 `ftoa_json.cpp`를 구분한다. SIMD 경로가
   결정(자릿수 선택)에 관여하는지, 문자열 쓰기에만 쓰이는지 먼저 읽고 적는다.
2. **모델.** `crates/floatproof/src/xjb.rs`에 결정 함수의 정수 전사본. SIMD로 계산하는 값이 결정에 쓰이면 그 계산을
   스칼라로 옮기고 같음을 전수 또는 인증서 안에서 보인다.
3. **인증서.** PROOF.md 방법을 적용해 `proofs/xjb_f64.cert`·`xjb_f32.cert`(f32는 2^32 전수로 대체 가능). Rust·Python
   두 검사기 재유도.
4. **JSON 변형.** `ftoa_json.cpp`가 ECMAScript `Number::toString`과 같은 문자열을 내는지: 결정 부분은 인증서로,
   문자열 형식(지수 표기 경계 1e21·1e-7, `e+` 표기)은 클래스 전수로. 기준 구현은 `crates/jcs`의 숫자 포맷(이미
   ECMAScript 3만 건 대조)과 Node `String(x)`.
5. **실제 코드와 연결.** 고정 C++ 소스를 `g++ -O2`로 빌드하는 하네스(크레이트 밖)로 f32 전수, 인증서 결정점의 f64 전부,
   무작위 100만 개 대조. 가능하면 jsoniter-scala·ssrJSON 쪽 사본도 같은 코퍼스(`corpus/f64_hard.tsv.gz`)로 돌린다.
6. **변이 시험** 결함 5개 이상 주입 시 거부.
7. 최단·최근접이 아닌 출력이나 ECMAScript와 다른 문자열이 나오면 정확성 결함으로 기록. 업스트림 제출은 사용자 승인 뒤.

## 3. 검증 게이트

- `make -C crates/floatproof verify`: xjb 인증서 재유도, 변이 거부, 기존 게이트 유지(합계 60초 이내).
- `verify-full`: C++ 하네스와 Node 대조(도구가 없으면 UNVERIFIED).

## 4. 완료 기준

- 인증서 + 두 검사기 + 실제 코드 대조 + JSON 변형 판정이 README와 REPORT.md에 들어간다. 또는 결함 입력 목록과 원인.
- 중단 규칙: 6시간.

## 5. 겹치지 않게

OP-05(yy)·OP-07(Go)과 같은 크레이트. 자기 파일(`src/xjb.rs`, `proofs/xjb_*`, Makefile `cert-xjb`)만 추가하고 공용
부분은 main을 자주 병합한다.
