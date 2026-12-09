# OP-10. Go `time` 패키지의 날짜 변환 전 범위 증명 (±2,922억 년)

- 크레이트: `fastdate` · 브랜치: `claude/fastdate-go-time` · 공통 규칙: [`_common.md`](_common.md)
- 같은 방법의 선례: `crates/fastdate/PROOF.md`(Joffe 64비트 알고리즘, 1.38e15일을 2,002,962건으로 축약해 증명)

## 1. 문제와 근거

- Go 1.23(2024-07-31, Russ Cox, CL 586257 "time: optimize time <-> date conversions")은 날짜 <-> 일수 변환을
  Neri-Schneider의 유클리드 아핀 함수 방법으로 다시 썼다. 내부 일수·초는 `uint64`(`absDays`, `absSeconds`)이고
  `absoluteYears = 292277022400`으로 지원 범위는 약 ±292,277,022,399년이다. 커밋은 범위를 줄이지 않았다고(제안 #63844의
  ±32767년 제한을 거부) 적는다.
- 시험(`src/time/abs_test.go`)은 내부 기원에서 시작하는 연속 **100만 일**(약 2,700년)만 전수로 보고, 역방향은 1~9999년만
  본다(2026-12-09 확인). 나머지 약 1e14일은 시험되지 않는다. Neri-Schneider 논문의 증명은 논문의 상수·정의역에 대한
  것이고, Go의 이동(`absoluteYears`, 3월 기준 연도 등)과 `uint64` 래핑을 포함한 구현 전체에 대한 증명은 아니다.
- 도구 가치: 모든 Go 프로그램의 `time.Date`, `t.Date()`, `t.YearDay()`, `t.Weekday()`가 이 코드를 지난다. 지원 범위 전체에서
  맞다는 인증서(또는 틀리는 정확한 범위)는 Go 사용자 전체에 의미가 있다.

## 2. 할 일

1. **대상 고정.** Go 1.24.7(`scripts/oracle-pins.env`)과 최신 릴리스의 `src/time/time.go`에서 `absDays.split`, `absDays.date`,
   `absSplit`/`yearYday`, `dateToAbsDays`, `absSeconds.days`, `Weekday` 경로를 확인하고 버전 간 차이를 적는다.
2. **모델.** `crates/fastdate/src/gotime.rs`에 정수 전사(곱셈-상위, 시프트, 상수). 상수는 Go 소스에서 스크립트로 뽑아 해시로 고정.
3. **증명.** PROOF.md 방법: 400년 주기(146,097일)로 나눈 좌표에서 곱셈-상위 연산의 오차가 주기마다 같은 패턴인지(불변식)와,
   그것이 깨지는 경계 주기만 따로 검사. 결과는 인증서 + Rust·Python 두 검사기.
   - 정방향: 지원 범위의 모든 `absDays`에 대해 (연, 월, 일, 연중 일)이 달력 산책과 같음.
   - 역방향: 지원 범위의 모든 (연, 월, 일)에 대해 `dateToAbsDays`가 정방향의 역함수.
   - 지원 범위 밖(기원 이전 등)에서 무엇이 나오는지와 "정확히 어디서부터 틀리는가"를 함께 적는다.
4. **실제 코드와 연결.** Go로 작은 프로그램을 빌드해 인증서가 이름 붙인 모든 경계 일수와 무작위 1,000만 개를
   `time.Unix(...).UTC().Date()`/`time.Date(...).Unix()`로 돌려 모델과 대조한다(`research/fastdate/gotime/`).
5. **(선택) java.time.** `LocalDate.ofEpochDay`/`toEpochDay`(±999,999,999년, 약 7.3e11일)도 같은 방식으로. Java는 설치돼 있다.
6. 지원 범위 안에서 틀리는 날이 나오면 최소 반례와 함께 `crates/fastdate/FINDINGS.md`에 기록. Go 이슈 제출은 사용자 승인 뒤.

## 3. 검증 게이트

- `make -C crates/fastdate verify`: gotime 인증서 재유도(Rust·Python), 상수 변이 시험(상수 하나를 1 바꾸면 반례), 기존 게이트 유지.
- `verify-full`: Go 실행 대조(Go가 없으면 UNVERIFIED).

## 4. 완료 기준

- "Go 1.x의 날짜 변환은 [범위]에서 맞다(인증서)" 또는 반례가 PROOF.md·README·FINDINGS.md에 들어간다.
- 중단 규칙: 6시간.

## 5. 겹치지 않게

OP-09(Joffe 시리즈)도 fastdate를 쓴다. 각자 자기 모듈·인증서·Makefile 타깃만 추가하고 공용 부분은 main을 자주 병합한다.
