"""Replay every distinct recorded response to Playwright Chromium and write
browser/chromium.tsv.

    python3 browser/replay.py [--node node]

Needs Node with the `playwright` package resolvable (the sandbox's global
install, or `npm i playwright` next to replay.mjs) and permission to bind
127.0.0.1:80 and :443. Distinct = same request and the same recorded status
and CORS headers; Private Network Access requests are not replayed (Chromium's
handling depends on the address space, which a loopback replay cannot vary).
"""

import argparse
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import table  # noqa: E402

KEY_COLUMNS = ["status", "acao", "acac", "acam", "acah", "aceh", "acma", "acapn"]
CORS_HEADER_COLUMNS = ["acao", "acac", "acam", "acah", "aceh", "acma", "acapn"]
DUMMY = {"content-type": "application/json", "authorization": "Bearer x", "x-custom": "1"}
OUT_COLUMNS = ["request", "mode"] + KEY_COLUMNS + ["chromium", "preflight", "exposed", "page_status", "message"]


def replayable(row, cfg):
    req = table.REQUESTS[row["request"]]
    ok, _, _ = table.verdict(row, cfg)
    if ok is None:
        return False
    return "Access-Control-Request-Private-Network" not in req["headers"]


def key(row, cfg):
    req = table.REQUESTS[row["request"]]
    return (row["request"], table.credentials_mode(cfg, req)) + tuple(row[c] for c in KEY_COLUMNS)


def fetch_init(req, mode):
    h = req["headers"]
    init = {"credentials": "include" if mode == "include" else "omit", "headers": {}}
    if req["method"] == "OPTIONS":
        init["method"] = h["Access-Control-Request-Method"]
        for name in (h.get("Access-Control-Request-Headers") or "").split(","):
            name = name.strip()
            if name:
                init["headers"][name] = DUMMY[name]
    else:
        init["method"] = req["method"]
        for k, v in h.items():
            if k not in ("Origin", "Cookie"):
                init["headers"][k] = v
        if "body" in req:
            init["body"] = req["body"]
    return init


def distinct_cases():
    defs = table.config_defs()
    seen = {}
    for fw in table.FRAMEWORKS:
        path = os.path.join(table.HERE, "results", f"{fw}.tsv")
        if not os.path.exists(path):
            continue
        _, _, _, rows = table.load(path)
        for row in rows:
            cfg = defs[row["config"]]
            if replayable(row, cfg):
                seen.setdefault(key(row, cfg), (row, cfg))
    return [seen[k] for k in sorted(seen)]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--node", default="node")
    ap.add_argument("--tsv", default=os.path.join(HERE, "chromium.tsv"), help="where to write (default browser/chromium.tsv)")
    args = ap.parse_args()
    distinct = distinct_cases()
    cases = []
    for i, (row, cfg) in enumerate(distinct):
        req = table.REQUESTS[row["request"]]
        mode = table.credentials_mode(cfg, req)
        headers = []
        for col in CORS_HEADER_COLUMNS:
            vals = table.split_values(row[col])
            for v in vals or []:
                headers.append([table.COLUMN_HEADERS[col], v])
        cases.append({
            "i": i,
            "origin": req["headers"]["Origin"],
            "kind": "preflight" if req["method"] == "OPTIONS" else "actual",
            "fetch": fetch_init(req, mode),
            "status": int(row["status"]) if row["status"].isdigit() else "no-response",
            "headers": headers,
        })
    with tempfile.TemporaryDirectory() as tmp:
        inp, outp = os.path.join(tmp, "in.json"), os.path.join(tmp, "out.json")
        json.dump({"cases": cases}, open(inp, "w"))
        # Every host maps to 127.0.0.1 inside Chromium; an https_proxy in the
        # environment would still send https through the proxy.
        env = {k: v for k, v in os.environ.items() if k.lower() not in ("https_proxy", "http_proxy", "all_proxy")}
        subprocess.run([args.node, os.path.join(HERE, "replay.mjs"), inp, outp], check=True, env=env)
        out = json.load(open(outp))
    lines = [f"# chromium\t{out['chromium']}", "\t".join(OUT_COLUMNS)]
    for (row, cfg), res in zip(distinct, out["results"]):
        req = table.REQUESTS[row["request"]]
        mode = table.credentials_mode(cfg, req)
        msg = res.get("message", "")
        msg = msg.replace(f"https://api.example/c/{res['i']}", "<api>")
        exposed = "-"
        if res.get("ok") and req["method"] != "OPTIONS":
            exposed = "yes" if res.get("exposed") else "no"
        # For a preflight case the actual request is answered permissively, so
        # a block whose message does not mention the preflight happened after
        # the preflight passed (e.g. Node's HTTP parser rejects the lowercase
        # method "patch" with a bare 400).
        preflight = "-"
        if req["method"] == "OPTIONS":
            preflight = "passed" if res.get("ok") or (msg and "preflight" not in msg) else "failed"
        cells = [row["request"], mode] + [row[c] for c in KEY_COLUMNS] + [
            "ok" if res.get("ok") else "blocked", preflight, exposed, str(res.get("status", "-")), msg or "-"]
        lines.append("\t".join(c.replace("\t", " ") for c in cells))
    with open(args.tsv, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print(f"replay.py: {len(distinct)} distinct responses replayed to Chromium {out['chromium']}")


if __name__ == "__main__":
    main()
