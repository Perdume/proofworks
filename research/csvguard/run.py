#!/usr/bin/env python3
"""Run the csvguard oracles (real CSV parsers) over CSV documents.

    python3 run.py FILE...             # one JSON line per file with every oracle's result
    python3 run.py -e 'a,"b\\r\\nc"\\n'  # documents given as Python string literals
    import run; run.run_all(docs)      # docs: list of bytes -> {oracle: [result, ...]}

A result is {"rows": [[field, ...], ...], "err": null | kind}. Build the oracles first
with oracles/build.sh.
"""
import ast, concurrent.futures as cf, json, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
O = os.path.join(HERE, "oracles")
ORACLES = ["python", "pandas", "go", "rust", "papaparse", "csv-parse", "ruby", "php"]
CLEAN = {"PATH": "/usr/local/bin:/usr/bin:/bin:/usr/local/go/bin", "LANG": "C.UTF-8"}


def _node():
    return os.path.realpath(subprocess.check_output(["which", "node"], text=True).strip())


def _cmd(name):
    py = os.path.join(O, "python/oracle.py")
    return {
        "python": ["python3", "-I", py, "python"],
        "pandas": ["python3", "-I", py, "pandas"],
        "go": [os.path.join(O, "bin/csv-go")],
        "rust": [os.path.join(O, "bin/csv-rs")],
        "papaparse": [_node(), os.path.join(O, "node/oracle.js"), "papaparse"],
        "csv-parse": [_node(), os.path.join(O, "node/oracle.js"), "csv-parse"],
        "ruby": ["ruby", os.path.join(O, "ruby/oracle.rb")],
        "php": ["php", "-n", os.path.join(O, "php/oracle.php")],
    }[name]


def frame(docs):
    return b"".join(b"%d\n" % len(d) + d for d in docs)


def run_one(name, docs):
    env = dict(CLEAN)
    if name in ("python", "pandas"):
        env["HOME"] = os.environ.get("HOME", "/root")
    p = subprocess.run(_cmd(name), input=frame(docs), capture_output=True, env=env)
    lines = p.stdout.decode("utf-8").split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    if len(lines) != len(docs):
        raise RuntimeError(f"{name}: {len(lines)} results for {len(docs)} documents\n{p.stderr.decode()[-2000:]}")
    return [json.loads(l) for l in lines]


def run_all(docs, oracles=ORACLES, chunk=5000):
    jobs = []
    with cf.ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as ex:
        for name in oracles:
            for i in range(0, len(docs), chunk):
                jobs.append((name, i, ex.submit(run_one, name, docs[i:i + chunk])))
        res = {name: [None] * len(docs) for name in oracles}
        for name, i, f in jobs:
            r = f.result()
            res[name][i:i + len(r)] = r
    return res


def main():
    args = sys.argv[1:]
    if args and args[0] == "-e":
        docs = [ast.literal_eval("'" + a.replace("'", "\\'") + "'").encode("utf-8") for a in args[1:]]
        names = [repr(d) for d in docs]
    else:
        docs = [open(p, "rb").read() for p in args]
        names = args
    res = run_all(docs)
    for i, n in enumerate(names):
        print(n)
        for o in ORACLES:
            r = res[o][i]
            print(f"  {o:10} {json.dumps(r['rows'], ensure_ascii=False)}" + (f"  ERR {r['err']}" if r["err"] else ""))


if __name__ == "__main__":
    main()
