-- 생산: 로트, 측정값, 설비 가동
CREATE TABLE lot (
  lot_no     VARCHAR2(20)  NOT NULL,
  item_cd    VARCHAR2(10),
  in_qty     NUMBER(9),
  good_qty   NUMBER(9),
  weight     NUMBER(12,3),
  start_dt   DATE,
  end_dt     DATE,
  CONSTRAINT lot_pk PRIMARY KEY (lot_no)
);
CREATE TABLE measure (
  lot_no     VARCHAR2(20)  NOT NULL,
  seq        NUMBER(4)     NOT NULL,
  val        NUMBER(12,4),
  lim_lo     NUMBER(12,4),
  lim_hi     NUMBER(12,4),
  temp       BINARY_DOUBLE,
  CONSTRAINT measure_pk PRIMARY KEY (lot_no, seq)
);
CREATE TABLE run_log (
  equip_cd   VARCHAR2(10)  NOT NULL,
  start_ts   TIMESTAMP(3)  NOT NULL,
  end_ts     TIMESTAMP(3),
  stop_cd    VARCHAR2(4),
  CONSTRAINT run_log_pk PRIMARY KEY (equip_cd, start_ts)
);
