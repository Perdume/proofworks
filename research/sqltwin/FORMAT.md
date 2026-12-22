# 시험 문제 파일 형식 (v1)

원래 SQL 하나와 다른 DB로 옮긴 SQL 여러 개, 그리고 **실제 DB가 낸 답**을 적는 글자 파일이다.
읽고 쓰는 코드는 `tools/casefile.py`(표준 라이브러리만), 실제 DB에서 돌리는 코드는 `tools/check.py`다.

```
%% sqltwin-cases 1

%% case nick-label
%% title 이름 뒤에 별명을 괄호로 붙이기
%% schema hr
%% order list
%% from oracle
SELECT empno, ename || '(' || nick || ')' AS label FROM emp ORDER BY empno
%% to pg same
SELECT empno, concat(ename, '(', nick, ')') AS label FROM emp ORDER BY empno
%% to pg differs null-concat
SELECT empno, ename || '(' || nick || ')' AS label FROM emp ORDER BY empno
%% note 별명이 NULL이면 오라클은 '이영희()', PostgreSQL은 NULL이다
%% how rows
%% witness
INSERT INTO emp (empno, ename, nick) VALUES (1001, '이영희', NULL);
```

## 줄

- UTF-8, 줄 끝은 LF. 첫 줄은 `%% sqltwin-cases 1`.
- `%%`로 시작하는 줄은 지시 줄, 나머지 줄은 바로 앞 지시 줄의 본문이다. 본문을 갖는 지시는 `from`, `to`, `witness`뿐이다.
- `%%#`로 시작하는 줄은 설명이고 뜻이 없다. 다음 문제에 딸린다.
- 줄의 순서와 빈 줄은 `casefile.py format`이 정한 꼴 하나뿐이다(`check`가 검사한다).

## 문제

| 지시 | 뜻 |
|---|---|
| `case <id>` | 문제 시작. id는 모음 전체에서 하나뿐이다 |
| `title <글>` | 무엇을 하는 SQL인지 한 줄 |
| `schema <이름>` | 표 정의 `schemas/<이름>.<방언>.sql`. 표가 없으면 `none` |
| `tags <낱말…>` | 찾기용 낱말(쓰인 문법: `connect-by`, `rownum`, `merge` …) |
| `origin <출처>` | 남의 SQL이면 저장소·판·파일·문장 이름과 라이선스. 없으면 직접 쓴 것 |
| `order bag\|list` | 행의 순서도 결과인가. `list`는 맨 바깥에 ORDER BY가 있을 때이고, 없으면 `bag`(기본값) |
| `after <표…>` | DML이면 결과 행 대신 실행 뒤 이 표들의 내용을 견준다 |
| `param <이름> <값> \| <값> …` | SQL 안의 `:이름`에 넣어 볼 값. **글자 치환이 아니라 형이 있는 값**이다(아래) |
| `now <시각>` | SYSDATE·now()가 내는 시각. `2026-12-22 10:00:00.654321 +09:00` |
| `session <방언> <이름>=<값>` | 문장 앞에 바꾸는 세션 설정(`oracle NLS_LANGUAGE=KOREAN`, `pg stringtype=unspecified`) |
| `note <글>` | 설명. `to` 아래에 있으면 그 전환본의 설명이다 |
| `from <방언>` + 본문 | 원래 SQL. 한 문장, 끝에 세미콜론 없음 |
| `to <방언> <판정> <이유…>` + 본문 | 전환본. 여럿일 수 있고, 가리킬 때는 순서로 `to/1`, `to/2`라고 한다 |

방언은 `oracle`, `pg`, `mysql`, `mariadb`.

`to` 아래에 올 수 있는 줄:

| 지시 | 뜻 |
|---|---|
| `by <누구>` | 그 전환본을 만든 도구나 프로젝트(`sqlglot 27.0`, `egovframe 5.1.0`). 없으면 직접 쓴 것 |
| `schema <이름>` | 전환본 쪽만 다른 표 정의를 쓴다(`hr-date`: DATE를 date로 옮긴 경우) |
| `session`, `note` | 위와 같다 |
| `how rows\|order\|empty\|type\|error` | 어떻게 다른가. 행이 다름, 순서만 다름, NULL과 `''`만 다름, 형만 다름(글자 `'5'`와 수 `5`), 오류 |
| `witness` + 본문 | 갈리는 가장 작은 데이터. `INSERT INTO 표 (열) VALUES (리터럴);`만 쓴다. 다른 표는 비어 있다 |
| `bind <이름> <값>` | 그때 매개변수 값 |

## 판정

- `same`: 원래 SQL이 답을 내는 어떤 데이터에서도 같다. 실제 DB 두 곳에서 무작위 데이터로 다른 결과가 하나도 없었다는 뜻이고 증명은 아니다.
- `differs`: 오류 없이 **조용히** 다른 결과를 내는 데이터가 있다. `witness`가 그 데이터다.
- `fails`: 다른 답을 내지는 않지만 어떤 데이터에서만 오류가 난다. `witness`가 그 데이터다.
- `rejected`: 데이터와 상관없이 그 DB가 문장을 거절한다.

`differs`이면서 오류도 나는 전환본은 `differs`로 적는다.

## 이유

