#!/bin/sh
# 공개 시험 파일: Hugging Face Heartsync/HWPower의 pyhwp 샘플 .hwp와 pyhwp가 같은 파일로 만든 XHTML(데이터).
# 내려받아 SHA-256을 확인한다. 사용: sh fetch_sample.sh 폴더
set -e
mkdir -p "$1"
B=https://huggingface.co/spaces/Heartsync/HWPower/resolve/main/samples
[ -s "$1/sample-5017.hwp" ] || curl -sfL --retry 3 -o "$1/sample-5017.hwp" "$B/sample-5017.hwp"
[ -s "$1/sample-5017.xhtml" ] || curl -sfL --retry 3 -o "$1/sample-5017.xhtml" "$B/sample-5017.html.d/index.formatted.xhtml"
cd "$1" && sha256sum -c - <<'SUMS'
ff3faae938610fcfbedc21c27c507ca0cc038b44872b65d10fcad0b55af67ba2  sample-5017.hwp
59a36227a5c199318badf044223bd2e19044dd5ebf22244508a4b8e44a496fd0  sample-5017.xhtml
SUMS
