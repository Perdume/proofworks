#!/usr/bin/env python3
"""Run the reference implementations over the generated cases and write the
conformance suites (crates/cronspec/suite/<dialect>/<set>.tsv).

    record.py            regenerate every suite from the oracles in /tmp/r2/bin
    record.py --check    re-run the oracles and require byte-identical suites
                         (detects oracle or generator drift; part of verify-full)

Oracles (build with research/cronspec/oracles/*/build.sh):
    cronie  /tmp/r2/bin/cronie_oracle   cronie 57c2913 entry.c + crond loop replay
    k8s     /tmp/r2/bin/robfig_oracle   robfig/cron v3.0.1 ParseStandard + Next
    quartz  /tmp/r2/bin/quartz_oracle   Quartz 2.5.2 CronExpression.getTimeAfter
"""
import datetime as dt
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cases as C

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SUITE = os.path.join(ROOT, "crates", "cronspec", "suite")
BIN = os.environ.get("ORACLE_BIN", "/tmp/r2/bin")
ORACLE = {
    "cronie": ([f"{BIN}/cronie_oracle"], "cronie 57c29130afad (entry.c load_entry + replay of crond's cron.c minute loop)"),
    "k8s": ([f"{BIN}/robfig_oracle"], "robfig/cron v3.0.1 ParseStandard + SpecSchedule.Next (Go 1.24, system tzdata)"),
    "quartz": ([f"{BIN}/quartz_oracle"], "Quartz 2.5.2 org.quartz.CronExpression.getTimeAfter (OpenJDK 21 tzdb)"),
}


def iso(t):
    return dt.datetime.fromtimestamp(int(t), dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def run(cmd, rows):
    inp = "".join(f"{z}\t{e}\t{s}\t{n}\n" for z, e, s, n in rows)
    p = subprocess.run(cmd, input=inp, capture_output=True, text=True, check=True)
    out = p.stdout.splitlines()
    assert len(out) == len(rows), (cmd, len(out), len(rows))
    return out


def fmt(o):
    if o.startswith("!"):
        return "!error" if o in ("!error", "!panic") else o
    return " ".join(iso(x) if not x.startswith("!") else x for x in o.split())


def sets(dialect):
    S = C.START
    if dialect in ("cronie", "k8s"):
        return {
            "realistic": [("UTC", e, S, 12) for e in C.vixie_realistic(1600, 11)],
            "random": [("UTC", e, S, 8) for e in C.vixie_random(2000, 7)],
            "dst": C.dst_cases(dialect),
        }
    if dialect == "quartz":
        dst = [(z, C.to_quartz(e), s, n) for z, e, s, n in C.dst_cases("quartz") if C.to_quartz(e)]
        return {
            "realistic": [("UTC", e, S, 12) for e in C.quartz_realistic(1200, 13)],
            "random": [("UTC", e, S, 8) for e in C.quartz_random(2000, 17)],
            "dst": dst,
        }
    raise SystemExit(dialect)


def render(dialect, name, rows, outs):
    cmd, src = ORACLE[dialect]
    head = [
        f"# cronspec conformance suite: {dialect} / {name}",
        f"# expected runs recorded from {src}",
        "# columns: zone, expression, start, n, expected (the first n runs strictly after start, UTC, space separated; fewer if the reference found no more; !error = rejected)",
    ]
    lines = [f"{z}\t{e}\t{iso(s)}\t{n}\t{fmt(o)}" for (z, e, s, n), o in zip(rows, outs)]
    return "\n".join(head + lines) + "\n"


def main():
    check = "--check" in sys.argv
    only = [a for a in sys.argv[1:] if not a.startswith("--")]
    bad = 0
    for dialect in ORACLE:
        if only and dialect not in only:
            continue
        for name, rows in sets(dialect).items():
            outs = run(ORACLE[dialect][0], rows)
            text = render(dialect, name, rows, outs)
            path = os.path.join(SUITE, dialect, f"{name}.tsv")
            if check:
                old = open(path).read() if os.path.exists(path) else ""
                same = old == text
                bad += not same
                print(f"{dialect}/{name}: {len(rows)} cases, {'identical' if same else 'DIFFERS'}")
            else:
                os.makedirs(os.path.dirname(path), exist_ok=True)
                open(path, "w").write(text)
                err = sum(o.startswith("!") for o in outs)
                print(f"{dialect}/{name}: {len(rows)} cases, {err} rejected -> {os.path.relpath(path, ROOT)}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
