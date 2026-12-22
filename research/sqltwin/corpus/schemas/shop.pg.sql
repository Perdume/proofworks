-- 쇼핑몰: 흔한 대응(NUMBER(p)는 정수형, DATE는 timestamp(0))
CREATE TABLE customer (
  cust_id   bigint        NOT NULL,
  cust_nm   varchar(50),
  grade_cd  varchar(2),
  tel_no    varchar(20),
  email     varchar(60),
  birth_dt  varchar(8),
  reg_dt    timestamp(0),
  use_yn    char(1),
  CONSTRAINT customer_pk PRIMARY KEY (cust_id)
);
CREATE TABLE product (
  prod_cd   varchar(10)   NOT NULL,
  prod_nm   varchar(60),
  cate_cd   varchar(4),
  price     bigint,
  cost      numeric(12,2),
  stock_qty integer,
  sale_yn   char(1),
  CONSTRAINT product_pk PRIMARY KEY (prod_cd)
);
CREATE TABLE orders (
  order_no  bigint        NOT NULL,
  cust_id   bigint,
  order_dt  timestamp(0),
  status_cd char(2),
  total_amt bigint,
  dc_rate   numeric(5,2),
  memo      varchar(200),
  CONSTRAINT orders_pk PRIMARY KEY (order_no)
);
CREATE TABLE order_item (
  order_no  bigint        NOT NULL,
  line_no   smallint      NOT NULL,
  prod_cd   varchar(10),
  qty       integer,
  unit_prc  bigint,
  dc_amt    bigint,
  CONSTRAINT order_item_pk PRIMARY KEY (order_no, line_no)
);
CREATE TABLE payment (
  pay_id    bigint        NOT NULL,
  order_no  bigint,
  pay_dt    timestamp(0),
  method_cd varchar(4),
  amt       bigint,
  CONSTRAINT payment_pk PRIMARY KEY (pay_id)
);
