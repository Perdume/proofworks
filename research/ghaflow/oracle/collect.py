#!/usr/bin/env python3
"""Collect the matrix oracle results from GitHub and write observed.json.

    python3 collect.py fetch <raw-dir> <run-id>...   save jobs + annotations (needs `gh`)
    python3 collect.py build <raw-dir> > observed.json

`fetch` stores the REST API answers verbatim (one file per run and per job) so
`build` can re-derive observed.json offline; scripts/oracle-drift.sh runs
`build` and compares. A run whose workflow file GitHub rejected has no jobs;
`build` records it under `rejected_files` (the API does not return the
message, it is only on the run page). A `fromJSON` matrix that GitHub rejects
gets no job at all, so `build` records every dynamic case without a job in a
completed dynamic run as `{"error": []}`.
"""
import base64
import json
import os
import re
import subprocess
import sys

REPO = "Perdume/proofworks"
HERE = os.path.dirname(os.path.abspath(__file__))


def gh(path):
    out = subprocess.run(["gh", "api", path], check=True, capture_output=True, text=True).stdout
    return json.loads(out)


def fetch(raw, run_ids):
    os.makedirs(raw, exist_ok=True)
    for rid in run_ids:
        run = gh(f"repos/{REPO}/actions/runs/{rid}")
        keep = {k: run[k] for k in ("id", "name", "path", "head_sha", "status", "conclusion")}
        jobs = []
        page = 1
        while True:
            got = gh(f"repos/{REPO}/actions/runs/{rid}/jobs?per_page=100&page={page}")
            jobs += got["jobs"]
            if len(got["jobs"]) < 100:
                break
            page += 1
        keep["jobs"] = []
        for j in jobs:
            ann = gh(f"repos/{REPO}/check-runs/{j['id']}/annotations?per_page=100")
            keep["jobs"].append({
                "id": j["id"], "name": j["name"], "conclusion": j["conclusion"],
                "annotations": [{"title": a["title"], "message": a["message"],
                                 "level": a["annotation_level"]} for a in ann],
            })
        with open(os.path.join(raw, f"run-{rid}.json"), "w") as f:
            json.dump(keep, f, indent=1, sort_keys=True)
            f.write("\n")
        print(f"run {rid}: {keep['name']} {keep['conclusion']} jobs={len(jobs)}", file=sys.stderr)


NOTICE = re.compile(r"^job=(\S+) idx=(\d+) total=(\d+) m=(\S*)$")


def build(raw):
    cases = {}
    dynamic_run = False
    for fn in sorted(os.listdir(raw)):
        if not fn.startswith("run-"):
            continue
        run = json.load(open(os.path.join(raw, fn)))
        if not run["jobs"]:
            # Workflow file rejected before any job existed.
            group = os.path.basename(run["path"])[len("ghaflow-oracle-"):-len(".yml")]
            cases.setdefault("rejected_files", {})[group] = {"run": run["id"], "sha": run["head_sha"][:7]}
            continue
        if os.path.basename(run["path"]) == "ghaflow-oracle-dynamic.yml" and run["status"] == "completed":
            dynamic_run = True
        for j in run["jobs"]:
            rec = None
            errors = []
            for a in j["annotations"]:
                m = NOTICE.match(a["message"]) if a["title"] == "ghaflow" else None
                if m:
                    rec = m
                elif a["level"] == "failure":
                    errors.append(a["message"])
            if rec:
                job_id, idx, total, b64 = rec.groups()
                matrix = json.loads(base64.b64decode(b64).decode("utf-8")) if b64 else None
                c = cases.setdefault(job_id, {"jobs": []})
                c["jobs"].append({"index": int(idx), "total": int(total),
                                  "name": j["name"], "matrix": matrix})
            elif j["name"] == "gen":
                continue
            else:
                # The job never ran a step: GitHub rejected its strategy.
                cases[j["name"].split(" ")[0]] = {"error": errors}
    if dynamic_run:
        with open(os.path.join(HERE, "cases.json")) as f:
            dynamic = json.load(f)["dynamic"]
        for cid in dynamic:
            cases.setdefault(cid, {"error": []})
    for c in cases.values():
        if "jobs" in c:
            c["jobs"].sort(key=lambda r: r["index"])
    # Case ids sorted; inside a case keep GitHub's order (toJSON key order is
    # part of what is observed).
    out = {k: cases[k] for k in sorted(cases)}
    json.dump(out, sys.stdout, indent=1, ensure_ascii=False)
    sys.stdout.write("\n")


def main():
    if len(sys.argv) >= 4 and sys.argv[1] == "fetch":
        fetch(sys.argv[2], sys.argv[3:])
    elif len(sys.argv) == 3 and sys.argv[1] == "build":
        build(sys.argv[2])
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
