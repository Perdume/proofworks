-- 게시판과 공통: 게시글(답글 계층), 회원, 메뉴(계층), 공통 코드
CREATE TABLE post (
  post_id    NUMBER(10)    NOT NULL,
  parent_id  NUMBER(10),
  board_cd   VARCHAR2(10),
  title      VARCHAR2(200),
  writer_id  VARCHAR2(20),
  content    CLOB,
  hit_cnt    NUMBER(9),
  notice_yn  CHAR(1),
  reg_dt     DATE,
  upd_dt     DATE,
  del_yn     CHAR(1),
  CONSTRAINT post_pk PRIMARY KEY (post_id)
);
CREATE TABLE member (
  member_id  VARCHAR2(20)  NOT NULL,
  member_nm  VARCHAR2(40),
  phone      VARCHAR2(20),
  login_dt   DATE,
  fail_cnt   NUMBER(3),
  status_cd  CHAR(1),
  CONSTRAINT member_pk PRIMARY KEY (member_id)
);
CREATE TABLE menu (
  menu_id    NUMBER(6)     NOT NULL,
  up_menu_id NUMBER(6),
  menu_nm    VARCHAR2(60),
  sort_ord   NUMBER(4),
  use_yn     CHAR(1),
  CONSTRAINT menu_pk PRIMARY KEY (menu_id)
);
CREATE TABLE code (
  grp_cd     VARCHAR2(10)  NOT NULL,
  cd         VARCHAR2(10)  NOT NULL,
  cd_nm      VARCHAR2(60),
  sort_ord   NUMBER(4),
  use_yn     CHAR(1),
  CONSTRAINT code_pk PRIMARY KEY (grp_cd, cd)
);
