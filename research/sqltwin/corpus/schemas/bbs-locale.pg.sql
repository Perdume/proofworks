-- 게시판과 공통: 글자 열의 정렬이 en_US.utf8인 데이터베이스(도커 이미지의 기본값)
CREATE TABLE post (
  post_id    bigint        NOT NULL,
  parent_id  bigint,
  board_cd   varchar(10) COLLATE "en_US.utf8",
  title      varchar(200) COLLATE "en_US.utf8",
  writer_id  varchar(20) COLLATE "en_US.utf8",
  content    text,
  hit_cnt    integer,
  notice_yn  char(1),
  reg_dt     timestamp(0),
  upd_dt     timestamp(0),
  del_yn     char(1),
  CONSTRAINT post_pk PRIMARY KEY (post_id)
);
CREATE TABLE member (
  member_id  varchar(20) COLLATE "en_US.utf8"   NOT NULL,
  member_nm  varchar(40) COLLATE "en_US.utf8",
  phone      varchar(20) COLLATE "en_US.utf8",
  login_dt   timestamp(0),
  fail_cnt   smallint,
  status_cd  char(1),
  CONSTRAINT member_pk PRIMARY KEY (member_id)
);
CREATE TABLE menu (
  menu_id    integer       NOT NULL,
  up_menu_id integer,
  menu_nm    varchar(60) COLLATE "en_US.utf8",
  sort_ord   smallint,
  use_yn     char(1),
  CONSTRAINT menu_pk PRIMARY KEY (menu_id)
);
CREATE TABLE code (
  grp_cd     varchar(10) COLLATE "en_US.utf8"   NOT NULL,
  cd         varchar(10) COLLATE "en_US.utf8"   NOT NULL,
  cd_nm      varchar(60) COLLATE "en_US.utf8",
  sort_ord   smallint,
  use_yn     char(1),
  CONSTRAINT code_pk PRIMARY KEY (grp_cd, cd)
);
