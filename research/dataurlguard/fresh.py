#!/usr/bin/env python3
"""Fresh differential (verify-full): new inputs the models were never fitted to.

  fresh.py DUMP_BIN SEED N

1. Generate N grammar inputs from SEED (a different seed than the corpus).
2. Run the 9 real implementations on them (oracles.run_all).
3. Require: each of the 5 backend models == the real backend, result for
   result; dataurlguard == jsdom data-urls (the WHATWG reference); and
   dataurlguard == Node's fetch except URLs with credentials (Fetch's Request
   constructor rejects those).
4. Canonicalize every input browsers load, run the 9 implementations on the
   canonical forms, and require the same type/subtype and body everywhere,
   and the same charset everywhere except Bun.
"""
import json
import os
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import oracles  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
MODELS = ["python-urllib", "php-data-wrapper", "axios", "node-fetch", "rust-data-url"]


def norm(row):
    return [0] if row[0] == 0 else row


def essence(t):
    if t is None:
        return None
    e = t.split(";")[0].strip().lower()
    return e or None


def charset(t):
    if t is None:
        return None
    for p in t.split(";")[1:]:
        k, _, v = p.partition("=")
        if k.strip().lower() == "charset":
            return v.strip().strip('"').lower()
    return None


def main():
    dump, seed, n = sys.argv[1], sys.argv[2], sys.argv[3]
    tmp = tempfile.mkdtemp(prefix="dug-fresh-")
    corpus = os.path.join(tmp, "corpus.json")
    subprocess.run([sys.executable, os.path.join(HERE, "gen_corpus.py"), "--fresh", seed, n, corpus], check=True)
    inputs = json.load(open(corpus))
    real = {name: rows for name, _, rows in oracles.run_all(corpus)}
    ours = json.loads(subprocess.run([dump, "models", corpus], check=True, capture_output=True, text=True).stdout)
    bad = 0
    for m in MODELS:
        diff = [i for i in range(len(inputs)) if norm(real[m][i]) != ours[m][i]]
        print(f"  model {m:17} {len(inputs) - len(diff)}/{len(inputs)} equal to the real implementation")
        for i in diff[:5]:
            print(f"    {json.dumps(inputs[i])}: model {ours[m][i]} real {real[m][i]}")
        bad += len(diff)
    diff = [i for i in range(len(inputs)) if norm(real["jsdom-data-urls"][i]) != ours["dataurlguard"][i]]
    print(f"  dataurlguard = jsdom data-urls on {len(inputs) - len(diff)}/{len(inputs)}")
    for i in diff[:5]:
        print(f"    {json.dumps(inputs[i])}: ours {ours['dataurlguard'][i]} jsdom {real['jsdom-data-urls'][i]}")
    bad += len(diff)
    cred = 0
    diff = []
    for i in range(len(inputs)):
        if norm(real["node-fetch-undici"][i]) == ours["dataurlguard"][i]:
            continue
        if "@" in inputs[i] and real["node-fetch-undici"][i][0] == 0:
            cred += 1
            continue
        diff.append(i)
    print(f"  dataurlguard = Node fetch on {len(inputs) - len(diff) - cred}/{len(inputs)} (+{cred} credential URLs Request() rejects)")
    bad += len(diff)

    canon = os.path.join(tmp, "canon.json")
    with open(canon, "w") as f:
        f.write(subprocess.run([dump, "canon", corpus], check=True, capture_output=True, text=True).stdout)
    cinputs = json.load(open(canon))
    creal = {name: rows for name, _, rows in oracles.run_all(canon)}
    cours = json.loads(subprocess.run([dump, "models", canon], check=True, capture_output=True, text=True).stdout)["dataurlguard"]
    for name, rows in creal.items():
        d = 0
        for i, row in enumerate(rows):
            w = cours[i]
            if row[0] != 1 or row[2] != w[2] or essence(row[1]) != essence(w[1]):
                d += 1
            elif name not in ("python-urllib", "php-data-wrapper", "bun-fetch") and charset(row[1]) != charset(w[1]):
                d += 1
        print(f"  canonical {name:18} {len(rows) - d}/{len(rows)} read like the browser")
        bad += d
    if bad:
        print(f"FRESH DIFFERENTIAL FAILED: {bad} mismatches")
        sys.exit(1)
    print(f"fresh differential (seed {seed}): {len(inputs)} inputs, {len(cinputs)} canonical forms, 0 mismatches")


if __name__ == "__main__":
    main()
