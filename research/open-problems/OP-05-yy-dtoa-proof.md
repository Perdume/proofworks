# OP-05. yyjson의 실수 출력 알고리즘(yy) 전 범위 증명

- 크레이트: `floatproof` · 브랜치: `claude/floatproof-yy` · 공통 규칙: [`_common.md`](_common.md)
- 같은 방법의 선례: `crates/floatproof/PROOF.md`(zmij 1.0.23 인증서)

## 1. 문제와 근거

- yy는 ibireme(yyjson 저자)의 Schubfach 계열 double -> 최단 십진 알고리즘이다. 이름도 논문도 없고, 알려진 형태는
  `c_numconv_benchmark`의 `vendor/yy_double/yy_double.c`다. Victor Zverovich의 글
  ["The fastest double-to-string algorithm you've never heard of"](https://vitaut.net/posts/2026/yy-dtoa/)
  (2026-08-10)는 이것을 가장 빠른 축으로 소개하고, **Żmij가 핵심을 yy 알고리즘으로 바꿨다**고 적는다.
  같은 글에서 yy의 작은 바이어스 항이 없으면 `2e2` 대신 `19e1`이 나온다는(한 자리 더 긴) 경계 사례를 든다.
- 증명이나 형식 검증은 공개된 것이 없다(위 글도 언급 없음, 2026-12-09 확인). Żmij는 floatproof 인증서(Rust판)와
  업스트림 Lean 증명(C++판 정규 binary64 경로, 2026-08)이 있지만 yy 원본에는 없다.
- 도구 가치: yyjson은 널리 쓰이는 C JSON 라이브러리다. 그 출력기가 모든 double에서 최단·왕복을 보장하는지가
  인증서 하나로 판별되고, floatproof는 "zmij와 yy 두 출력기를 인증한 검사기"가 된다.

## 2. 할 일

1. **대상 고정.** yyjson 최신 릴리스 태그와 `c_numconv_benchmark`의 `yy_double.c`(커밋 SHA 고정)를 받아, yyjson의
   JSON 쓰기 경로(`yyjson.c`의 실수 쓰기 함수)가 같은 알고리즘인지 확인한다. 다르면 두 대상을 따로 적고, 사용자가
   실제로 쓰는 yyjson 경로를 우선한다. f32 쓰기 경로가 있으면 포함한다.
2. **모델.** `crates/floatproof/src/yy.rs`에 대상 함수의 정수 전사본(곱셈 폭, 시프트, 바이어스, 불규칙 구간 처리를
   한 줄씩). 공용 코드는 `cert.rs`·`bigint.rs`를 재사용하고, zmij 전용 가정이 있으면 일반화한다.
3. **인증서.** PROOF.md 2~3절의 방법(이진 지수마다 컷·갭·창, 잔여류 묶음, 2의 거듭제곱 경로)을 yy 모델에 적용해
   `proofs/yy_f64.cert`(+ `yy_f32.cert`)를 만든다. Rust 검사기와 Python 독립 검사기(`tools/check_cert.py` 확장) 둘 다
   재유도가 바이트 단위로 같아야 한다.
4. **실제 코드와 연결.** 고정한 C 소스를 `cc`로 빌드하는 하네스(`research/floatproof/harness-c/` 같은 별도 폴더,
   크레이트 의존성 0 유지)로: f32 전수(경로가 있으면), 인증서가 이름 붙인 모든 f64, 무작위 100만 개를 모델과 대조.
5. **변이 시험.** 바이어스 항 제거 등 결함 5개 이상을 주입하면 인증서 생성이 실패해야 한다. 바이어스만 지웠을 때
   실패하는 정확한 입력을 README에 적는다(zmij의 `+6`처럼).
6. 결과가 "최단이 아님"이면: 그 입력 목록이 곧 결함 보고다. 공개 저장소에 정확성 결함으로 기록하되, yyjson 이슈 제출은
   사용자 승인 뒤.

## 3. 검증 게이트

- `make -C crates/floatproof verify`: yy 인증서 재유도(Rust·Python), 변이 거부, 기존 zmij 게이트 유지. 전체 60초 이내.
- `verify-full`: C 하네스 대조(컴파일러 없으면 UNVERIFIED).

## 4. 완료 기준

- 인증서 + 두 검사기 + 실제 코드 대조가 들어가고 README 2절이 "zmij와 yy"로 바뀐다. 또는 결함 입력 목록과 원인 분석.
- 중단 규칙: 모델 전사 후 6시간 안에 인증서 생성이 닫히지 않으면, 닫히지 않은 이진 지수 목록과 이유를 남긴다.

## 5. 겹치지 않게

OP-06(xjb)·OP-07(Go strconv)도 같은 크레이트를 쓴다. 각자 `src/<대상>.rs`, `proofs/<대상>_*.cert`, Makefile 타깃
`cert-<대상>`만 추가하고, `lib.rs`·`README.md`·`Makefile`의 공용 부분은 main을 자주 병합해 충돌을 작게 유지한다.
공용 인증서 코드의 일반화는 먼저 끝낸 스레드가 하고 나머지는 그것을 따른다.
