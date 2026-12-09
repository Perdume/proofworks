#!/usr/bin/env python3
"""Candidate values for each key: words in the key's documentation entry
(`x`, 'x', "x") and string literals in the C files that name the key.

usage: candidates.py GIT_SOURCE_DIR KEYS... > candidates.tsv
       (KEYS: keys as battery.py wrote them)"""
import os, re, sys
src, keys = sys.argv[1], sys.argv[2:]
doc = {}
cfg = os.path.join(src, "Documentation", "config")
for f in sorted(os.listdir(cfg)):
    text = open(os.path.join(cfg, f), errors="replace").read()
    # entries: lines "a.b::" or "a.<x>.b::" (several may share one body)
    parts = re.split(r"(?m)^`?([A-Za-z][\w.<>*-]*)`?::\s*$", text)
    pending = []
    for i in range(1, len(parts), 2):
        pending.append(parts[i])
        body = parts[i + 1]
        if body.strip():
            for k in pending:
                doc.setdefault(k.lower(), "")
                doc[k.lower()] += body
            pending = []
WORD = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.+-]{0,30}$")
csrc = {}
for root, _, files in os.walk(src):
    if "/t/" in root + "/" or "Documentation" in root or "contrib" in root:
        continue
    for f in files:
        if f.endswith(".c"):
            csrc[os.path.join(root, f)] = open(os.path.join(root, f), errors="replace").read()
def norm(k):
    p = k.split(".")
    if len(p) > 2:
        return f"{p[0]}.<name>.{p[-1]}".lower()
    return k.lower()
for key in keys:
    words = set()
    d = doc.get(key.lower()) or doc.get(norm(key)) or ""
    if not d:
        # `section.<name>.key` for a three-level key, `section.<msg-id>` for
        # a two-level one.
        star = re.sub(r"\.[^.]+\.", ".*.", key.lower(), count=1)
        if key.count(".") == 1:
            star = key.split(".")[0].lower() + ".*"
        for k, v in doc.items():
            if re.sub(r"<[^>]*>", "*", k) == star:
                d = v
    for m in re.findall(r"`([^`]+)`|'([^']+)'|\"([^\"]+)\"", d):
        for w in m:
            w = w.strip()
            if "=" in w:
                w = w.split("=", 1)[1]
            if WORD.match(w):
                words.add(w)
    name = key.split(".")[-1].lower()
    lit = f'"{key.lower()}"'
    needles = [lit]
    if key.count(".") == 2:
        needles.append(f'"{name}"')
    for path, text in csrc.items():
        low = text.lower()
        if key.count(".") == 2 and f'"{key.split(".")[0].lower()}"' not in low:
            continue
        for needle in needles:
            for m in re.finditer(re.escape(needle), low):
                # The 60 lines after each mention of the key.
                end = m.end()
                for _ in range(60):
                    nl = text.find("\n", end + 1)
                    if nl < 0:
                        break
                    end = nl
                for w in re.findall(r'"([A-Za-z0-9][A-Za-z0-9_.+-]{0,30})"', text[m.start():end]):
                    words.add(w)
    print(f"{key}\t{' '.join(sorted(words))}")
