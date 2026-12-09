"""Run the framework probes and write results/<framework>.tsv.

    python3 run.py [--out DIR] [--only fw1,fw2] [--results DIR]

DIR is where build.sh installed the pinned frameworks (default
/tmp/corsguard-frameworks). Every probe prints JSON lines:

    {"type": "meta", "framework": ..., "versions": {...}}
    {"type": "config", "config": id, "native": "<code>"}   or  {..., "na": "<why not expressible>"}
    {"type": "row", "config": id, "request": id, "status": 200 | "error: ...", "headers": [[name, value], ...]}

and this script turns them into one TSV per framework (format in README.md).
"""

import argparse
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import table  # noqa: E402  (shared column logic)


def probes(out):
    py = os.path.join(out, "venv", "bin", "python")
    cases = os.path.join(HERE, "cases.json")
    cp = ""
    cp_file = os.path.join(out, "spring-classpath.txt")
    if os.path.exists(cp_file):
        cp = open(cp_file).read().strip() + ":" + os.path.join(out, "spring-classes")
    return {
        "express": ["node", os.path.join(out, "node", "probe.js"), cases],
        "starlette": [py, "-I", os.path.join(HERE, "python", "probe.py"), cases, "starlette"],
        "fastapi": [py, "-I", os.path.join(HERE, "python", "probe.py"), cases, "fastapi"],
        "flask": [py, "-I", os.path.join(HERE, "python", "probe.py"), cases, "flask"],
        "django": [py, "-I", os.path.join(HERE, "python", "probe.py"), cases, "django"],
        "go-rs-cors": [os.path.join(out, "go-probe"), cases],
        "spring": ["java", "-cp", cp, "probe.Probe", cases],
        "nginx": [sys.executable, "-I", os.path.join(HERE, "nginx", "probe.py"), cases],
    }


def tsv_cell(s):
    if "\t" in s or "\n" in s or "\r" in s:
        raise ValueError(f"unexpected control character in {s!r}")
    return s


def render(lines):
    """JSON lines from one probe -> TSV text."""
    meta = None
    configs = []
    rows = []
    for line in lines:
        obj = json.loads(line)
        if obj["type"] == "meta":
            meta = obj
        elif obj["type"] == "config":
            configs.append(obj)
        elif obj["type"] == "row":
            rows.append(obj)
    if meta is None:
        raise SystemExit("run.py: probe printed no meta line")
    out = [f"# framework\t{meta['framework']}"]
    out.append("# versions\t" + ", ".join(f"{k} {v}" for k, v in meta["versions"].items()))
    for c in configs:
        if "na" in c:
            out.append(f"# n/a\t{c['config']}\t{tsv_cell(c['na'])}")
        else:
            out.append(f"# config\t{c['config']}\t" + json.dumps(c["native"], ensure_ascii=False))
    out.append("\t".join(table.COLUMNS))
    for r in rows:
        cells = [r["config"], r["request"], str(r["status"])]
        hdr = table.header_map(r["headers"])
        cells.append("hit" if "x-handler" in hdr else "-")
        for col in table.HEADER_COLUMNS:
            cells.append(tsv_cell(table.join_values(hdr.get(table.COLUMN_HEADERS[col].lower()))))
        out.append("\t".join(cells))
    return "\n".join(out) + "\n"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.environ.get("CORS_FRAMEWORKS_OUT", "/tmp/corsguard-frameworks"))
    ap.add_argument("--only", default="")
    ap.add_argument("--results", default=os.path.join(HERE, "results"))
    args = ap.parse_args()
    all_probes = probes(args.out)
    names = args.only.split(",") if args.only else list(all_probes)
    os.makedirs(args.results, exist_ok=True)
    failed = []
    for name in names:
        cmd = all_probes[name]
        p = subprocess.run(cmd, capture_output=True, text=True, cwd=HERE)
        if p.returncode != 0:
            sys.stderr.write(p.stderr[-4000:])
            print(f"run.py: {name}: probe failed with exit {p.returncode}")
            failed.append(name)
            continue
        text = render(p.stdout.splitlines())
        with open(os.path.join(args.results, f"{name}.tsv"), "w", encoding="utf-8") as f:
            f.write(text)
        rows = sum(1 for l in text.splitlines() if not l.startswith("#")) - 1
        print(f"run.py: {name}: {rows} rows")
    if failed:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
