"""Shared logic for research/corsguard/frameworks: TSV columns, the browser
verdict (Fetch standard CORS check and CORS-preflight fetch), and TABLE.md.

    python3 table.py            rewrite TABLE.md from results/*.tsv
    python3 table.py --check    exit 1 if TABLE.md is not what results/*.tsv give

The verdict is computed, not observed: it applies the Fetch standard's checks
(https://fetch.spec.whatwg.org/#cors-check and #cors-preflight-fetch, plus
Chrome's Private Network Access rule for the one PNA request) to the recorded
headers. browser/replay.mjs replays the recorded responses to Playwright
Chromium and checks that Chromium reaches the same verdict.
"""

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
CASES = json.load(open(os.path.join(HERE, "cases.json"), encoding="utf-8"))

COLUMNS = CASES["columns"]
COLUMN_HEADERS = CASES["column_headers"]
HEADER_COLUMNS = [c for c in COLUMNS if c in COLUMN_HEADERS]
FRAMEWORKS = ["express", "starlette", "fastapi", "flask", "django", "go-rs-cors", "spring", "nginx"]
SAFELISTED_METHODS = {"GET", "HEAD", "POST"}
NON_WILDCARD_REQUEST_HEADERS = {"authorization"}
REQUESTS = {r["id"]: r for r in CASES["requests"]}


def header_map(pairs):
    m = {}
    for k, v in pairs:
        m.setdefault(k.lower(), []).append(v)
    return m


def join_values(values):
    """TSV cell: '-' absent, '""' empty, ' | ' between repeated header lines."""
    if values is None:
        return "-"
    return " | ".join(v if v != "" else '""' for v in values)


def split_values(cell):
    if cell == "-":
        return None
    return ["" if v == '""' else v for v in cell.split(" | ")]


# ------------------------------------------------------------------ loading

def load(path):
    """results/<fw>.tsv -> (meta, configs {id: native|None}, na {id: reason}, rows [{col: cell}])."""
    meta, configs, na, rows = {}, {}, {}, []
    header = None
    for line in open(path, encoding="utf-8").read().splitlines():
        if line.startswith("# "):
            parts = line[2:].split("\t")
            if parts[0] in ("framework", "versions"):
                meta[parts[0]] = parts[1]
            elif parts[0] == "config":
                configs[parts[1]] = json.loads(parts[2])
            elif parts[0] == "n/a":
                na[parts[1]] = parts[2]
            continue
        cells = line.split("\t")
        if header is None:
            header = cells
            if header != COLUMNS:
                raise ValueError(f"{path}: columns {header} != {COLUMNS}")
            continue
        if len(cells) != len(COLUMNS):
            raise ValueError(f"{path}: {len(cells)} cells in {line!r}")
        rows.append(dict(zip(COLUMNS, cells)))
    return meta, configs, na, rows


def config_defs():
    defs = {c["id"]: c for c in CASES["configs"]}
    for extra in CASES["extra_configs"].values():
        for c in extra:
            defs[c["id"]] = c
    return defs


# ------------------------------------------------------------------ verdict

def list_values(cell):
    """Fetch 'extract header list values': split the combined value on commas, trim."""
    vals = split_values(cell)
    if vals is None:
        return []
    out = []
    for v in ", ".join(vals).split(","):
        v = v.strip(" \t")
        if v:
            out.append(v)
    return out


def credentials_mode(cfg, req):
    if "Cookie" in req["headers"]:
        return "include"
    if req["method"] == "OPTIONS" and cfg.get("credentials"):
        return "include"
    return "omit"


def cors_check(row, origin, mode):
    acao = split_values(row["acao"])
    if acao is None:
        return "no ACAO"
    combined = ", ".join(acao)
    if len(acao) > 1:
        return "ACAO repeated"
    if mode != "include" and combined == "*":
        return None
    if combined != origin:
        return "* with credentials" if combined == "*" else "ACAO mismatch"
    if mode != "include":
        return None
    acac = split_values(row["acac"])
    if acac is None or ", ".join(acac) != "true":
        return "no ACAC: true"
    return None