| 이름 | 갈리는 까닭 |
|---|---|
| `null-empty` | 오라클에서 `''`는 NULL이다 |
| `null-concat` | NULL을 `\|\|`로 붙이면 PostgreSQL은 전체가 NULL이다 |
| `null-logic` | NOT IN, DECODE, GREATEST, `<>`처럼 NULL을 따지는 규칙 |
| `order-null` | 정렬에서 NULL이 앞인지 뒤인지 |
| `date-time` | DATE에 든 시각, 날짜 계산의 단위와 형 |
| `date-month` | 월말을 넘는 계산(ADD_MONTHS, MONTHS_BETWEEN) |
| `date-format` | TO_CHAR·TO_DATE의 날짜 형식 문자열 |
| `int-division` | 정수끼리 나누면 소수점 아래를 버린다 |
| `rounding` | 반올림 규칙, 자릿수, 부동소수점 |
| `div-zero` | 0으로 나누기, MOD(x, 0) |
| `number-format` | TO_CHAR·TO_NUMBER의 수 형식 문자열 |
| `char-pad` | CHAR의 뒤 공백, 공백이 든 비교 |
| `text-width` | 한글의 폭과 바이트(LPAD, LENGTHB, SUBSTRB) |
| `substr` | SUBSTR·INSTR의 0과 음수 위치 |
| `regexp` | 정규식 함수의 기본 동작 |
| `collation` | 글자의 정렬 순서와 대소문자 |
| `rownum` | ROWNUM과 정렬·개수 제한의 순서 |
| `ties` | 동점인 행을 고르는 규칙 |
| `outer-join` | 외부 조인에서 조건이 놓인 자리 |
| `dup-rows` | 중복 행이 늘거나 준다(IN과 JOIN, UNION과 UNION ALL) |
| `hierarchy` | CONNECT BY와 재귀 WITH |
| `aggregate` | 집계 함수의 NULL과 빈 집합 |
| `group-total` | ROLLUP·CUBE의 소계 행 |
| `window` | 창 함수의 범위와 기본값 |
| `set-order` | 집합 연산의 차례 |
| `dml` | UPDATE·MERGE에서 맞는 행이 없거나 여럿일 때 |
| `implicit-cast` | 암시적 형 변환 |
| `type` | 결과의 형(수와 간격, 수와 글자) |
| `session` | NLS·시간대 같은 세션 설정 |
| `syntax` | 그 DB에 없는 문법이나 함수(`rejected`) |
| `logic` | 옮기는 사람이 조건이나 열을 바꿔 적음 |

다른 방언에만 있는 이유는 그 모음의 README에 더 적는다.

## 같음의 기준

`crates/sqltwin/DESIGN.md`의 '다름의 기준'과 같다. 코드는 `tools/compare.py`.

1. 원래 SQL이 오류를 내는 데이터, 행을 넣은 순서만 바꿔도 원래 결과가 달라지는 데이터(ORDER BY 동점, 순서 없는 ROWNUM)는 쓰지 않는다.
2. 행은 중복까지 세어 견주고, `order list`면 순서도 견준다.
3. 수는 유효 숫자 15자리까지 견준다(`1/3`의 자릿수는 두 DB가 다르다). `1.5`와 `1.50`은 같다.
4. 열 이름은 견주지 않는다. DATE와 timestamp는 시각까지 같으면 같다.

## 데이터

- `schemas/<이름>.<방언>.sql` 표 정의, `<이름>.data.sql` 본보기 행(모든 방언이 같이 쓰는 INSERT 문), `<이름>.pool` 무작위 데이터에 넣을 값.
- 리터럴은 수, `'글자'`, `DATE '…'`, `TIMESTAMP '…'`, `NULL`뿐이다. 그래서 어느 DB에서나 그대로 실행된다.
- 원래가 오라클이면 데이터에 `''`를 쓰지 않는다(오라클 표에는 있을 수 없다). 빈 글자는 매개변수 값으로만 넣는다.
- 매개변수는 응용 프로그램이 JDBC로 넣는 것과 같게 형이 있다. 글자는 오라클에서 VARCHAR2, PostgreSQL에서 varchar다. 리터럴 `'A1'`은 오라클에서 CHAR라 CHAR 열과 견줄 때 결과가 다를 수 있다. 정수는 integer(넘치면 bigint), 소수는 numeric, 날짜는 timestamp다. NULL은 글자형 NULL이다.

## 결과 파일

`check.py record`가 `<문제 파일>.results`에 적는다. 실제 DB가 낸 값 그대로다.

```
%% sqltwin-results 1
%% db oracle Oracle AI Database 26ai Free 23.26.4.0.0
%% db pg PostgreSQL 17.12
%% result nick-label base from
%% cols EMPNO:number LABEL:varchar2
1001	이영희()
%% result nick-label witness/2 to/2
%% cols empno:int2 label:text
1001	\N
```

- `result <문제> <데이터> <문장>`: 데이터는 `base`(`<이름>.data.sql`) 또는 `witness/<n>`(n번째 전환본의 갈리는 데이터), 문장은 `from` 또는 `to/<n>`. 매개변수가 있으면 `bind` 줄이 뒤따른다.
- `cols 이름:형 …` 다음 줄부터 한 줄이 한 행이고 칸은 탭으로 나눈다. NULL은 `\N`, 빈 글자는 빈 칸이다. 글자 안의 `\`, 탭, 줄바꿈은 `\\`, `\t`, `\n`, `\r`.
- 수는 DB가 준 자릿수 그대로(`1.50`), 날짜와 시각은 `YYYY-MM-DD HH:MI:SS[.ffffff]`, 간격은 `<달>m <날>d <초>s`, 참거짓은 `true`/`false`, 바이트는 16진수.
- `after`가 있는 문제는 표 내용이 결과다. 열 이름은 `표.열`, 행의 첫 칸은 표 이름이다.
- 오류면 `cols` 대신 `error ORA-01476 메시지`.

PostgreSQL 데이터베이스는 정렬이 `C`(오라클의 BINARY와 같은 순서), 시간대는 Asia/Seoul이다. 오라클 세션은 AMERICAN_AMERICA, `+09:00`이다. 다른 설정이 필요한 문제는 `session`이나 다른 표 정의로 적는다.
