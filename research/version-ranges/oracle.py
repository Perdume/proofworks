#!/usr/bin/env python3
"""Ask the real tools how they read version ranges, for the version-ranges skill.

Every claim the skill makes about npm, Cargo, pip / PEP 440 and Go comes from
running the tool itself here:

  npm    node-semver 7.8.6 (package-lock.json): parse, comparator form,
         satisfies, maxSatisfying
  Cargo  the cargo on PATH, resolving against a local registry: one crate per
         (range, candidate) pair decides "matches", one crate holding all
         candidates decides which version cargo locks
  pip    packaging 26.3 SpecifierSet (contains, filter) and pip 26.3 itself
         installing from a local index of fake wheels (requirements.txt, venv)
  Go     the go on PATH parsing go.mod require lines

usage:
  oracle.py            run every oracle, write results.json and LOG.txt, and
                       rewrite the generated tables in the skill's reference
  oracle.py --check    run every oracle and fail (exit 1) if results.json or a
                       generated table would change

Needs node 22 + npm, python3 with venv, cargo, go, and network access to
registry.npmjs.org and pypi.org (the first run only; caches live in
target/oracle-cache).
"""
import concurrent.futures
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
CACHE = os.path.join(ROOT, "target", "oracle-cache")
REFERENCE = os.path.join(ROOT, "skills", "version-ranges", "reference")


