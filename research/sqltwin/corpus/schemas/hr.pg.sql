-- 인사: 흔한 대응(NUMBER(p)는 정수형, DATE는 timestamp(0))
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
  hiredate  timestamp(0),
  retired   timestamp(0),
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
  move_dt   timestamp(0),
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
