#!/usr/bin/env python3
"""verify-full `checkov` step: reproduce the CANDIDATES-4 Checkov bypass and
check that hclguard warns first and that `hclguard fix` undoes it.

  check.py CHECKOV HCLGUARD DIR

DIR is crates/hclguard/tests/bypass. Expected with Checkov 3.4.14:
  base.tf     fails the public-read S3 ACL (CKV_AWS_20) and SSH-from-anywhere
              (CKV_AWS_24) checks, among others; hclguard reports nothing
  exp.tf      base.tf + `retry_ms = 1e3`: Checkov cannot parse the file, so
              0 checks fail; hclguard reports HG001
  heredoc.tf  base.tf + an empty heredoc: same, hclguard reports HG002
and after `hclguard fix`, both files fail exactly the checks base.tf fails.
"""
import json, os, shutil, subprocess, sys, tempfile

checkov, hg, d = sys.argv[1:4]
version = subprocess.run([checkov, "--version"], capture_output=True, text=True).stdout.strip()


def scan(path):
    out = subprocess.run([checkov, "-f", path, "--framework", "terraform", "-o", "json", "--quiet"],
                         capture_output=True, text=True).stdout
    res = json.loads(out)
    res = res[0] if isinstance(res, list) else res
    if "results" not in res:  # nothing parsed: Checkov prints only a summary
        return set(), res.get("parsing_errors", res.get("summary", {}).get("parsing_errors", 0))
    failed = {c["check_id"] for c in res["results"].get("failed_checks", [])}
    return failed, res.get("summary", {}).get("parsing_errors", 0)


def lint(path):
    out = subprocess.run([hg, "lint", path], capture_output=True, text=True).stdout
    return sorted({line.split(": ", 1)[1].split()[0] for line in out.splitlines() if ": HG" in line})


bad = 0
base_failed, _ = scan(os.path.join(d, "base.tf"))
ok = {"CKV_AWS_20", "CKV_AWS_24"} <= base_failed and lint(os.path.join(d, "base.tf")) == []
bad += not ok
print(f"checkov {version}: base.tf     {len(base_failed):2} failed checks (incl. CKV_AWS_20, CKV_AWS_24); "
      f"hclguard clean  {'ok' if ok else 'UNEXPECTED'}")
with tempfile.TemporaryDirectory() as tmp:
    for name, rule in [("exp.tf", "HG001"), ("heredoc.tf", "HG002")]:
        src = os.path.join(d, name)
        failed, perr = scan(src)
        rules = lint(src)
        fixed = os.path.join(tmp, name)
        shutil.copy(src, fixed)
        subprocess.run([hg, "fix", fixed], capture_output=True, check=False)
        after, _ = scan(fixed)
        ok = not failed and rules == [rule] and after == base_failed and lint(fixed) == []
        bad += not ok
        print(f"checkov {version}: {name:11} {len(failed):2} failed checks, {perr} parsing error(s); "
              f"hclguard {','.join(rules) or '-'}; after hclguard fix {len(after)} failed  "
              f"{'ok' if ok else 'UNEXPECTED'}")
print(f"checkov: {3 - bad}/3 as expected; hclguard warns about the line that hides the findings, "
      f"and fix brings them back")
sys.exit(1 if bad else 0)
