-- 민원: 접수, 조직(계층), 휴일, 접속 기록
CREATE TABLE petition (
  pet_no     VARCHAR2(14)  NOT NULL,
  appl_nm    VARCHAR2(40),
  phone      VARCHAR2(20),
  kind_cd    VARCHAR2(4),
  dept_cd    VARCHAR2(6),
  recv_dt    DATE,
  due_dt     DATE,
  done_dt    DATE,
  status_cd  CHAR(1),
  score      NUMBER(3),
  addr       VARCHAR2(200),
  CONSTRAINT petition_pk PRIMARY KEY (pet_no)
);
CREATE TABLE org (
  dept_cd    VARCHAR2(6)   NOT NULL,
  up_dept_cd VARCHAR2(6),
  dept_nm    VARCHAR2(60),
  sort_ord   NUMBER(4),
  CONSTRAINT org_pk PRIMARY KEY (dept_cd)
);
CREATE TABLE holiday (
  hol_dt     DATE          NOT NULL,
  hol_nm     VARCHAR2(40),
  CONSTRAINT holiday_pk PRIMARY KEY (hol_dt)
);
CREATE TABLE access_log (
  log_id     NUMBER(12)    NOT NULL,
  user_id    VARCHAR2(20),
  log_ts     TIMESTAMP(6),
  ip         VARCHAR2(40),
  result_cd  CHAR(1),
  CONSTRAINT access_log_pk PRIMARY KEY (log_id)
);
