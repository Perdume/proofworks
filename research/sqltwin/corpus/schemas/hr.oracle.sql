-- 인사: 부서, 사원, 급여 등급, 발령 이력, 근태
CREATE TABLE dept (
  deptno    NUMBER(2)     NOT NULL,
  dname     VARCHAR2(30),
  loc       VARCHAR2(30),
  CONSTRAINT dept_pk PRIMARY KEY (deptno)
);
CREATE TABLE emp (
  empno     NUMBER(4)     NOT NULL,
  ename     VARCHAR2(20),
  nick      VARCHAR2(20),
  job       VARCHAR2(20),
  grade     CHAR(2),
  mgr       NUMBER(4),
  hiredate  DATE,
  retired   DATE,
  sal       NUMBER(9,2),
  comm      NUMBER(9,2),
  deptno    NUMBER(2),
  CONSTRAINT emp_pk PRIMARY KEY (empno)
);
CREATE TABLE salgrade (
  grade     NUMBER(2)     NOT NULL,
  losal     NUMBER(9),
  hisal     NUMBER(9),
  CONSTRAINT salgrade_pk PRIMARY KEY (grade)
);
CREATE TABLE emp_move (
  empno     NUMBER(4)     NOT NULL,
  seq       NUMBER(3)     NOT NULL,
  move_dt   DATE,
  move_cd   VARCHAR2(2),
  deptno    NUMBER(2),
  CONSTRAINT emp_move_pk PRIMARY KEY (empno, seq)
);
CREATE TABLE attend (
  empno     NUMBER(4)     NOT NULL,
  work_dt   VARCHAR2(8)   NOT NULL,
  in_tm     VARCHAR2(4),
  out_tm    VARCHAR2(4),
  CONSTRAINT attend_pk PRIMARY KEY (empno, work_dt)
);
