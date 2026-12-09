#!/usr/bin/env python3
"""Run the six dotenv-canon oracles over .env files.

    python3 run.py FILE...            # print one JSON line per file with every oracle's result
    import run; run.run_all(paths)    # -> {oracle: [result, ...]}

A result is {"ok": {key: value}} or {"err": kind} (dotenvy adds "partial": {...}).
Every oracle runs in a clean environment (only PATH and what the runtime needs), so
variable references that the file does not define resolve to nothing.
Build the oracles first with oracles/build.sh.
"""
import concurrent.futures as cf, json, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
O = os.path.join(HERE, "oracles")
ORACLES = ["python", "npm", "node", "godotenv", "compose", "dotenvy"]
CLEAN = {"PATH": "/usr/local/bin:/usr/bin:/bin"}


def _cmd(name):
    node = os.path.join(os.path.dirname(os.path.realpath(subprocess.check_output(["which", "node"], text=True).strip())), "node")
    return {
        "python": (["python3", "-I", os.path.join(O, "python/oracle.py")], {"PYTHONPATH": os.path.join(O, "python/lib")}),
        "npm": ([node, os.path.join(O, "node/oracle.js"), "npm"], {}),
        "node": ([node, os.path.join(O, "node/oracle.js"), "node"], {}),
        "godotenv": ([os.path.join(O, "bin/env-go"), "godotenv"], {}),
        "compose": ([os.path.join(O, "bin/env-go"), "compose"], {}),
        "dotenvy": ([os.path.join(O, "bin/env-rs")], {}),
    }[name]


def run_one(name, paths):
    cmd, extra = _cmd(name)
    env = dict(CLEAN, **extra)
    if name == "python":
        # python3 -I ignores PYTHONPATH; put the pinned install on sys.path explicitly.
        cmd = ["python3", "-I", "-c", "import sys; sys.path.insert(0, %r); sys.argv=[%r]; exec(open(%r).read())"
               % (extra["PYTHONPATH"], cmd[2], cmd[2])]
    p = subprocess.run(cmd, input="".join(x + "\n" for x in paths), capture_output=True, text=True, env=env)
    lines = p.stdout.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    if len(lines) != len(paths):
        raise RuntimeError(f"{name}: {len(lines)} results for {len(paths)} files\n{p.stderr[-2000:]}")
    return [json.loads(l) for l in lines]


def run_all(paths, oracles=ORACLES, chunk=4000):
    jobs = []
    with cf.ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as ex:
        for name in oracles:
            for i in range(0, len(paths), chunk):
                jobs.append((name, i, ex.submit(run_one, name, paths[i:i + chunk])))
        res = {name: [None] * len(paths) for name in oracles}
        for name, i, f in jobs:
            r = f.result()
            res[name][i:i + len(r)] = r
    return res


if __name__ == "__main__":
    paths = sys.argv[1:]
    res = run_all(paths)
    for i, p in enumerate(paths):
        print(json.dumps({"file": p, **{o: res[o][i] for o in ORACLES}}, ensure_ascii=False))
