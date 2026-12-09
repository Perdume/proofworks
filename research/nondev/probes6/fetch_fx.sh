#!/bin/sh
# P17 입력: libarchive 시험 파일(WinZip AES, 암호 "password", README 6818바이트). 사용: sh fetch_fx.sh 폴더
set -e; mkdir -p "$1"
for f in aes128 aes256 aes256_stored; do
  curl -sfL -o "$1/test_$f.zip.uu" "https://raw.githubusercontent.com/libarchive/libarchive/master/libarchive/test/test_read_format_zip_winzip_$f.zip.uu"
done
