-- 인사: DATE를 date로 옮긴 대응(시각이 사라진다)
CREATE TABLE dept (
  deptno    smallint      NOT NULL,
  dname     varchar(30),
  loc       varchar(30),
  CONSTRAINT dept_pk PRIMARY KEY (deptno)
);
CREATE TABLE emp (
  empno     smallint      NOT NULL,
  ename     varchar(20),
  nick      varchar(20),
  job       varchar(20),
  grade     char(2),
  mgr       smallint,
  hiredate  date,
  retired   date,
  sal       numeric(9,2),
  comm      numeric(9,2),
  deptno    smallint,
  CONSTRAINT emp_pk PRIMARY KEY (empno)
);
CREATE TABLE salgrade (
  grade     smallint      NOT NULL,
  losal     integer,
  hisal     integer,
  CONSTRAINT salgrade_pk PRIMARY KEY (grade)
);
CREATE TABLE emp_move (
  empno     smallint      NOT NULL,
  seq       smallint      NOT NULL,
  move_dt   date,
  move_cd   varchar(2),
  deptno    smallint,
  CONSTRAINT emp_move_pk PRIMARY KEY (empno, seq)
);
CREATE TABLE attend (
  empno     smallint      NOT NULL,
  work_dt   varchar(8)    NOT NULL,
  in_tm     varchar(4),
  out_tm    varchar(4),
  CONSTRAINT attend_pk PRIMARY KEY (empno, work_dt)
);