def verdict(row, cfg):
    """(ok: bool | None, reason: str, exposed: bool). ok None = not a browser CORS exchange."""
    req = REQUESTS[row["request"]]
    origin = req["headers"].get("Origin")
    status = row["status"]
    if origin is None:
        return None, "no Origin", False
    if req["method"] == "OPTIONS" and "Access-Control-Request-Method" not in req["headers"]:
        return None, "not a preflight", False
    if not status.isdigit():
        return False, "no response", False
    mode = credentials_mode(cfg, req)
    if req["method"] == "OPTIONS":
        if not 200 <= int(status) <= 299:
            return False, f"preflight {status}", False
        bad = cors_check(row, origin, mode)
        if bad:
            return False, bad, False
        method = req["headers"]["Access-Control-Request-Method"]
        methods = list_values(row["acam"])
        if method not in methods and method not in SAFELISTED_METHODS and (mode == "include" or "*" not in methods):
            if method.upper() in methods:
                return False, f"method {method} (case)", False
            if "*" in methods:
                return False, f"method {method} (* with credentials)", False
            return False, f"method {method}", False
        names = [h.lower() for h in list_values(row["acah"])]
        for h in list_values(_cell(req["headers"].get("Access-Control-Request-Headers"))):
            h = h.lower()
            if h in names:
                continue
            if h in NON_WILDCARD_REQUEST_HEADERS and "*" in names and mode != "include":
                return False, f"header {h} (not covered by *; Chromium allows)", False
            if mode == "include" or "*" not in names:
                return False, f"header {h}" + (" (* with credentials)" if "*" in names else ""), False
        if req["headers"].get("Access-Control-Request-Private-Network") == "true":
            if ", ".join(split_values(row["acapn"]) or []) != "true":
                return False, "no Allow-Private-Network: true", False
        return True, "", False
    bad = cors_check(row, origin, mode)
    if bad:
        return False, bad, False
    exposed_names = [h.lower() for h in list_values(row["aceh"])]
    exposed = "x-total-count" in exposed_names or (mode != "include" and "*" in exposed_names)
    return True, "", exposed


def _cell(v):
    return "-" if v is None else v


def cell(row, cfg):
    ok, reason, exposed = verdict(row, cfg)
    status = row["status"]
    if ok is None:
        return "·"
    req = REQUESTS[row["request"]]
    if not ok:
        if req["method"] != "OPTIONS" and status.isdigit() and status != "200":
            return f"✗ {reason} ({status})"
        return "✗ " + reason
    acao = ", ".join(split_values(row["acao"]) or [])
    kind = "*" if acao == "*" else "echo"
    out = "✓ " + kind
    if exposed:
        out += " +X"
    if req["method"] != "OPTIONS" and status != "200":
        out += f" ({status})"
    if req["method"] == "OPTIONS" and status != "204":
        out += f" ({status})"
    return out


# ------------------------------------------------------------------ TABLE.md

def md_escape(s):
    return s.replace("|", "\\|")


