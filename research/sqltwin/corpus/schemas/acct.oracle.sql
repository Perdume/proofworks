-- 회계: 계정 과목(계층), 전표, 예산과 실적, 환율
CREATE TABLE acct (
  acct_cd    VARCHAR2(8)   NOT NULL,
  acct_nm    VARCHAR2(60),
  up_acct_cd VARCHAR2(8),
  dc_type    CHAR(1),
  CONSTRAINT acct_pk PRIMARY KEY (acct_cd)
);
CREATE TABLE slip (
  slip_no    VARCHAR2(12)  NOT NULL,
  line_no    NUMBER(4)     NOT NULL,
  slip_dt    VARCHAR2(8),
  acct_cd    VARCHAR2(8),
  dept_cd    VARCHAR2(6),
  dr_amt     NUMBER(15),
  cr_amt     NUMBER(15),
  remark     VARCHAR2(200),
  CONSTRAINT slip_pk PRIMARY KEY (slip_no, line_no)
);
CREATE TABLE budget (
  dept_cd    VARCHAR2(6)   NOT NULL,
  acct_cd    VARCHAR2(8)   NOT NULL,
  close_ym   VARCHAR2(6)   NOT NULL,
  bud_amt    NUMBER(15),
  act_amt    NUMBER(15),
  CONSTRAINT budget_pk PRIMARY KEY (dept_cd, acct_cd, close_ym)
);
CREATE TABLE exrate (
  curr_cd    VARCHAR2(3)   NOT NULL,
  base_dt    VARCHAR2(8)   NOT NULL,
  rate       NUMBER(12,4),
  CONSTRAINT exrate_pk PRIMARY KEY (curr_cd, base_dt)
);
