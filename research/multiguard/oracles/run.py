#!/usr/bin/env python3
"""Run every multiguard oracle over a case file and print / record their views.

  run.py CASES.tsv [--only a,b] [--raw OUT.tsv] [--write RECORD.tsv]

CASES.tsv: `id \\t content-type hex \\t body hex` per line (the Rust generator
`cargo run -p multiguard --example corpus -- export` writes it).

A view is what one parser hands the application:
  E:<why>                      refused (an exception / error return)
  L:<part>|<part>|...          ordered list of parts
  M:<entry>|<entry>|...        name maps: fields sorted by name, then files sorted by
                               name, values of one name in body order
  part / entry = n=<hex name>;f=<hex filename or ->;t=<hex content-type or ->;d=<hex data>

`--write` stores, per case, the digest of each oracle's normalized view (see
norm()) grouped by equal digests: `case-id \\t D1=o1,o2 D2=o3 E=o4`.
"""
import argparse
import concurrent.futures as cf
import hashlib
import os
import socket
import subprocess
import sys
import time
import http.client

HERE = os.path.dirname(os.path.abspath(__file__))
O = os.environ.get("MG_ORACLES", "/tmp/mg-oracles")
PY = f"{O}/py/bin/python3"

# name -> (command, view kind). Order is the record's column order.
ORACLES = {
    "go-reader": ([f"{O}/bin/go-oracle", "reader"], "L"),
    "go-form": ([f"{O}/bin/go-oracle", "form"], "M"),
    "starlette": ([PY, f"{HERE}/python/oracle.py", "starlette"], "L"),
    "werkzeug": ([PY, f"{HERE}/python/oracle.py", "werkzeug"], "M"),
    "django": ([PY, f"{HERE}/python/oracle.py", "django"], "M"),
    "busboy": (["node", f"{HERE}/node/oracle.js", "busboy"], "L"),
    "formidable": (["node", f"{HERE}/node/oracle.js", "formidable"], "M"),
    "undici": (["node", f"{HERE}/node/oracle.js", "undici"], "L"),
    "multer": ([f"{O}/bin/mg-oracle-multer"], "L"),
    "rack": (["ruby", f"{HERE}/ruby/oracle.rb"], "M"),
    "php": (None, "M"),
}


def run_pipe(name, cmd, lines, shards=1):
    """Feed lines to `shards` copies of cmd; return {id: view}."""
    env = dict(os.environ, GEM_HOME=f"{O}/gems", GEM_PATH=f"{O}/gems",
               NODE_PATH=f"{HERE}/node/node_modules")
    chunks = [lines[i::shards] for i in range(shards)]

    def one(chunk):
        p = subprocess.run(cmd, input="".join(chunk).encode(), capture_output=True, env=env)
        if p.returncode != 0 and not p.stdout:
            sys.exit(f"{name} failed: {p.stderr.decode()[-2000:]}")
        out = {}
        for ln in p.stdout.decode().splitlines():
            cid, _, v = ln.partition("\t")
            out[cid] = v
        return out

    res = {}
    with cf.ThreadPoolExecutor(shards) as ex:
        for part in ex.map(one, chunks):
            res.update(part)
    missing = [ln.split("\t", 1)[0] for ln in lines if ln.split("\t", 1)[0] not in res]
    if missing:
        sys.exit(f"{name}: no answer for {len(missing)} cases, e.g. {missing[:3]}")
    return res


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def run_php(lines, shards=4):
    ini = ["-d", "file_uploads=1", "-d", "upload_max_filesize=64M", "-d", "post_max_size=64M",
           "-d", "max_file_uploads=10000", "-d", "max_input_vars=100000", "-d", "display_errors=0",
           "-d", "log_errors=0", "-d", "enable_post_data_reading=1", "-d", "max_multipart_body_parts=-1"]
    ports, procs = [], []
    for _ in range(shards):
        port = free_port()
        procs.append(subprocess.Popen(["php", *ini, "-S", f"127.0.0.1:{port}", f"{HERE}/php/router.php"],
                                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                      env=dict(os.environ, PHP_CLI_SERVER_WORKERS="1")))
        ports.append(port)
    for port in ports:
        for _ in range(100):
            try:
                socket.create_connection(("127.0.0.1", port), timeout=0.2).close()
                break
            except OSError:
                time.sleep(0.05)

    def one(args):
        port, chunk = args
        out = {}
        for ln in chunk:
            cid, cth, bh = ln.rstrip("\n").split("\t")
            ct, body = bytes.fromhex(cth), bytes.fromhex(bh)
            # Raw request: http.client would refuse some content-type bytes.
            req = (b"POST / HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Type: " + ct +
                   b"\r\nContent-Length: " + str(len(body)).encode() + b"\r\n\r\n" + body)
            for attempt in range(5):
                try:
                    s = socket.create_connection(("127.0.0.1", port), timeout=10)
                    s.sendall(req)
                    resp = b""
                    while True:
                        b = s.recv(65536)
                        if not b:
                            break
                        resp += b
                    s.close()
                    break
                except OSError:
                    time.sleep(0.1)
            head, _, payload = resp.partition(b"\r\n\r\n")
            status = head.split(b" ", 2)[1] if head else b"000"
            out[cid] = payload.decode() if status == b"200" else f"E:http-{status.decode()}"
        return out

    res = {}
    try:
        with cf.ThreadPoolExecutor(shards) as ex:
            for part in ex.map(one, zip(ports, [lines[i::shards] for i in range(shards)])):
                res.update(part)
    finally:
        for p in procs:
            p.kill()
    return res


