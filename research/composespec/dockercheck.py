#!/usr/bin/env python3
"""Cross-check the recorded oracle against the real `docker compose config`.

    python3 -I dockercheck.py CASES.jsonl ORACLE.jsonl [--docker /usr/bin/docker | --standalone PATH] [--every N]

For each case (every Nth with --every), the case's files are written to its
directory and `docker compose [-f F]... [--env-file E]... [--profile P]...
[-p NAME] [--project-directory DIR] config` runs there with exactly the case's
environment. Its stdout must equal the recorded YAML, the last stderr line the
recorded error, and its `level=warning` lines the recorded warnings (sorted,
as record.py stores them). The oracle runner (oracle/main.go) runs docker
compose's own `config` command in-process; this script checks that the
in-process run behaves like the shipped CLI. Docker does not need a running
daemon for `config`.

--standalone runs a docker-compose binary directly (`PATH [flags] config`)
instead of the `docker compose` plugin, e.g. one built from the pinned module:
`go build -o /tmp/docker-compose github.com/docker/compose/v5/cmd` inside
oracle/.

Exit status 0 when every checked case agrees. Prints the docker compose version
and a one-line summary.
"""
import json
import os
import shutil
import subprocess
import sys

DECODE = "decoding failed due to the following error(s):\n\n"


def go_unquote(s):
    """logrus quotes a message with strconv.Quote when it needs quoting."""
    if not (s.startswith('"') and s.endswith('"')):
        return s
    out, i, body = [], 0, s[1:-1]
    while i < len(body):
        c = body[i]
        if c != "\\":
            out.append(c)
            i += 1
            continue
        n = body[i + 1]
        simple = {"n": "\n", "t": "\t", "r": "\r", '"': '"', "\\": "\\", "a": "\a", "b": "\b", "f": "\f", "v": "\v", "'": "'"}
        if n in simple:
            out.append(simple[n])
            i += 2
        elif n == "x":
            out.append(chr(int(body[i + 2:i + 4], 16)))
            i += 4
        elif n == "u":
            out.append(chr(int(body[i + 2:i + 6], 16)))
            i += 6
        elif n == "U":
            out.append(chr(int(body[i + 2:i + 10], 16)))
            i += 10
        else:
            out.append(n)
            i += 2
    return "".join(out)


def parse_stderr(text):
    warnings, rest = [], []
    for line in text.split("\n"):
        if " level=warning msg=" in line:
            msg = line.split(" level=warning msg=", 1)[1]
            warnings.append("warning: " + go_unquote(msg))
        else:
            rest.append(line)
    return warnings, "\n".join(rest).strip("\n")


def normalize_error(e):
    if e.startswith(DECODE):
        return DECODE + "\n".join(sorted(e[len(DECODE):].split("\n")))
    return e


def materialize(c):
    d = c["dir"]
    if not d.startswith("/tmp/"):
        sys.exit("refusing case dir " + d)
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    for name in sorted(c["files"]):
        p = os.path.join(d, name)
        if name.endswith("/"):
            os.makedirs(p, exist_ok=True)
            continue
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w", encoding="utf-8", newline="") as f:
            f.write(c["files"][name])


def main():
    argv = sys.argv[1:]
    docker = "/usr/bin/docker"
    every = 1
    base = None
    if "--docker" in argv:
        docker = argv[argv.index("--docker") + 1]
    if "--standalone" in argv:
        docker = argv[argv.index("--standalone") + 1]
        base = [docker]
    if "--every" in argv:
        every = int(argv[argv.index("--every") + 1])
    base = base or [docker, "compose"]
    cases_path, oracle_path = [a for a in argv if not a.startswith("--") and a not in (docker, str(every))][:2]
    version = subprocess.run(base + ["version", "--short"], capture_output=True, text=True).stdout.strip()
    print("docker compose", version)
    cases = [json.loads(l) for l in open(cases_path, encoding="utf-8", newline="").read().split("\n") if l]
    oracle = [json.loads(l) for l in open(oracle_path, encoding="utf-8", newline="").read().split("\n") if l]
    checked, bad = 0, []
    for i, (c, o) in enumerate(zip(cases, oracle)):
        if i % every:
            continue
        materialize(c)
        # the oracle's command line (oracle/main.go Args): --name=value keeps a
        # value that starts with '-' a value
        cmd = list(base)
        cmd += ["--file=" + f for f in c["config_files"]]
        cmd += ["--env-file=" + e for e in c["env_files"]]
        cmd += ["--profile=" + p for p in c["profiles"]]
        if c["project_name"]:
            cmd.append("--project-name=" + c["project_name"])
        if c["project_dir"]:
            cmd.append("--project-directory=" + c["project_dir"])
        cmd.append("config")
        p = subprocess.run(cmd, cwd=os.path.join(c["dir"], c["cwd"]), env=c["env"], capture_output=True)
        out = p.stdout.decode("utf-8", "replace")
        warnings, err = parse_stderr(p.stderr.decode("utf-8", "replace"))
        checked += 1
        why = None
        if o["ok"]:
            if p.returncode != 0:
                why = "docker failed: " + err[:300]
            elif out != o["yaml"]:
                why = "YAML differs"
        else:
            if p.returncode == 0:
                why = "docker succeeded, oracle error: " + o["error"][:200]
            elif normalize_error(err) != o["error"]:
                why = "error differs:\n  docker: %r\n  oracle: %r" % (err[:300], o["error"][:300])
        if why is None and sorted(warnings) != o["warnings"]:
            why = "warnings differ:\n  docker: %r\n  oracle: %r" % (sorted(warnings), o["warnings"])
        if why:
            bad.append("%s: %s" % (c["id"], why))
    for b in bad[:30]:
        print(b)
    print("dockercheck: %d cases checked against docker compose %s, %d differ" % (checked, version, len(bad)))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
