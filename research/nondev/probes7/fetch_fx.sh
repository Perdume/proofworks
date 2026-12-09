#!/bin/sh
# P20 입력: 공개 시험 파일(Hugging Face Heartsync/HWPower의 pyhwp 샘플)과 pyhwp가 같은 파일로 만든 HTML. 사용: sh fetch_fx.sh 폴더
set -e; mkdir -p "$1"
curl -sfL -o "$1/sample-5017.hwp" "https://huggingface.co/spaces/Heartsync/HWPower/resolve/main/samples/sample-5017.hwp"
curl -sfL -o "$1/sample-5017.xhtml" "https://huggingface.co/spaces/Heartsync/HWPower/resolve/main/samples/sample-5017.html.d/index.formatted.xhtml"
