"""Quick gate for research/corsguard/frameworks (`make verify`; offline, < 1 s).

Checks the committed files against each other; it does not run any framework
(that is `make oracle-drift`, which needs the pinned installs):

1. every results/<framework>.tsv names the pinned versions, lists every config
   of cases.json (plus its framework-specific extras) as code or n/a, and has
   exactly one row per expressible config x request, in order;
2. TABLE.md is what table.py builds from the results;
3. browser/chromium.tsv has a Chromium replay for every replayable row, and
   Chromium agrees with the computed Fetch-standard verdict, except for the
   one documented Chromium deviation (Authorization under
   Access-Control-Allow-Headers: *) which must still be what Chromium does.
"""

import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "browser"))
import replay  # noqa: E402
import table  # noqa: E402

PINNED = {
    "express": ["express 5.3.0", "cors 2.8.6"],
    "starlette": ["starlette 1.10.0"],
    "fastapi": ["fastapi 0.166.0", "starlette 1.10.0"],
    "flask": ["flask 3.1.3", "flask-cors 6.0.5"],
    "django": ["django 6.1.4", "django-cors-headers 4.9.0"],
    "go-rs-cors": ["github.com/rs/cors v1.11.1"],
    "spring": ["spring-boot 4.2.0", "spring-webmvc 7.1.0"],
    "nginx": ["nginx/1.24.0"],
}
CHROMIUM_DEVIATION = "(not covered by *; Chromium allows)"

errors = []


def err(msg):
    errors.append(msg)


def check_results():
    defs = table.config_defs()
    common = [c["id"] for c in table.CASES["configs"]]
    request_ids = [r["id"] for r in table.CASES["requests"]]
    total = 0
    for fw in table.FRAMEWORKS:
        path = os.path.join(HERE, "results", f"{fw}.tsv")
        if not os.path.exists(path):
            err(f"results/{fw}.tsv missing")
            continue
        meta, configs, na, rows = table.load(path)
        total += len(rows)
        if meta.get("framework") != fw:
            err(f"results/{fw}.tsv: framework line says {meta.get('framework')!r}")
        for pin in PINNED[fw]:
            if pin not in meta.get("versions", ""):
                err(f"results/{fw}.tsv: versions line lacks {pin!r}: {meta.get('versions')!r}")
        extras = [c["id"] for c in table.CASES["extra_configs"].get(fw, [])]
        expected = extras if fw == "nginx" else common + extras
        listed = list(configs) + list(na)
        if sorted(listed) != sorted(expected):
            err(f"results/{fw}.tsv: configs {sorted(listed)} != {sorted(expected)}")
        want = [(c, r) for c in expected if c not in na for r in request_ids]
        got = [(row["config"], row["request"]) for row in rows]
        if got != want:
            err(f"results/{fw}.tsv: rows are not one per config x request in cases.json order")
        for row in rows:
            if row["config"] not in defs:
                err(f"results/{fw}.tsv: unknown config {row['config']}")
            if not (row["status"].isdigit() or row["status"].startswith("error: ")):
                err(f"results/{fw}.tsv: bad status {row['status']!r}")
            if row["handler"] not in ("hit", "-"):
                err(f"results/{fw}.tsv: bad handler cell {row['handler']!r}")
    return total


def check_table():
    text = table.build()
    path = os.path.join(HERE, "TABLE.md")
    if not os.path.exists(path) or open(path, encoding="utf-8").read() != text:
        err("TABLE.md is stale: run python3 table.py")


def check_chromium():
    path = os.path.join(HERE, "browser", "chromium.tsv")
    lines = open(path, encoding="utf-8").read().splitlines()
    if not lines[0].startswith("# chromium\t"):
        err("browser/chromium.tsv: first line must name the Chromium version")
    cols = lines[1].split("\t")
    if cols != replay.OUT_COLUMNS:
        err(f"browser/chromium.tsv: columns {cols} != {replay.OUT_COLUMNS}")
        return 0, 0, 0
    observed = {}
    for line in lines[2:]:
        c = dict(zip(cols, line.split("\t")))
        observed[(c["request"], c["mode"]) + tuple(c[k] for k in replay.KEY_COLUMNS)] = c
    defs = table.config_defs()
    rows_checked = deviations = 0
    distinct = set()
    for fw in table.FRAMEWORKS:
        _, _, _, rows = table.load(os.path.join(HERE, "results", f"{fw}.tsv"))
        for row in rows:
            cfg = defs[row["config"]]
            if not replay.replayable(row, cfg):
                continue
            k = replay.key(row, cfg)
            c = observed.get(k)
            if c is None:
                err(f"browser/chromium.tsv: no replay for {fw} {row['config']} {row['request']}")
                continue
            distinct.add(k)
            rows_checked += 1
            ok, reason, exposed = table.verdict(row, cfg)
            is_preflight = table.REQUESTS[row["request"]]["method"] == "OPTIONS"
            chromium_ok = c["preflight"] == "passed" if is_preflight else c["chromium"] == "ok"
            where = f"{fw} {row['config']} {row['request']}"
            if reason.endswith(CHROMIUM_DEVIATION):
                if not chromium_ok:
                    err(f"{where}: Chromium now blocks Authorization under '*'; drop the deviation note in table.py")
                deviations += 1
                continue
            if chromium_ok != ok:
                err(f"{where}: computed {'ok' if ok else 'blocked: ' + reason}, Chromium {c['chromium']} {c['message']}")
            elif ok and not is_preflight and (c["exposed"] == "yes") != exposed:
                err(f"{where}: X-Total-Count exposure computed {exposed}, Chromium {c['exposed']}")
    if len(distinct) != len(observed):
        err(f"browser/chromium.tsv: {len(observed) - len(distinct)} replayed responses no longer occur in results/ (re-run browser/replay.py)")
    return rows_checked, len(distinct), deviations


def main():
    total = check_results()
    check_table()
    checked, distinct, deviations = check_chromium()
    for e in errors:
        print("check.py: " + e)
    if errors:
        print(f"check.py: FAIL ({len(errors)} problems)")
        raise SystemExit(1)
    print(f"check.py: {total} recorded rows across {len(table.FRAMEWORKS)} frameworks; TABLE.md current; "
          f"{checked} browser rows ({distinct} distinct responses) agree with Chromium, "
          f"{deviations} of them on the known Authorization-under-* deviation")
    print("check.py: PASS")


if __name__ == "__main__":
    main()