def run_all(lines, only=None):
    views = {}
    jobs = {}
    with cf.ThreadPoolExecutor(len(ORACLES)) as ex:
        for name, (cmd, _) in ORACLES.items():
            if only and name not in only:
                continue
            if name == "php":
                jobs[name] = ex.submit(run_php, lines)
            else:
                shards = 4 if name in ("starlette", "werkzeug", "django", "rack", "formidable") else 2
                jobs[name] = ex.submit(run_pipe, name, cmd, lines, shards)
        for name, j in jobs.items():
            views[name] = j.result()
    return views


def norm_t(t):
    """A file part's content type, compared as its lowercased essence; absent,
    empty and text/plain (the default busboy and undici report) are one value."""
    if t == "-":
        return "-"
    e = bytes.fromhex(t).decode("latin-1").split(";")[0].strip().lower()
    return "-" if e in ("", "text/plain") else e.encode("latin-1").hex()


def norm(view):
    """Normalize one view to the comparable form: E for any refusal; the
    content type only for files (see norm_t)."""
    if view.startswith("E:"):
        return "E"
    kind, _, body = view.partition(":")
    if not body:
        return kind + ":"
    out = []
    for ent in body.split("|"):
        f = dict(x.split("=", 1) for x in ent.split(";"))
        t = norm_t(f["t"]) if f["f"] != "-" else "-"
        out.append(f"n={f['n']};f={f['f']};t={t};d={f['d']}")
    return kind + ":" + "|".join(out)


def digest(s):
    """FNV-1a 64 of the normalized view (tests/common/view.rs computes the same)."""
    if s == "E":
        return "E"
    h = 0xCBF29CE484222325
    for c in s.encode():
        h = ((h ^ c) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("cases")
    ap.add_argument("--only")
    ap.add_argument("--raw")
    ap.add_argument("--write")
    a = ap.parse_args()
    lines = [ln if ln.endswith("\n") else ln + "\n" for ln in open(a.cases) if ln.strip()]
    only = set(a.only.split(",")) if a.only else None
    t0 = time.time()
    views = run_all(lines, only)
    names = [n for n in ORACLES if n in views]
    print(f"{len(lines)} cases x {len(names)} oracles in {time.time() - t0:.1f}s", file=sys.stderr)
    if a.raw:
        with open(a.raw, "w") as f:
            for ln in lines:
                cid = ln.split("\t", 1)[0]
                for n in names:
                    f.write(f"{cid}\t{n}\t{views[n][cid]}\n")
    if a.write:
        with open(a.write, "w") as f:
            for ln in lines:
                cid = ln.split("\t", 1)[0]
                groups = {}
                for n in names:
                    d = digest(norm(views[n][cid]))
                    groups.setdefault(d, []).append(n)
                f.write(cid + "\t" + " ".join(f"{d}={','.join(ns)}" for d, ns in groups.items()) + "\n")


if __name__ == "__main__":
    main()
