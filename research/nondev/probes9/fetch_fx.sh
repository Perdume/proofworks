#!/bin/sh
# 공개 한컴 PDF 3개(서울시교육청 개인정보보호 자료, HWP 2024·한컴 PDF 드라이버로 만든 것)를 받는다. 저장소에는 넣지 않는다
set -e; d=${1:-dl}; mkdir -p "$d"
for f in infoprotect_2_01 infoprotect_3_01 infoprotect_3_03; do
  curl -sSfL -m 120 -o "$d/$f.pdf" "https://www.sen.go.kr/resources/www/data/$f.pdf"
done
sha256sum "$d"/*.pdf
