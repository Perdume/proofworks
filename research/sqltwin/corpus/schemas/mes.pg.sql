-- 생산: 흔한 대응
CREATE TABLE lot (
  lot_no     varchar(20)   NOT NULL,
  item_cd    varchar(10),
  in_qty     integer,
  good_qty   integer,
  weight     numeric(12,3),
  start_dt   timestamp(0),
  end_dt     timestamp(0),
  CONSTRAINT lot_pk PRIMARY KEY (lot_no)
);
CREATE TABLE measure (
  lot_no     varchar(20)   NOT NULL,
  seq        smallint      NOT NULL,
  val        numeric(12,4),
  lim_lo     numeric(12,4),
  lim_hi     numeric(12,4),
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
