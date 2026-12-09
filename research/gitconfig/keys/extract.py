#!/usr/bin/env python3
"""Config keys git's C sources read, beyond the ones `git help --config`
lists: string literals that look like `section.name` for a section git
documents, `section.%s.name` format strings, and the names compared with
the subkey after `parse_config_key(var, "section", ...)`.

    extract.py GIT_SOURCE_DIR DOCUMENTED_KEYS... > keys-source.txt
"""
import os, re, sys

src, docs = sys.argv[1], sys.argv[2:]
sections = set()
for d in docs:
    for line in open(d):
        line = line.strip()
        if line:
            sections.add(line.split(".")[0].lower())

out = set()
lit = re.compile(r'"([a-zA-Z][a-zA-Z0-9-]*)\.([a-zA-Z][a-zA-Z0-9.-]*)"')
fmt = re.compile(r'"([a-zA-Z][a-zA-Z0-9-]*)\.%s\.([a-zA-Z][a-zA-Z0-9-]*)"')
pck = re.compile(r'parse_config_key\(\s*\w+,\s*"([a-zA-Z]+)",[^;]*?&(\w+)\s*\)')
for root, _, files in os.walk(src):
    for f in files:
        if not f.endswith(".c"):
            continue
        text = open(os.path.join(root, f), errors="replace").read()
        for m in lit.finditer(text):
            sec, rest = m.group(1), m.group(2)
            if sec.lower() not in sections or rest.endswith(".") or \
                    re.search(r"(^|\.)(h|c|sh|txt|md|pl|py|exe|log|pid|lock)$", rest):
                continue
            parts = rest.split(".")
            if len(parts) == 1:
                out.add(f"{sec}.{rest}")
            elif len(parts) >= 2:
                out.add(f"{sec}.{'.'.join(parts[:-1])}.{parts[-1]}")
        for m in fmt.finditer(text):
            if m.group(1).lower() in sections:
                out.add(f"{m.group(1)}.<name>.{m.group(2)}")
        for m in pck.finditer(text):
            sec, var = m.group(1), m.group(2)
            # The rest of the function: up to the next line that is "}".
            body = text[m.end():]
            end = re.search(r"\n}\n", body)
            body = body[: end.start() if end else len(body)]
            names = re.findall(r"str(?:case)?cmp\(\s*" + var + r'\s*,\s*"([a-zA-Z][a-zA-Z0-9-]*)"', body)
            names += re.findall(r'str(?:case)?cmp\(\s*"([a-zA-Z][a-zA-Z0-9-]*)"\s*,\s*' + var + r"\s*\)", body)
            for n in names:
                out.add(f"{sec}.<name>.{n}")
# Shell and Perl commands (mergetool, difftool, instaweb, send-email, ...):
# `section.name` and `section.$var.name` after `git config`-like calls.
script = re.compile(r'\b([a-z][a-z0-9-]*)\.(\$\{?\w+\}?\.)?([a-zA-Z][a-zA-Z0-9]*)\b')
for root, _, files in os.walk(src):
    if "/t" in root[len(src):] or "Documentation" in root:
        continue
    for f in files:
        if not (f.endswith((".sh", ".perl")) or root.endswith("mergetools")):
            continue
        for line in open(os.path.join(root, f), errors="replace"):
            if "config" not in line:
                continue
            for sec, var, name in script.findall(line):
                if sec.lower() not in sections:
                    continue
                out.add(f"{sec}.<name>.{name}" if var else f"{sec}.{name}")
# submodule-config.c splits the key itself and compares `item.buf`.
text = open(os.path.join(src, "submodule-config.c"), errors="replace").read()
for n in re.findall(r'strcmp\(item\.buf,\s*"([a-zA-Z][a-zA-Z0-9-]*)"\)', text):
    out.add(f"submodule.<name>.{n}")
print("\n".join(sorted(out, key=str.lower)))
