#!/usr/bin/env python3
"""Compare the Rust models with the recorded real readers, document by document.

    python3 compare.py FULL.jsonl [DIALECT...] [--show N]

FULL.jsonl is written by `record.py --full`. For each dialect, the model (the `models`
example) reads every document and the first N mismatches are printed, shortest documents
first, with what the real reader and the model returned (long results abbreviated).
Everything is streamed, one document at a time.
"""
import json, os, subprocess, sys, tempfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import run

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))


def brief(r):
    rows = r["rows"]
    s = json.dumps(rows[:4], ensure_ascii=False)
    if len(rows) > 4:
        s += f" ... ({len(rows)} rows) ... " + json.dumps(rows[-2:], ensure_ascii=False)
    return s + (f"  ERR {r['err']}" if r["err"] else "")


def main():
    argv = sys.argv[1:]
    show = 8
    if "--show" in argv:
        k = argv.index("--show")
        show = int(argv[k + 1])
        del argv[k:k + 2]
    full, dialects = argv[0], argv[1:] or run.ORACLES
    exe = os.path.join(ROOT, "target/release/examples/models")
    # The framed documents, written once.
    stream = tempfile.NamedTemporaryFile(delete=False)
    with open(full) as f:
        for line in f:
            d = json.loads(line)["doc"].encode("utf-8")
            stream.write(b"%d\n" % len(d) + d)
    stream.close()
    total_bad = 0
    for d in dialects:
        bad = []
        with open(stream.name, "rb") as inp, open(full) as f:
            p = subprocess.Popen([exe, d], stdin=inp, stdout=subprocess.PIPE)
            for n, line in enumerate(f):
                got = json.loads(p.stdout.readline())
                rec = json.loads(line)
                if got != rec[d]:
                    bad.append((len(rec["doc"]), n, rec["case"], rec["doc"], brief(rec[d]), brief(got)))
                    bad.sort()
                    del bad[show:]
                    total_bad += 1
            p.wait()
        print(f"{d}: {len(bad)} mismatches shown")
        for _, _, case, doc, real, model in bad:
            print(f"   {case:14} {doc!r}")
            print(f"      real : {real}")
            print(f"      model: {model}")
    os.unlink(stream.name)
    print(f"total mismatches: {total_bad}")
    sys.exit(1 if total_bad else 0)


if __name__ == "__main__":
    main()
