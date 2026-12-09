# OP-18. 데이터베이스 날짜·시각 변환의 지원 범위 전체 검증 (PostgreSQL, SQLite, DuckDB, MariaDB)

- 크레이트: `fastdate` (검증 하네스는 `research/fastdate/db/`) · 브랜치: `claude/fastdate-db-dates` · 공통 규칙: [`_common.md`](_common.md)

## 1. 문제와 근거

데이터베이스는 문서에 날짜·시각 지원 범위를 적고, 내부에서 일수(율리우스일 등) <-> (연, 월, 일)을 고유한 정수 공식으로 바꾼다. 범위 끝은
시험에서 몇 점만 확인되는 경우가 많다. 범위는 대부분 수십억 일 이하라 **전수 검증이 수 분이면 끝나고**, 결과는 "문서의 범위 전체에서 맞다 +
그 범위가 정확히 최대다" 또는 최소 반례다. fastdate의 달력 산책 기준(`Era::walk`)과 증명된 커널이 그대로 오라클이 된다.

| DB | 확인할 경로 (스레드가 소스에서 정확한 이름 확인) | 문서상 범위 |
|---|---|---|
| PostgreSQL | `date2j`, `j2date`, `timestamp2tm`, `tm2timestamp`, `date` 입출력 | date: 4713 BC ~ 5874897 AD, timestamp: 4713 BC ~ 294276 AD |
| SQLite | `computeJD`, `computeYMD`, `computeHMS` (date.c, 정수 밀리초 iJD) | 0000-01-01 ~ 9999-12-31 (문서), 그 밖 동작 미정 |
| DuckDB | `Date::FromDate`, `Date::Convert`, 누적 표 기반 경로, `Timestamp` | 문서의 date/timestamp 범위 |
| MariaDB/MySQL | `calc_daynr`, `get_date_from_daynr` | 0000/1000 ~ 9999 |

## 2. 할 일

1. **고정.** 각 DB의 최신 릴리스 소스(태그·해시)에서 위 함수를 찾아 C/C++ 그대로 떼어 내 하네스에서 컴파일한다(전사하지 않고 원본 컴파일이
   원칙. 의존성이 얽히면 최소 스텁). 바이너리·확장 대신 함수 단위로 돌려야 수십억 회가 빠르다.
2. **전수.** 문서 범위의 모든 일수에 대해 정방향·역방향을 fastdate 기준과 대조하고, 범위 바로 밖에서 무엇이 나오는지(오류·틀린 값·UB) 적는다.
   시각은 하루 86,400초 x 마이크로초/밀리초 단위의 분해 함수를 전수, 일수와의 결합은 경계 날짜 표본 + 구조 논증.
3. **UB 확인.** 범위 끝에서 부호 있는 정수 오버플로가 일어나는지 `-fsanitize=undefined`로 전수 실행. 오버플로는 보안 영향이 있을 수 있으니
   이 부분 결과는 먼저 `/mnt/project-files/fastdate-private/`에 두고 공개 여부를 판단한다.
4. **실제 제품 대조.** 함수 단위 결과의 경계값과 무작위 표본을 실제 DB(가능한 것: PostgreSQL·SQLite·DuckDB는 설치 또는 pip/임베디드로)
   SQL로 다시 확인해 떼어 낸 함수가 실제 경로와 같음을 보인다.
5. **도구 반영.** fastdate에 `db` 모듈 또는 CLI(`fastdate db-check postgres|sqlite|duckdb DATE`)로 "이 날짜를 이 DB가 어떻게 저장·출력하는가"를
   제공할지 결정한다. 이식(덤프·복제) 중 날짜가 바뀌는 경우를 미리 잡는 용도. 쓸모가 약하면 연구 결과로만 둔다.

## 3. 검증 게이트

- `make -C crates/fastdate verify`: 커밋된 전수 결과 해시와 하네스의 빠른 표본 재실행(수 초). 전수 재실행은 `verify-full`.

## 4. 완료 기준

- DB별 "범위 전체 일치(최대 여부)" 또는 최소 반례 표가 `research/fastdate/db/RESULTS.md`와 fastdate FINDINGS.md에 들어간다.
- 중단 규칙: 5시간.

## 5. 겹치지 않게

OP-09(Joffe 시리즈)·OP-10(Go time)도 fastdate를 쓴다. 자기 폴더·모듈만 추가하고 공용 부분은 main을 자주 병합한다.
