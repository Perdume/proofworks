-- 민원: 흔한 대응
CREATE TABLE petition (
  pet_no     varchar(14)   NOT NULL,
  appl_nm    varchar(40),
  phone      varchar(20),
  kind_cd    varchar(4),
  dept_cd    varchar(6),
  recv_dt    timestamp(0),
  due_dt     timestamp(0),
  done_dt    timestamp(0),
  status_cd  char(1),
  score      smallint,
  addr       varchar(200),
  CONSTRAINT petition_pk PRIMARY KEY (pet_no)
);
CREATE TABLE org (
  dept_cd    varchar(6)    NOT NULL,
  up_dept_cd varchar(6),
  dept_nm    varchar(60),
  sort_ord   smallint,
  CONSTRAINT org_pk PRIMARY KEY (dept_cd)
);
CREATE TABLE holiday (
  hol_dt     timestamp(0)  NOT NULL,
  hol_nm     varchar(40),
  CONSTRAINT holiday_pk PRIMARY KEY (hol_dt)
);
CREATE TABLE access_log (
  log_id     bigint        NOT NULL,
  user_id    varchar(20),
  log_ts     timestamp(6),
  ip         varchar(40),
  result_cd  char(1),
  CONSTRAINT access_log_pk PRIMARY KEY (log_id)
);