def build():
    defs = config_defs()
    data = {}
    for fw in FRAMEWORKS:
        path = os.path.join(HERE, "results", f"{fw}.tsv")
        if os.path.exists(path):
            data[fw] = load(path)
    out = []
    w = out.append
    w("# Framework CORS behaviour, measured")
    w("")
    w("Generated by `python3 table.py` from `results/*.tsv`; do not edit (`make verify` checks it).")
    w("What was run and how to read a TSV: [README.md](README.md). What it means: [FINDINGS.md](FINDINGS.md).")
    w("")
    w("Versions:")
    w("")
    for fw, (meta, _, _, _) in data.items():
        w(f"- **{fw}**: {meta.get('versions', '')}")
    w("")
    w("Each cell is the browser verdict for that request against that framework's recorded response,")
    w("computed with the Fetch standard's CORS check and CORS-preflight fetch (credentials mode `include`")
    w("for requests that carry a cookie and for preflights under a config that turns credentials on).")
    w("")
    w("| Cell | Meaning |")
    w("|---|---|")
    w("| `✓ *` / `✓ echo` | the browser lets JavaScript read the response; `Access-Control-Allow-Origin` was `*` / the request's origin |")
    w("| `+X` | `X-Total-Count` (a non-safelisted response header the handler sets) is readable too |")
    w("| `(500)`, `(200)` … | status the page sees, when it is not 200 (actual request) or 204 (preflight) |")
    w("| `✗ <reason>` | the browser blocks it: no or wrong `Access-Control-Allow-Origin`, `*` with credentials, a preflight status outside 200–299, a method or header the preflight did not allow, a repeated header |")
    w("| `·` | not a browser CORS exchange (no `Origin`, or `OPTIONS` without `Access-Control-Request-Method`) |")
    w("| `n/a` | the framework has no way to express that config |")
    w("")
    common = [c["id"] for c in CASES["configs"]]
    fws = [fw for fw in FRAMEWORKS if fw != "nginx" and fw in data]

    # Disagreements first.
    w("## Where frameworks disagree")
    w("")
    w("Rows where one framework lets the browser read the response and another blocks it, under the same abstract config.")
    w("")
    w("| config | request | " + " | ".join(fws) + " |")
    w("|---|---|" + "---|" * len(fws))
    for cid in common:
        for rq in CASES["requests"]:
            cells = []
            verdicts = set()
            for fw in fws:
                meta, configs, na, rows = data[fw]
                if cid in na:
                    cells.append("n/a")
                    continue
                row = next(r for r in rows if r["config"] == cid and r["request"] == rq["id"])
                cells.append(cell(row, defs[cid]))
                verdicts.add(verdict(row, defs[cid])[0])
            if len(verdicts) > 1:
                w(f"| {cid} | {rq['id']} | " + " | ".join(md_escape(c) for c in cells) + " |")
    w("")

    for cid in common:
        cfg = defs[cid]
        w(f"## {cid}")
        w("")
        w(md_escape(cfg["title"]) + ".")
        w("")
        w("<details><summary>Code per framework</summary>")
        w("")
        for fw in fws:
            meta, configs, na, rows = data[fw]
            if cid in na:
                w(f"- **{fw}**: n/a ({na[cid]})")
            else:
                w(f"- **{fw}**: `{configs[cid]}`")
        w("")
        w("</details>")
        w("")
        w("| request | " + " | ".join(fws) + " |")
        w("|---|" + "---|" * len(fws))
        for rq in CASES["requests"]:
            cells = []
            for fw in fws:
                meta, configs, na, rows = data[fw]
                if cid in na:
                    cells.append("n/a")
                    continue
                row = next(r for r in rows if r["config"] == cid and r["request"] == rq["id"])
                cells.append(cell(row, cfg))
            w(f"| {rq['id']} | " + " | ".join(md_escape(c) for c in cells) + " |")
        w("")

    for fw, extras in CASES["extra_configs"].items():
        if fw not in data:
            continue
        meta, configs, na, rows = data[fw]
        ids = [c["id"] for c in extras]
        w(f"## {fw}: framework-specific configs")
        w("")
        for c in extras:
            w(f"- `{c['id']}`: {md_escape(c['title'])}")
        w("")
        w("| request | " + " | ".join(ids) + " |")
        w("|---|" + "---|" * len(ids))
        for rq in CASES["requests"]:
            cells = []
            for cid in ids:
                row = next(r for r in rows if r["config"] == cid and r["request"] == rq["id"])
                cells.append(cell(row, defs[cid]))
            w(f"| {rq['id']} | " + " | ".join(md_escape(c) for c in cells) + " |")
        w("")
    return "\n".join(out)


def main():
    text = build()
    path = os.path.join(HERE, "TABLE.md")
    if "--check" in sys.argv:
        if not os.path.exists(path) or open(path, encoding="utf-8").read() != text:
            print("table.py: TABLE.md is stale; run python3 table.py")
            raise SystemExit(1)
        print("table.py: TABLE.md matches results/*.tsv")
        return
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    print(f"table.py: wrote TABLE.md ({text.count(chr(10))} lines)")


if __name__ == "__main__":
    main()
