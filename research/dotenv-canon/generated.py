#!/usr/bin/env python3
"""Compare the Rust models with the six real loaders on freshly generated small files.

    python3 generated.py [--files 30000] [--seed 1] [--alphabet gentle|hostile] [--keep DIR]

The recorded corpus (record.py) is fixed; this is for shapes it does not hold. Two alphabets
of pieces are strung together at random: `gentle` (lone carriage returns, `export` with and
without a space, keys of digits, references) and `hostile` (those plus quotes, braces,
control characters and Unicode spaces). The models run through `cargo run --example models`.
Errors compare by kind (ok or error) plus, for dotenvy, the variables set before the error.

Node gets a second look. A variable whose name is an array index to JavaScript (`0`, `5`,
up to 4294967294) is put into the process environment by `--env-file` like any other, but
`process.env` does not hand it back, and oracles/node/oracle.js reads through `process.env`.
For every file where that is the whole difference, a fresh Node process loads the file and
its real environment is read from the diagnostic report: that must equal the model.

Build the oracles first with oracles/build.sh. Exit status 1 on any mismatch.
"""
import argparse, collections, json, os, random, subprocess, sys, tempfile

import run

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))

HOSTILE = ["\r", "\r", "\n", "\n", "=", "=", ":", " ", " ", "\t", "a", "A", "B", "0", "_", ".", "#", '"', "'", "$", "{", "}",
           "export", "export ", "\\", "-", "é", " ", "\u0085", "\x0b", "\x0c", "\r\n", "$A", "${A}", "${B}", "$B",
           "A=", "B=", "A=1\n", "x", "(", "[", "]", "+", "?", ":-", "﻿", "`", " ", "ª", "²"]
GENTLE = ["\r", "\r", "\n", "=", "=", ":", " ", "a", "A", "0", "_", ".", "export", "export ", "exportA", "$A", "${A}", " #",
          "é", "A=1", '"', "'"]

# What a fresh Node process has in its real environment after loading one file.
NODE_ENV = r"""
const before = new Set(Object.keys(process.report.getReport().environmentVariables));
process.loadEnvFile(process.argv[1]);
const env = process.report.getReport().environmentVariables;
const got = {}, seen = {};
for (const k of Object.keys(env).sort()) {
  if (!before.has(k)) { got[k] = env[k]; seen[k] = process.env[k] === undefined ? null : process.env[k]; }
}
console.log(JSON.stringify({report: got, process_env: seen}));
"""


def norm(r, o):
    if "ok" in r:
        return ("ok", r["ok"])
    return ("err", r.get("partial", {}) if o == "dotenvy" else {})


def is_index(k):
    """A canonical array index: 0 .. 2^32 - 2, no sign, no leading zero."""
    return k.isascii() and k.isdigit() and (k == "0" or k[0] != "0") and int(k) <= 4294967294


def node_environment(path):
    node = os.path.realpath(subprocess.check_output(["which", "node"], text=True).strip())
    p = subprocess.run([node, "-e", NODE_ENV, path], capture_output=True, text=True, env=run.CLEAN)
    return json.loads(p.stdout)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--files", type=int, default=30000)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--alphabet", choices=["gentle", "hostile"], default="gentle")
    ap.add_argument("--keep", help="write the files here (a new directory) and keep them")
    a = ap.parse_args()
    pieces = GENTLE if a.alphabet == "gentle" else HOSTILE
    rng = random.Random(a.seed)
    tmp = None
    if a.keep:
        os.makedirs(a.keep)
        d = a.keep
    else:
        tmp = tempfile.TemporaryDirectory()
        d = tmp.name
    paths = []
    for i in range(a.files):
        text = "".join(rng.choice(pieces) for _ in range(rng.randrange(22)))
        paths.append(os.path.join(d, "f%06d.env" % i))
        with open(paths[-1], "w", encoding="utf-8", newline="") as f:
            f.write(text)

    real = run.run_all(paths)
    p = subprocess.run(["cargo", "run", "-q", "--release", "-p", "dotenv-canon", "--example", "models"],
                       input="".join(x + "\n" for x in paths), capture_output=True, text=True, cwd=ROOT)
    if p.returncode:
        sys.exit(p.stderr)
    model = [json.loads(l) for l in p.stdout.split("\n") if l]
    assert len(model) == len(paths)

    bad = collections.Counter()
    errors = collections.Counter()
    index_names = []
    for i, m in enumerate(model):
        for o in run.ORACLES:
            r = real[o][i]
            if "ok" not in r:
                errors[o] += 1
            if norm(r, o) == norm(m[o], o):
                continue
            if o == "node" and "ok" in m[o] and norm(r, o) == ("ok", {k: v for k, v in m[o]["ok"].items() if not is_index(k)}):
                index_names.append(i)
                continue
            bad[o] += 1
            if bad[o] <= 3:
                body = open(paths[i], encoding="utf-8", newline="").read()
                print(f"--- {o} {body!r}\n  real  {norm(r, o)}\n  model {norm(m[o], o)}")
    for o in run.ORACLES:
        print(f"{o:9s} mismatches {bad[o]:6d} / {len(paths)}  (real loader errors: {errors[o]})")

    same = hidden = 0
    for i in index_names:
        want = model[i]["node"]["ok"]
        got = node_environment(paths[i])
        if got["report"] == want:
            same += 1
        else:
            bad["node"] += 1
            print(f"--- node environment {open(paths[i], encoding='utf-8', newline='').read()!r}\n  real  {got['report']}\n  model {want}")
        if all((got["process_env"].get(k) is None) == is_index(k) for k in want):
            hidden += 1
    print(f"node: {len(index_names)} files with a variable named like an array index: the real environment "
          f"equals the model in {same}; process.env hands back every other variable and none of those in {hidden}")
    sys.exit(1 if sum(bad.values()) else 0)


if __name__ == "__main__":
    main()
