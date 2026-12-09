#!/usr/bin/env python3
"""Vendor yaml-test-suite (data branch) into crates/yamlguard/suite.

Copies, for every case that has an in.yaml, the files the tests read
(in.yaml, test.event, in.json, error, ===) from a checkout of the pinned data
commit (scripts/oracle-pins.env SUITE_YAML) into DEST/yaml-test-suite, and
writes DEST/MANIFEST: "sha256  path" for each copied file, sorted. The suite's
LICENSE (same terms on the main branch at SUITE_YAML_LICENSE) is fetched by
scripts/oracle-drift.sh and is not part of the manifest. tests/suite.rs checks
the vendored files against MANIFEST, and `make oracle-drift.yamlguard`
re-derives MANIFEST from upstream, so the copy is the pinned upstream byte
for byte.

usage: vendor.py UPSTREAM_CHECKOUT DEST
"""
import hashlib
import os
import shutil
import sys

FILES = ("in.yaml", "test.event", "in.json", "error", "===")


def main():
    src, dest = sys.argv[1], sys.argv[2]
    out = os.path.join(dest, "yaml-test-suite")
    lines = []
    for root, dirs, files in os.walk(src):
        dirs[:] = sorted(d for d in dirs if d != ".git")
        if "in.yaml" not in files:
            continue
        rel = os.path.relpath(root, src)
        os.makedirs(os.path.join(out, rel), exist_ok=True)
        for f in FILES:
            if f in files:
                p = os.path.join(rel, f)
                shutil.copyfile(os.path.join(root, f), os.path.join(out, p))
                with open(os.path.join(out, p), "rb") as fh:
                    lines.append(f"{hashlib.sha256(fh.read()).hexdigest()}  {p}")
    lines.sort(key=lambda l: l[66:])
    with open(os.path.join(dest, "MANIFEST"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write("# yaml-test-suite data-2022-01-17 (yaml/yaml-test-suite@6e6c296a), research/yamlguard/vendor.py\n")
        fh.write("\n".join(lines) + "\n")
    print(f"vendor: {len(lines)} files of {sum(1 for l in lines if l.endswith('/in.yaml'))} cases")


if __name__ == "__main__":
    main()
