-- 쇼핑몰: 고객, 상품, 주문, 주문 상세, 결제
CREATE TABLE customer (
  cust_id   NUMBER(10)    NOT NULL,
  cust_nm   VARCHAR2(50),
  grade_cd  VARCHAR2(2),
  tel_no    VARCHAR2(20),
  email     VARCHAR2(60),
  birth_dt  VARCHAR2(8),
  reg_dt    DATE,
  use_yn    CHAR(1),
  CONSTRAINT customer_pk PRIMARY KEY (cust_id)
);
CREATE TABLE product (
  prod_cd   VARCHAR2(10)  NOT NULL,
  prod_nm   VARCHAR2(60),
  cate_cd   VARCHAR2(4),
  price     NUMBER(12),
  cost      NUMBER(12,2),
  stock_qty NUMBER(8),
  sale_yn   CHAR(1),
  CONSTRAINT product_pk PRIMARY KEY (prod_cd)
);
CREATE TABLE orders (
  order_no  NUMBER(12)    NOT NULL,
  cust_id   NUMBER(10),
  order_dt  DATE,
  status_cd CHAR(2),
  total_amt NUMBER(15),
  dc_rate   NUMBER(5,2),
  memo      VARCHAR2(200),
  CONSTRAINT orders_pk PRIMARY KEY (order_no)
);
CREATE TABLE order_item (
  order_no  NUMBER(12)    NOT NULL,
  line_no   NUMBER(3)     NOT NULL,
  prod_cd   VARCHAR2(10),
  qty       NUMBER(8),
  unit_prc  NUMBER(12),
  dc_amt    NUMBER(12),
  CONSTRAINT order_item_pk PRIMARY KEY (order_no, line_no)
);
CREATE TABLE payment (
  pay_id    NUMBER(12)    NOT NULL,
  order_no  NUMBER(12),
  pay_dt    DATE,
  method_cd VARCHAR2(4),
  amt       NUMBER(15),
  CONSTRAINT payment_pk PRIMARY KEY (pay_id)
);
