"""Run every real email address parser on a corpus.

    python3 -I run.py --oracles /tmp/emailguard-oracles --corpus corpus.hex --out DIR [MODEL...]

corpus.hex has one UTF-8 address per line, hex encoded. Writes DIR/<model>.jsonl,
one line per corpus line: {"a": "<hex of the address the library yields>"} or
{"r": 1, ...} for a rejection.
"""
import argparse
import concurrent.futures
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
MODELS = ["python", "python-legacy", "email-validator", "django", "go", "validator-js", "php", "php-unicode",
          "jakarta", "jakarta-validate", "ruby", "chromium"]


def command(model, o):
    env = dict(os.environ)
    if model in ("python", "python-legacy", "email-validator", "django"):
        return [str(o / "venv/bin/python"), "-I", str(HERE / "py_oracles.py"), model], env
    if model == "go":
        return [str(o / "go-oracle")], env
    if model == "validator-js":
        return ["node", str(o / "node/run.js")], env
    if model in ("php", "php-unicode"):
        return ["php", "-n", "-d", "pcre.jit=1", str(HERE / "php/run.php"), model], env
    if model.startswith("jakarta"):
        jar = next((o / "jakarta").glob("jakarta.mail-api-*.jar"))
        return ["java", "-cp", f"{o / 'jakarta'}:{jar}", "Oracle", model], env
    if model == "ruby":
        return ["ruby", str(HERE / "ruby/run.rb")], env
    if model == "chromium":
        return ["node", str(HERE / "chromium/run.js")], env
    raise SystemExit(model)


def run(model, o, corpus, out):
    cmd, env = command(model, o)
    with open(corpus, "rb") as fin, open(out / f"{model}.jsonl", "wb") as fout:
        p = subprocess.run(cmd, stdin=fin, stdout=fout, stderr=subprocess.PIPE, env=env)
    if p.returncode != 0:
        sys.stderr.write(p.stderr.decode(errors="replace")[-2000:])
        raise SystemExit(f"{model}: exit {p.returncode}")
    n_in = sum(1 for _ in open(corpus, "rb"))
    n_out = sum(1 for _ in open(out / f"{model}.jsonl", "rb"))
    if n_in != n_out:
        raise SystemExit(f"{model}: {n_out} results for {n_in} corpus lines")
    return model


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--oracles", default="/tmp/emailguard-oracles")
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("models", nargs="*")
    a = ap.parse_args()
    o = Path(a.oracles)
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    models = a.models or MODELS
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        for m in ex.map(lambda m: run(m, o, a.corpus, out), models):
            print(f"{m}: done", file=sys.stderr)


if __name__ == "__main__":
    main()
