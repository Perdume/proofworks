#!/usr/bin/env python3
"""Snapshot real dependency specifiers from PyPI for the PEP 508 oracle.

Reads the most-downloaded projects (hugovk/top-pypi-packages, 30-day list),
asks the PyPI JSON API for each one's latest `requires_dist` and writes every
distinct line to requires_dist.txt, sorted. The snapshot is committed; gen.py
reads only the snapshot, so `make oracle-drift.verdiff` needs no PyPI access
for it. Re-run by hand to refresh:

    python3 -I fetch_requires.py [COUNT]     # default 2000 projects
"""
import concurrent.futures
import json
import os
import re
import sys
import zlib
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
TOP = "https://hugovk.github.io/top-pypi-packages/top-pypi-packages.min.json"


def get(url):
    req = urllib.request.Request(url, headers={"User-Agent": "proofworks-oracle/1"})
    with urllib.request.urlopen(req, timeout=30) as r:
        return json.load(r)


def requires(project):
    try:
        return get(f"https://pypi.org/pypi/{project}/json")["info"].get("requires_dist") or []
    except Exception:
        return []


INTERESTING = re.compile(r"~=|===|\.\*|\+|\(|@| in |not in|python|platform|sys_|os_|implementation|'")


def keep(line):
    """Lines that exercise more than `name>=x; extra == "y"`, and a stable
    1-in-8 sample (by CRC-32) of the plain ones."""
    if INTERESTING.search(line):
        return True
    return zlib.crc32(line.encode("utf-8")) % 8 == 0


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 2000
    projects = [row["project"] for row in get(TOP)["rows"][:count]]
    lines = set()
    with concurrent.futures.ThreadPoolExecutor(16) as pool:
        for reqs in pool.map(requires, projects):
            lines.update(r for r in reqs if "\n" not in r and "\t" not in r)
    kept = sorted(line for line in lines if keep(line))
    with open(os.path.join(HERE, "requires_dist.txt"), "w", encoding="utf-8") as f:
        f.write("# requires_dist of the %d most-downloaded PyPI projects (fetch_requires.py):\n" % count)
        f.write("# every line with a marker beyond `extra ==`, an unusual specifier or a URL, and 1 in 8 of the rest\n")
        for line in kept:
            f.write(line + "\n")
    print(f"{len(kept)} of {len(lines)} distinct requirement lines from {len(projects)} projects")


if __name__ == "__main__":
    main()
