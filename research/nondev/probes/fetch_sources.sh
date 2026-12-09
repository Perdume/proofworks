#!/usr/bin/env bash
# Reference tables used by p2_cp949.py (and by the hanenc gate later):
# WHATWG index-euc-kr (what browsers decode as EUC-KR/CP949), Microsoft CP949.TXT, Unicode 17.0 UCD.
set -euo pipefail
mkdir -p /tmp/ucd && cd /tmp/ucd
curl -sSfO https://encoding.spec.whatwg.org/index-euc-kr.txt
curl -sSfO https://www.unicode.org/Public/MAPPINGS/VENDORS/MICSFT/WINDOWS/CP949.TXT
for f in UnicodeData.txt CompositionExclusions.txt NormalizationTest.txt; do
  curl -sSfO "https://www.unicode.org/Public/17.0.0/ucd/$f"
done
