#!/usr/bin/env python3
"""Cases for cut.sh.

    cut_cases.py SAMPLES            print "UNIT MAX HEX..." lines
    cut_cases.py --reference < CASES  print `textmeasure fit` of each case as hex
"""
import json
import subprocess
import sys

UNITS = ("utf8", "utf16", "code_points", "graphemes")
LONGER = [
    "[예약확정] 홍길동님, 12월 24일(목) 오후 3시 예약 확정 👍🏽 감사합니다",
    "Zoë 🏳️‍🌈 café́ 🇰🇷🇯🇵 1️⃣ क्षि 한한",
    "안녕하세요!\r\n반갑습니다 👋 👨‍👩‍👧‍👦",
]

if sys.argv[1:] == ["--reference"]:
    for line in sys.stdin:
        unit, mx, *hexes = line.split()
        text = "".join(chr(int(h, 16)) for h in hexes)
        out = subprocess.run(["textmeasure", "fit", "--json", "--unit", unit, "--max", mx, "--", text],
                             capture_output=True, text=True).stdout
        kept = json.loads(out)["kept"]
        print(" ".join(f"{ord(c):04X}" for c in kept))
    sys.exit(0)

texts = []
for line in open(sys.argv[1], encoding="utf-8"):
    if line.startswith("#") or not line.strip():
        continue
    hexes = line.split("\t")[0].split()
    texts.append("".join(chr(int(h, 16)) for h in hexes) * 3)
texts += LONGER
for text in texts:
    hexes = " ".join(f"{ord(c):04X}" for c in text)
    for unit in UNITS:
        for mx in range(0, 41):
            print(unit, mx, hexes)
