# sqltwin 엔진 설계와 접점

두 SQL(원래 것, 바꾼 것)을 **각 DB의 규칙 그대로** 작은 표에서 실행해 결과가 갈리는 데이터를 찾고, 없으면 어디까지 확인했는지 말한다.
이 문서는 같은 크레이트를 여러 스레드가 나눠 쓰기 위한 약속이다. 이름을 바꿀 때는 여기부터 고친다.

## 흐름

```
글자 → lex → parse → ast ─┐
CREATE TABLE → schema ────┤→ bind → plan(X, Plan) → eval<Alg> → 행
                          │                          ├ Concrete: 값 하나로 실행
                          │                          └ 기호 대수: 모든 작은 표를 한 번에
```

| 파일 | 하는 일 | 상태 |
|---|---|---|
| `lex.rs`, `parse.rs`, `ast.rs` | 오라클·PostgreSQL·MySQL 문장 읽기. `SqlError.unsupported`가 참이면 "검사기가 못 다룸", 거짓이면 "그 DB가 거절함" | 됨 |
| `schema.rs` | `read(ddl, 방언) → Schema`, `translate(스키마, 원래, 새것)`(NUMBER(9)→integer 같은 기본 대응) | 됨 |
| `val.rs`, `dec.rs`, `fmt.rs`, `regex.rs` | 값, 정확한 십진수, TO_CHAR·TO_DATE 형식, 정규식 | 됨 |
| `fun.rs` | `call(F, 방언, 인자) → Val`: 함수 하나의 뜻. 같은 `F`라도 방언에 따라 다르게 계산한다 | 됨 |
| `plan.rs` | 이름이 풀린 식 `X`와 행 `Plan` | 됨 |
| `alg.rs` | `Alg`: 조건(`B`)과 값(`V`) 위의 연산. `Concrete`는 `bool`과 `Val` | 됨 |
| `bind.rs`, `expr.rs` | 이름·형 맞추기, 암시적 변환을 드러난 연산으로 | 작성 중 |
| `eval.rs` | `Plan`을 `Alg` 위에서 한 번 써서 실행(조인, 묶기, 창 함수, 계층, 재귀, DML) | 다음 |
| `search/`, `prove/` | 반례 찾기, 같음 증명, `compare()` | 'SQL 결과 차이 찾기·같음 증명' 스레드 |

## 값

- `Val::{Null, Bool, Num(Dec), Str, Time(i64), Ivl, Err(Fail)}`. DATE와 TIMESTAMP는 둘 다 `Time`(1970-01-01부터 마이크로초, 시간대 없음)이고 구별은 형(`Ty`)이 한다.
- 오라클에는 빈 글자가 없다: 오라클 규칙의 함수는 `''` 대신 `Null`을 낸다.
- `Dec`는 `==`이 자릿수까지 보고(`1.0 ≠ 1.00`, PostgreSQL 글자 표시가 달라서) `cmp`는 값만 본다.
- 오류도 값이다: `Val::Err(Fail)`. `Fail::Unknown`은 "검사기가 모르는 동작"이라 어떤 주장에도 쓰지 않는다. 나머지는 그 DB가 실제로 내는 오류다.

## 실행 (bind와 eval이 올라오면)

```rust
let schema = schema::read(ddl, Dialect::Oracle)?;            // 표 정의
let mut sh = bind::Shared::default();                         // 매개변수·추정한 형, 쓰인 열
let b = bind::Binder::new(d, &schema, &mut sh).run(&query)?;  // Bound { plan, cols, ordered }, 한 번만
let rows = eval::run(&b, &db, &params);                       // 여러 번: Result<Rows, Fail>
```

- `Db { tables: Vec<Vec<Vec<Val>>> }`: `schema.tables` 순서, 행마다 열 순서. 값은 "저장된 뜻"이고, CHAR 채우기·numeric 자릿수·오라클의 `''`→NULL은 엔진이 읽을 때 방언에 맞춘다.
- `params[0]`은 현재 시각(SYSDATE, now()), 나머지는 `sh.vars` 번호와 같은 자리.
- `Rows { rows: Vec<Vec<Val>>, ordered, nd }`: `nd`는 동점 때문에 결과가 정해지지 않는 데이터라는 표시(그 데이터로는 다르다고 말하지 않는다).
- DML은 `Stmt`를 묶어 실행하면 바뀐 표의 새 내용을 준다.

기호 실행은 같은 `eval`을 `Alg` 구현만 바꿔 쓴다. 행마다 "이 행이 있음" 조건이 붙고, 값은 (상수, 조건) 묶음이다.
`Alg::map`에 넘기는 함수는 순수해서 조합마다 한 번 불러도 된다. 그래서 함수의 뜻은 `fun::call` 한 곳에만 있다.

## 다름의 기준

1. 원래 SQL이 오류를 내는 데이터와 `Fail::Unknown`이 나온 데이터는 반례로 쓰지 않는다.
2. 원래 결과가 정해지는데(`!nd`) 바꾼 SQL이 다른 행을 내거나, 오류를 내거나, 순서가 달라지면 다름.
3. 행은 묶음(중복 포함)으로 견주고, 맨 바깥에 ORDER BY가 있으면 동점이 아닌 행의 순서도 견준다.
4. 숫자는 유효 숫자 15자리까지, `NULL`과 `''`만 다른 경우는 따로 '빈 글자 차이'로 한 단계 낮게 알린다.
