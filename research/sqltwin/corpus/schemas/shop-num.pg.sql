-- 쇼핑몰: 정수 열도 numeric으로 옮긴 대응
CREATE TABLE customer (
  cust_id   numeric       NOT NULL,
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
  price     numeric,
  cost      numeric(12,2),
  stock_qty numeric(8),
  sale_yn   char(1),
  CONSTRAINT product_pk PRIMARY KEY (prod_cd)
);
CREATE TABLE orders (
  order_no  numeric       NOT NULL,
  cust_id   numeric,
  order_dt  timestamp(0),
  status_cd char(2),
  total_amt numeric,
  dc_rate   numeric(5,2),
  memo      varchar(200),
  CONSTRAINT orders_pk PRIMARY KEY (order_no)
);
CREATE TABLE order_item (
  order_no  numeric       NOT NULL,
  line_no   numeric(3)      NOT NULL,
  prod_cd   varchar(10),
  qty       numeric(8),
  unit_prc  numeric,
  dc_amt    numeric,
  CONSTRAINT order_item_pk PRIMARY KEY (order_no, line_no)
);
CREATE TABLE payment (
  pay_id    numeric       NOT NULL,
  order_no  numeric,
  pay_dt    timestamp(0),
  method_cd varchar(4),
  amt       numeric,
  CONSTRAINT payment_pk PRIMARY KEY (pay_id)
);