def read_cases():
    cases = []
    with open(os.path.join(HERE, "cases.tsv"), encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\n")
            if not line or line.startswith("#"):
                continue
            cid, rng, cands = line.split("\t")
            cases.append({"id": cid, "range": rng, "candidates": cands.split()})
    return cases


def sh(cmd, **kw):
    return subprocess.run(cmd, check=True, stdout=subprocess.PIPE, text=True, **kw).stdout


# --------------------------------------------------------------------- npm

def npm(cases, tmp):
    work = os.path.join(tmp, "npm")
    os.makedirs(work)
    for f in ("package.json", "package-lock.json", "npm.js"):
        shutil.copy(os.path.join(HERE, f), work)
    env = dict(os.environ, npm_config_cache=os.path.join(CACHE, "npm"), npm_config_update_notifier="false")
    subprocess.run(["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund", "--silent"],
                   cwd=work, env=env, check=True)
    path = os.path.join(tmp, "cases.json")
    out = sh(["node", "npm.js", path], cwd=work)
    res = {}
    for line in out.splitlines():
        r = json.loads(line)
        res[r.pop("id")] = r
    version = json.load(open(os.path.join(work, "node_modules", "semver", "package.json")))["version"]
    return res, {"node-semver": version, "node": sh(["node", "--version"]).strip()}


# --------------------------------------------------------------------- pip

def pip(cases, tmp):
    venv = os.path.join(CACHE, "venv-version-ranges")
    req = os.path.join(HERE, "requirements.txt")
    stamp = os.path.join(venv, "requirements.txt")
    if not (os.path.exists(stamp) and open(stamp).read() == open(req).read()):
        shutil.rmtree(venv, ignore_errors=True)
        subprocess.run([sys.executable, "-m", "venv", venv], check=True)
        subprocess.run([os.path.join(venv, "bin", "python"), "-m", "pip", "install", "--quiet",
                        "--disable-pip-version-check", "-r", req], check=True)
        shutil.copy(req, stamp)
    work = os.path.join(tmp, "pip")
    os.makedirs(work)
    out = sh([os.path.join(venv, "bin", "python"), "-I", os.path.join(HERE, "pip_probe.py"),
              os.path.join(tmp, "cases.json"), work])
    res, versions = {}, {}
    for line in out.splitlines():
        r = json.loads(line)
        if "versions" in r:
            versions = r["versions"]
        else:
            res[r.pop("id")] = r
    return res, versions


# ------------------------------------------------------------------- cargo

def cargo_index_path(name):
    if len(name) <= 2:
        return os.path.join(str(len(name)), name)
    if len(name) == 3:
        return os.path.join("3", name[0], name)
    return os.path.join(name[0:2], name[2:4], name)


def cargo_registry(reg, crates):
    """crates: {name: [versions]} -> a local-registry index (no .crate files:
    resolving only reads the index)."""
    for name, versions in crates.items():
        p = os.path.join(reg, "index", cargo_index_path(name))
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            for v in versions:
                f.write(json.dumps({"name": name, "vers": v, "deps": [], "cksum": "0" * 64,
                                    "features": {}, "yanked": False}) + "\n")


def toml_str(s):
    return json.dumps(s)  # a TOML basic string for the ASCII ranges used here


def cargo_resolve(home, app, dep, rng):
    """Lock one dependency `dep = rng`. Returns ("ok", version, warnings) |
    ("invalid", None, message) | ("none", None, message)."""
    os.makedirs(os.path.join(app, "src"), exist_ok=True)
    with open(os.path.join(app, "Cargo.toml"), "w") as f:
        f.write('[package]\nname = "app"\nversion = "0.0.0"\nedition = "2021"\n\n'
                f"[dependencies]\n{dep} = {toml_str(rng)}\n")
    open(os.path.join(app, "src", "lib.rs"), "w").close()
    lock = os.path.join(app, "Cargo.lock")
    if os.path.exists(lock):
        os.remove(lock)
    env = dict(os.environ, CARGO_HOME=home, CARGO_TERM_COLOR="never")
    proc = subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=app, env=env,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    err = proc.stderr
    warnings = [ln for ln in err.splitlines() if ln.startswith("warning:")]
    if proc.returncode == 0:
        m = re.search(r'name = "%s"\nversion = "([^"]+)"' % re.escape(dep), open(lock).read())
        return "ok", m.group(1), warnings
    if "failed to parse the version requirement" in err:
        cause = [ln.strip() for ln in err.splitlines() if ln.strip()][-1]
        return "invalid", None, [cause]
    if "failed to select a version" in err:
        m = re.search(r'failed to select a version for the requirement `%s = "([^"]*)"`' % re.escape(dep), err)
        return "none", None, ["shown as " + m.group(1)] if m else []
    raise SystemExit(f"cargo failed unexpectedly for {dep} = {rng!r}:\n{err}")


def cargo(cases, tmp):
    reg = os.path.join(tmp, "cargo-registry")
    crates, pair_jobs, pick_jobs = {}, [], []
    n = 0
    for c in cases:
        for v in c["candidates"]:
            name = f"vr{n:04d}"
            n += 1
            crates[name] = [v]
            pair_jobs.append((c["id"], v, name, c["range"]))
        name = f"vq{len(pick_jobs):04d}"
        crates[name] = list(c["candidates"])
        pick_jobs.append((c["id"], name, c["range"]))
    cargo_registry(reg, crates)
    workers = min(8, os.cpu_count() or 1)
    homes = []
    for i in range(workers):
        home = os.path.join(tmp, f"cargo-home-{i}")
        os.makedirs(home)
        with open(os.path.join(home, "config.toml"), "w") as f:
            f.write('[source.crates-io]\nreplace-with = "local"\n\n'
                    f"[source.local]\nlocal-registry = {toml_str(reg)}\n\n[net]\noffline = true\n")
        homes.append(home)
    jobs = [("pair",) + j for j in pair_jobs] + [("pick",) + j for j in pick_jobs]

    def run(i_job):
        i, job = i_job
        home = homes[i % workers]
        app = os.path.join(tmp, "cargo-apps", str(i))
        if job[0] == "pair":
            _, cid, v, name, rng = job
            return job, cargo_resolve(home, app, name, rng)
        _, cid, name, rng = job
        return job, cargo_resolve(home, app, name, rng)

    res = {c["id"]: {"valid": True, "matches": [], "pick": None, "messages": [], "shown_as": None}
           for c in cases}
    with concurrent.futures.ThreadPoolExecutor(workers) as ex:
        results = list(ex.map(run, enumerate(jobs)))
    for job, (status, version, msgs) in results:
        cid = job[1]
        r = res[cid]
        if status == "invalid":
            r["valid"] = False
        for m in msgs:
            if m.startswith("shown as "):
                r["shown_as"] = m[len("shown as "):]
            elif m not in r["messages"]:
                r["messages"].append(m)
        if job[0] == "pair" and status == "ok":
            r["matches"].append(job[2])
        if job[0] == "pick" and status == "ok":
            r["pick"] = version
    by_id = {c["id"]: c for c in cases}
    for cid, r in res.items():
        order = by_id[cid]["candidates"]
        r["matches"].sort(key=order.index)
    return res, {"cargo": sh(["cargo", "--version"]).strip()}


# ---------------------------------------------------------------------- go

GO_SPELLINGS = ["v1.2.3", "1.2.3", "v1.2", "v1.2.3-beta.1", "v1.2.3+build.5", ">=v1.2.3",
                "^v1.2.3", "v2.0.0", "v2.0.0+incompatible", "V1.2.3", "v01.2.3"]


def go(tmp):
    work = os.path.join(tmp, "go")
    os.makedirs(work)
    env = dict(os.environ, GOPROXY="off", GOFLAGS="-mod=mod", GOTOOLCHAIN="local",
               GOPATH=os.path.join(tmp, "gopath"), GOCACHE=os.path.join(CACHE, "go-build"))
    res = {}
    for v in GO_SPELLINGS:
        with open(os.path.join(work, "go.mod"), "w") as f:
            f.write(f"module example.com/app\n\ngo 1.22\n\nrequire example.com/m {v}\n")
        proc = subprocess.run(["go", "mod", "edit", "-json"], cwd=work, env=env,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if proc.returncode == 0:
            res[v] = {"ok": True, "read_as": json.loads(proc.stdout)["Require"][0]["Version"]}
        else:
            msg = proc.stderr.strip().splitlines()[-1]
            res[v] = {"ok": False, "error": msg.split(": ", 2)[-1].replace(work + "/", "")}
    return res, {"go": sh(["go", "version"], env=env).strip()}


# ------------------------------------------------------------ rendering

def code(s):
    return "`" + s + "`" if s else ""


def cell(valid, accepted, pick):
    if not valid:
        return "invalid"
    text = ", ".join(accepted) if accepted else "none"
    if accepted and pick != accepted[-1]:
        text += f"; installs {pick or 'nothing'}"
    elif not accepted and pick:
        text += f"; installs {pick}"
    return text


def esc(s):
    return s.replace("|", "\\|")


def render(cases, results):
    npm_r, cargo_r, pip_r = results["npm"], results["cargo"], results["pip"]
    rows = ["| range | candidates | npm | Cargo | pip |", "|---|---|---|---|---|"]
    for c in cases:
        i = c["id"]
        n, k, p = npm_r[i], cargo_r[i], pip_r[i]
        rows.append("| {} | {} | {} | {} | {} |".format(
            code(esc(c["range"])), " ".join(c["candidates"]),
            cell(n["valid"], n["matches"], n["pick"]),
            cell(k["valid"], k["matches"], k["pick"]),
            cell(p["valid"], p["filter"], p["pick"])))
    tables = {"matrix": "\n".join(rows)}

    rows = ["| range | npm tests | Cargo shows it as | pip normalizes to |", "|---|---|---|---|"]
    for c in cases:
        n, k, p = npm_r[c["id"]], cargo_r[c["id"]], pip_r[c["id"]]
        if not n["valid"] and not k["valid"] and not p["valid"]:
            continue
        cargo_form = (code(k["shown_as"]) if k["shown_as"] else "(every candidate matched)") if k["valid"] else "invalid"
        npm_form = code(n["desugared"] or "*") if n["valid"] else "invalid"
        pip_form = (code(p["normalized"]) if p["normalized"] else "(any)") if p["valid"] else "invalid"
        rows.append(f"| {code(esc(c['range']))} | {npm_form} | {cargo_form} | {pip_form} |")
    tables["forms"] = "\n".join(rows)

    rows = ["| range | candidates | `SpecifierSet.contains()` | `SpecifierSet.filter()` and pip |", "|---|---|---|---|"]
    for c in cases:
        p = pip_r[c["id"]]
        if p["valid"] and p["matches"] != p["filter"]:
            rows.append("| {} | {} | {} | {} |".format(code(esc(c["range"])), " ".join(p["candidates_pep440"]),
                        ", ".join(p["matches"]) or "none", ", ".join(p["filter"]) or "none"))
    tables["contains"] = "\n".join(rows)

    rows = ["| cargo says about | message |", "|---|---|"]
    for c in cases:
        k = cargo_r[c["id"]]
        for m in k["messages"]:
            rows.append(f"| {code(esc(c['range']))} | {esc(m)} |")
    tables["cargo-messages"] = "\n".join(rows)

    rows = ["| `require example.com/m ...` | go reads it as |", "|---|---|"]
    for v in GO_SPELLINGS:
        g = results["go"][v]
        rows.append(f"| {code(v)} | {code(g['read_as']) if g['ok'] else 'error: ' + g['error']} |")
    tables["go"] = "\n".join(rows)
    return tables


MARK = re.compile(r"(<!-- oracle:([a-z-]+) -->\n)(.*?)(<!-- /oracle -->)", re.S)


def apply_tables(text, tables, used):
    def sub(m):
        name = m.group(2)
        if name not in tables:
            raise SystemExit(f"unknown generated table {name!r}")
        used.add(name)
        return m.group(1) + tables[name] + "\n" + m.group(4)
    return MARK.sub(sub, text)


def main(argv):
    check = "--check" in argv
    t0 = time.time()
    cases = read_cases()
    os.makedirs(CACHE, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="version-ranges-oracle-") as tmp:
        with open(os.path.join(tmp, "cases.json"), "w") as f:
            json.dump(cases, f)
        npm_r, v1 = npm(cases, tmp)
        pip_r, v2 = pip(cases, tmp)
        cargo_r, v3 = cargo(cases, tmp)
        go_r, v4 = go(tmp)
    results = {"npm": npm_r, "cargo": cargo_r, "pip": pip_r, "go": go_r}
    tools = {**v1, **v2, **v3, **v4}
    body = json.dumps({"tools": tools, "results": results}, indent=1, sort_keys=True) + "\n"
    tables = render(cases, results)

    changed = []
    out = os.path.join(HERE, "results.json")
    if not os.path.exists(out) or open(out).read() != body:
        changed.append(os.path.relpath(out, ROOT))
        if not check:
            open(out, "w").write(body)
    used = set()
    for name in sorted(os.listdir(REFERENCE)) if os.path.isdir(REFERENCE) else []:
        p = os.path.join(REFERENCE, name)
        text = open(p, encoding="utf-8").read()
        new = apply_tables(text, tables, used)
        if new != text:
            changed.append(os.path.relpath(p, ROOT))
            if not check:
                open(p, "w", encoding="utf-8").write(new)
    secs = time.time() - t0
    pairs = sum(len(c["candidates"]) for c in cases)
    log = [f"version-ranges oracle: {len(cases)} ranges x {pairs} (range, version) pairs",
           "tools: " + ", ".join(f"{k} {v}" for k, v in sorted(tools.items())),
           f"tables in reference/: {', '.join(sorted(used)) or 'none'}",
           f"elapsed: {secs:.1f} s"]
    if check:
        if changed:
            print("\n".join(log))
            print("DRIFT: " + ", ".join(changed))
            return 1
        print("\n".join(log))
        print("VERIFIED")
        return 0
    with open(os.path.join(HERE, "LOG.txt"), "w") as f:
        f.write("\n".join(log[:3]) + "\n")
    print("\n".join(log))
    print("wrote: " + (", ".join(changed) if changed else "nothing changed"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
