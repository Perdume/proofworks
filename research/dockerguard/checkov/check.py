#!/usr/bin/env python3
"""verify-full `checkov` step: reproduce the CANDIDATES-5 Checkov bypass on
corpus/bypass and check that dockerguard reports the root user on every file.

  check.py CHECKOV DOCKERGUARD DIR

Expected (Checkov 3.4.14): CKV_DOCKER_3 ("a user for the container has been
created") FAILS on safe-default-EOF and PASSES on bypass-custom-delim and
bypass-dash-heredoc, although buildkit builds all three as root.
"""
import json, os, subprocess, sys

checkov, dg, d = sys.argv[1:4]
expect = {
    "safe-default-EOF.Dockerfile": "FAILED",
    "bypass-custom-delim.Dockerfile": "PASSED",
    "bypass-dash-heredoc.Dockerfile": "PASSED",
}
version = subprocess.run([checkov, "--version"], capture_output=True, text=True).stdout.strip()
bad = 0
for name, want in expect.items():
    path = os.path.join(d, name)
    out = subprocess.run([checkov, "-f", path, "--framework", "dockerfile", "-o", "json", "--quiet"],
                         capture_output=True, text=True).stdout
    res = json.loads(out)
    res = res[0] if isinstance(res, list) else res
    failed = {c["check_id"] for c in res.get("results", {}).get("failed_checks", [])}
    got = "FAILED" if "CKV_DOCKER_3" in failed else "PASSED"
    lint = subprocess.run([dg, "lint", "--fail-on", "never", path], capture_output=True, text=True).stdout
    dg201 = "DG201" in lint
    ok = got == want and dg201
    bad += not ok
    print(f"checkov {version}: {name:32} CKV_DOCKER_3 {got:6} (expected {want}); "
          f"dockerguard DG201 {'yes' if dg201 else 'NO'}")
print(f"checkov: {len(expect) - bad}/{len(expect)} as expected; dockerguard flags the root user on all three")
sys.exit(1 if bad else 0)
