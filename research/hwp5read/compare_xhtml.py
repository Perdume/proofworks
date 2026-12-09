#!/usr/bin/env python3
# hwp5read 글자 출력과 pyhwp가 같은 .hwp로 만든 XHTML의 글자를 비교한다.
# 공백을 빼고, 옛한글 자리(내 쪽 한컴 PUA 글자, 기준 쪽 첫가끝 자모 묶음)를 양쪽에서 뺀 뒤
# difflib 일치 비율(2*M/(a+b))을 낸다. 사용: compare_xhtml.py hwp5read출력.txt 기준.xhtml [최소비율]
import sys, re, html, difflib
mine = open(sys.argv[1], encoding="utf-8").read()
ref_html = open(sys.argv[2], encoding="utf-8").read()
need = float(sys.argv[3]) if len(sys.argv) > 3 else 0.0
body = ref_html[ref_html.find("<body"):]
ref = html.unescape(re.sub(r"<[^>]+>", "", body))
ws = lambda s: re.sub(r"\s+", "", s)
PUA = re.compile("[-]")
JAMO = re.compile("[ᄀ-ᇿꥠ-꥿ힰ-퟿]+")
raw = difflib.SequenceMatcher(None, ws(mine), ws(ref), autojunk=False).ratio()
a, b = ws(PUA.sub("", mine)), ws(JAMO.sub("", ref))
sm = difflib.SequenceMatcher(None, a, b, autojunk=False)
r = sm.ratio()
print(f"공백만 뺀 비율 {raw:.4f}; 옛한글 자리(내 쪽 PUA {len(PUA.findall(mine))}자, 기준 쪽 자모 묶음 {len(JAMO.findall(ref))}개)까지 뺀 비율 {r:.4f} ({len(a)}자 대 {len(b)}자)")
for op in [o for o in sm.get_opcodes() if o[0] != "equal"][:10]:
    print("  차이:", op[0], repr(a[op[1]:op[2]][:40]), "↔", repr(b[op[3]:op[4]][:40]))
if r < need:
    print(f"FAIL: {r:.4f} < {need}"); sys.exit(1)
