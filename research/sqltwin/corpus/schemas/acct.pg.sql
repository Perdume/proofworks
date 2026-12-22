-- 회계: 흔한 대응
CREATE TABLE acct (
  acct_cd    varchar(8)    NOT NULL,
  acct_nm    varchar(60),
  up_acct_cd varchar(8),
  dc_type    char(1),
  CONSTRAINT acct_pk PRIMARY KEY (acct_cd)
);
CREATE TABLE slip (
  slip_no    varchar(12)   NOT NULL,
  line_no    smallint      NOT NULL,
  slip_dt    varchar(8),
  acct_cd    varchar(8),
  dept_cd    varchar(6),
  dr_amt     bigint,
  cr_amt     bigint,
  remark     varchar(200),
  CONSTRAINT slip_pk PRIMARY KEY (slip_no, line_no)
);
CREATE TABLE budget (
  dept_cd    varchar(6)    NOT NULL,
  acct_cd    varchar(8)    NOT NULL,
  close_ym   varchar(6)    NOT NULL,
  bud_amt    bigint,
  act_amt    bigint,
  CONSTRAINT budget_pk PRIMARY KEY (dept_cd, acct_cd, close_ym)
);
CREATE TABLE exrate (
  curr_cd    varchar(3)    NOT NULL,
  base_dt    varchar(8)    NOT NULL,
  rate       numeric(12,4),
  CONSTRAINT exrate_pk PRIMARY KEY (curr_cd, base_dt)
);
