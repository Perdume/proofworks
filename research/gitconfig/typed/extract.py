#!/usr/bin/env python3
"""Typed config keys from git's C sources, with the literal words a
callback accepts before handing the value to the typed parser.
Output: key, type(s), words (w or i:w for case-insensitive), flags, files."""
import re, sys, glob, os, collections
root = sys.argv[1]
TYPES = "bool|int|ulong|int64|bool_or_int"
cmp_re = re.compile(r'!\s*strcmp\(\s*(var|k|key)\s*,\s*"([A-Za-z0-9.-]+)"\s*\)')
get_re = re.compile(r'config_get_(' + TYPES + r')\s*\(\s*(?:[a-z_>.-]+\s*,\s*)?"([A-Za-z0-9.-]+)"')
lit_re = re.compile(r'\b(strcmp|strcasecmp)\(\s*(?:value|v|val)\s*,\s*"([^"]*)"\s*\)')
out = collections.defaultdict(lambda: {"types": set(), "words": set(), "flags": set(), "files": set()})
for f in sorted(glob.glob(os.path.join(root, "**/*.c"), recursive=True)):
    rel = os.path.relpath(f, root)
    if rel.startswith(("t/", "contrib/", "compat/")):
        continue
    s = open(f, errors="replace").read()
    ms = list(cmp_re.finditer(s))
    for i, m in enumerate(ms):
        end = ms[i + 1].start() if i + 1 < len(ms) else len(s)
        ls = s.rfind("\n", 0, m.start()) + 1
        indent = re.match(r"[ \t]*", s[ls:]).group(0)
        stop = re.compile(r"\n" + re.escape(indent) + r"(\}|if\b|else\b|return\b)")
        sm = stop.search(s, m.end())
        if sm:
            end = min(end, sm.start())
        body = s[m.end():min(end, m.end() + 1500)]
        calls = list(re.finditer(r'git_config_(' + TYPES + r')\(\s*' + m.group(1) + r'\s*,', body))
        if len(calls) != 1 or "." not in m.group(2):
            continue
        e = out[m.group(2).lower()]
        e["types"].add(calls[0].group(1)); e["files"].add(rel)
        pre = body[:calls[0].start()]
        for fn, w in lit_re.findall(pre):
            e["words"].add(("i:" if fn == "strcasecmp" else "") + w)
        for flag in ("maybe_bool", "strtol", "skip_prefix(value", "starts_with(value", "parse_"):
            if flag in pre:
                e["flags"].add(flag)
    for m in get_re.finditer(s):
        if "." in m.group(2):
            e = out[m.group(2).lower()]
            e["types"].add(m.group(1)); e["files"].add(rel)
for k in sorted(out):
    e = out[k]
    print("\t".join([k, ",".join(sorted(e["types"])), " ".join(sorted(e["words"])) or "-",
                     ",".join(sorted(e["flags"])) or "-", ",".join(sorted(e["files"]))]))
