-- 생산: 소수 열을 double precision으로 옮긴 대응(ora2pg의 PG_NUMERIC_TYPE=1과 같은 선택)
CREATE TABLE lot (
  lot_no     varchar(20)   NOT NULL,
  item_cd    varchar(10),
  in_qty     integer,
  good_qty   integer,
  weight     double precision,
  start_dt   timestamp(0),
  end_dt     timestamp(0),
  CONSTRAINT lot_pk PRIMARY KEY (lot_no)
);
CREATE TABLE measure (
  lot_no     varchar(20)   NOT NULL,
  seq        smallint      NOT NULL,
  val        double precision,
  lim_lo     double precision,
  lim_hi     double precision,
  temp       double precision,
  CONSTRAINT measure_pk PRIMARY KEY (lot_no, seq)
);
CREATE TABLE run_log (
  equip_cd   varchar(10)   NOT NULL,
  start_ts   timestamp(3)  NOT NULL,
  end_ts     timestamp(3),
  stop_cd    varchar(4),
  CONSTRAINT run_log_pk PRIMARY KEY (equip_cd, start_ts)
);
