#!/usr/bin/env python3
"""Live differential: unorm vs Node (ICU) vs CPython unicodedata.

usage: python3 -I live.py UNORM_BIN [N_RANDOM]

Inputs: every code point (U+0000..U+10FFFF without surrogates) on its own,
plus N_RANDOM (default 200000) seeded random strings of 1-8 code points drawn
from the code points that some form changes or that have a nonzero combining
class, Hangul syllables and jamo. Each input goes through all four forms in
all three implementations. An input whose code points are all assigned in
the oracle's Unicode version must give the same four results (normalization
stability policy); the others are counted as version differences.

Exit 0 when no assigned input differs, 1 otherwise.
"""
import os
import random
import subprocess
import sys
import tempfile
import unicodedata

here = os.path.dirname(os.path.abspath(__file__))
NODE = r'''
const fs = require("fs");
const lines = fs.readFileSync(process.argv[2], "utf8").split("\n");
const hex = (s) => Array.from(s, (c) => c.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")).join(" ");
const out = [];
for (const l of lines) {
  if (!l) continue;
  const s = String.fromCodePoint(...l.split(" ").map((h) => parseInt(h, 16)));
  const a = Array.from(s).every((c) => /^\p{Assigned}$/u.test(c)) ? "A" : "U";
  out.push(a + "|" + ["NFC", "NFD", "NFKC", "NFKD"].map((f) => hex(s.normalize(f))).join(";"));
}
fs.writeFileSync(process.argv[3], out.join("\n") + "\n");
'''


def hexs(s):
    return " ".join(f"{ord(c):04X}" for c in s)


def main():
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    unorm = sys.argv[1]
    n_random = int(sys.argv[2]) if len(sys.argv) == 3 else 200000
    inputs = [f"{c:04X}" for c in range(0x110000) if not 0xD800 <= c < 0xE000]
    pool = [c for c in range(0x110000) if not 0xD800 <= c < 0xE000 and (
        unicodedata.combining(chr(c)) or any(unicodedata.normalize(f, chr(c)) != chr(c) for f in ("NFD", "NFKD")))]
    pool += list(range(0x1100, 0x1200)) + list(range(0x3131, 0x318F))
    rng = random.Random(42)
    for _ in range(n_random):
        k = rng.randint(1, 8)
        s = []
        for _ in range(k):
            r = rng.random()
            if r < 0.1:
                s.append(rng.randrange(0xAC00, 0xD7A4))
            elif r < 0.2:
                s.append(rng.choice((0x61, 0x41, 0x65, 0x1100, 0x1161, 0x11A8)))
            elif r < 0.25:
                s.append(rng.choice((0x113C2, 0x113C5, 0x1611E, 0x16121, 0x16123, 0x16D67, 0x16D68)))
            else:
                s.append(rng.choice(pool))
        inputs.append(" ".join(f"{c:04X}" for c in s))
    with tempfile.TemporaryDirectory() as tmp:
        src = os.path.join(tmp, "in.txt")
        with open(src, "w") as f:
            f.write("\n".join(inputs) + "\n")
        mine = subprocess.run([unorm, "batch"], stdin=open(src), capture_output=True, text=True, check=True).stdout.splitlines()
        js = os.path.join(tmp, "probe.js")
        with open(js, "w") as f:
            f.write(NODE)
        subprocess.run(["node", js, src, os.path.join(tmp, "node.txt")], check=True)
        node = open(os.path.join(tmp, "node.txt")).read().splitlines()
        node_ver = subprocess.run(["node", "-p", "process.versions.unicode"], capture_output=True, text=True).stdout.strip()
    assert len(mine) == len(inputs) == len(node), (len(mine), len(inputs), len(node))
    bad = 0
    stats = {}
    for name, ver in (("node", node_ver), ("python", unicodedata.unidata_version)):
        same = assigned = unassigned = udiff = 0
        for i, inp in enumerate(inputs):
            if name == "node":
                flag, theirs = node[i].split("|")
            else:
                s = "".join(chr(int(h, 16)) for h in inp.split())
                flag = "A" if all(unicodedata.category(c) != "Cn" for c in s) else "U"
                theirs = ";".join(hexs(unicodedata.normalize(f, s)) for f in ("NFC", "NFD", "NFKC", "NFKD"))
            if flag == "A":
                assigned += 1
                if theirs == mine[i]:
                    same += 1
                else:
                    bad += 1
                    if bad <= 20:
                        print(f"DIFF {name} [{inp}]: unorm {mine[i]} / {name} {theirs}")
            else:
                unassigned += 1
                if theirs != mine[i]:
                    udiff += 1
        stats[name] = (ver, assigned, same, unassigned, udiff)
        print(f"live {name} (Unicode {ver}): {len(inputs)} inputs x 4 forms; {assigned} with every code point "
              f"assigned in {ver}: {same} identical; {unassigned} with a code point unassigned in {ver}: {udiff} differ (version difference)")
    print(f"live: {'PASS' if bad == 0 else 'FAIL'} ({bad} differences on assigned input)")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
