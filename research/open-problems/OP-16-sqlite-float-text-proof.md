# OP-16. SQLite의 실수 <-> 문자열 변환 증명 (3.52의 정수 산술 재작성, 15/17자리 왕복 규칙)

- 크레이트: `floatproof` (새 모듈 `sqlite`) · 브랜치: `claude/floatproof-sqlite` · 공통 규칙: [`_common.md`](_common.md)

## 1. 문제와 근거

- SQLite 3.52.0(2026-03-06)은 REAL을 문자열로 바꾸는 기본 규칙을 바꿨다: 먼저 유효숫자 15자리로 반올림해 다시 읽어 보고, 원래 값과
  다르면 17자리로 다시 반올림한다. 이것이 가능해진 이유로 **binary64 -> 문자열 루틴을 부동소수 연산 대신 64비트 정수 산술로 다시
  썼다**고 적는다([sqlite.org/floatingpoint.html](https://sqlite.org/floatingpoint.html), 2026-12-09 확인). 같은 문서는 이전의 17자리
  반올림이 18번째 자리를 보고 잘못 올림할 수 있었다고 적는다.
- 문서가 약속하는 것은 "17자리 이상으로 반올림하면 같은 binary64로 돌아온다"이다. 이 약속이 실제 코드에서 성립하려면 (a) n자리 반올림이
  정확해야 하고(정수 산술의 잘린 곱이 반올림 경계 근처에서 틀리지 않아야 함), (b) 다시 읽는 `sqlite3AtoF`가 정확히 반올림해야 한다.
  둘 다 시험(SQLite의 대규모 시험 스위트)만 있고 증명은 공개된 것이 없다.
- 도구 가치: SQLite는 가장 많이 배포된 데이터베이스다. "SQLite의 REAL -> TEXT -> REAL은 모든 double에서 원래 값으로 돌아온다"는
  인증서(또는 반례)는 데이터 내보내기·복제·CSV 덤프를 쓰는 모든 사용자에게 의미가 있다.

## 2. 할 일

1. **대상 고정.** 최신 SQLite 릴리스 amalgamation(`sqlite3.c`, SHA3 체크섬 고정)에서 `sqlite3FpDecode`(또는 3.52 이후 이름), 15/17자리
   결정 로직, `sqlite3AtoF`, 그리고 printf 계열(`%!.15g` 등) 경로를 읽고 호출 관계를 적는다. 3.51과의 차이도 적는다.
2. **모델.** `crates/floatproof/src/sqlite.rs`에 정수 전사. 10의 거듭제곱 표는 소스에서 스크립트로 뽑아 해시 고정.
3. **n자리 반올림 인증서.** n = 15, 17(그리고 코드가 지원하는 다른 n)에 대해 "모든 유한 double에서 모델의 자릿수 = 정확한 최근접 n자리
   반올림"을 PROOF.md 방법(이진 지수마다 경계 근처 유효숫자만 따로)으로. 정확한 반올림 기준은 `reference.rs`의 big-integer 구현.
4. **파서.** `sqlite3AtoF`가 어떤 경로(빠른 경로 + 대체 경로)를 쓰는지 확인하고, (a) 15·17자리 출력이 만드는 입력 집합에서 정확한
   반올림인지 인증서로, (b) 일반 입력에 대해서는 floatproof 하드 코퍼스(`corpus/f64_hard.tsv.gz`)와 무작위 1억 개 대조.
5. **왕복 정리.** 3과 4를 묶어 "모든 유한 double x에 대해 SQLite의 기본 REAL -> TEXT -> REAL이 x를 돌려준다"를 인증서로 정리한다.
   15자리로 충분한 x의 비율도 함께 낸다(문서의 "often"을 수치로).
6. **실제 코드와 연결.** amalgamation을 `cc`로 빌드한 하네스(`research/floatproof/sqlite/`)에서 `SELECT CAST(x AS TEXT)`·`printf`·
   `CAST(text AS REAL)`을 인증서 경계값 전부 + 무작위 1,000만 개로 대조.
7. 반례가 나오면 정확성 결함으로 기록(입력, 기대, 실제, 원인). SQLite 포럼 보고는 사용자 승인 뒤.

## 3. 검증 게이트

- `make -C crates/floatproof verify`: 인증서 재유도(Rust·Python), 변이 5개 이상 거부, 기존 게이트 유지(합계 60초 이내).
- `verify-full`: SQLite 하네스 대조(컴파일러가 없으면 UNVERIFIED).

## 4. 완료 기준

- n자리 반올림, 파서, 왕복 각각 "인증됨/반례/닫히지 않은 범위"가 README·REPORT.md에 들어간다.
- 중단 규칙: 6시간.

## 5. 겹치지 않게

floatproof의 다른 OP(05·06·07·12·15)와 같은 크레이트. 자기 파일만 추가하고 공용 부분은 main을 자주 병합한다.
