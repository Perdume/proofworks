"""Run yamlguard and the three pinned oracles over many YAML texts.

Verdicts: "err" (rejected), "crash" (the parser itself failed: a JavaScript
exception in the reference parser, a signal), "timeout", or "ok:<hash>" where
<hash> is FNV-1a 64 of the yaml-test-suite event text (lines joined with
"\\n", no trailing newline). tests/differential.rs computes the same hash.
"""
import os
import shutil
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
ORACLES = os.path.join(HERE, "..", "oracles")


def fnv64(text):
    h = 0xCBF29CE484222325
    for b in text.encode("utf-8"):
        h ^= b
        h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def ok(events):
    return "ok:" + fnv64(events.strip("\n"))


def _batch(cmd, paths, env=None):
    r = subprocess.run(cmd, input=("\n".join(paths) + "\n").encode(), capture_output=True, env=env, timeout=3600)
    if r.returncode != 0:
        raise SystemExit(f"oracle failed: {' '.join(cmd)}\n{r.stderr.decode()[-2000:]}")
    res, cur = {}, None
    for line in r.stdout.decode("utf-8").split("\n"):
        if line.startswith("### "):
            cur = line[4:]
            res[cur] = []
        elif cur is not None and line != "":
            res[cur].append(line)
    out = {}
    for p in paths:
        v = res.get(p)
        if v is None:
            raise SystemExit(f"oracle produced no output for {p}")
        if v == ["ERROR"]:
            out[p] = "err"
        elif len(v) == 1 and v[0].startswith("CRASH"):
            out[p] = "crash"
        else:
            out[p] = ok("\n".join(v))
    return out


def _one(cmd):
    try:
        r = subprocess.run(cmd, capture_output=True, timeout=30)
    except subprocess.TimeoutExpired:
        return "timeout"
    if r.returncode < 0:
        return "crash"
    if r.returncode != 0:
        return "err"
    return ok(r.stdout.decode("utf-8"))


def run_all(texts, yamlguard):
    """Verdicts {name: [verdict per text]} for yamlguard (None when the
    yamlguard binary is None), ref, fy, js."""
    tmp = tempfile.mkdtemp(prefix="yamlguard-diff-")
    try:
        paths = []
        for i, t in enumerate(texts):
            p = os.path.join(tmp, f"{i}.yaml")
            with open(p, "w", encoding="utf-8", newline="") as f:
                f.write(t)
            paths.append(p)
        node_modules = os.path.join(ORACLES, "node", "node_modules")
        env = dict(os.environ, NODE_PATH=node_modules)
        ref = _batch(["node", os.path.join(ORACLES, "ref_batch.js"), os.path.join(ORACLES, "ref", "parser-1.2", "javascript")], paths, env)
        js = _batch(["node", os.path.join(ORACLES, "js_batch.js"), node_modules], paths)
        fy_tool = os.path.join(ORACLES, "bin", "fy-tool")
        with ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as ex:
            fy = list(ex.map(lambda p: _one([fy_tool, "--json", "no", "--testsuite", p]), paths))
            yg = list(ex.map(lambda p: _one([yamlguard, "events", p]), paths)) if yamlguard else None
        return {"yamlguard": yg, "ref": [ref[p] for p in paths], "fy": fy, "js": [js[p] for p in paths]}
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
