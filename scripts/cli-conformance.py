#!/usr/bin/env python3
"""Check every proofworks binary against the CLI conventions in CLI.md.

    scripts/cli-conformance.py              build all binaries, then check them
    scripts/cli-conformance.py --no-build   check binaries already in target/debug
    scripts/cli-conformance.py fnv jcs      check only these binaries

When proofkit is checked, every tool it runs as a subcommand (`proofkit list
tools`) is also checked against that tool's own binary: the same help, a
`--version` that names `proofkit <tool>`, the same usage error.

Every check runs with a 5 second limit. Standard input is a pipe that never
delivers data, so a binary that reads its input before handling `--help`
hangs and fails, and the no-argument check runs on a pseudo-terminal, the way
a person first types the command. Exit 0 when every binary passes.
"""

import concurrent.futures
import json
import os
import re
import pty
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LIMIT = 5.0
STD = os.path.join(ROOT, "scripts", "cli_std.rs")


def metadata():
    out = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=ROOT, check=True, capture_output=True, text=True).stdout
    bins = []
    for p in json.loads(out)["packages"]:
        for t in p["targets"]:
            if "bin" in t["kind"]:
                crate_dir = os.path.dirname(p["manifest_path"])
                bins.append((t["name"], p["name"], p["version"], crate_dir))
    return sorted(bins)


def run(path, args, stdin):
    """Run with the given stdin kind: 'block' (open pipe, no data), 'null', or 'tty'."""
    keep = []
    if stdin == "block":
        r, w = os.pipe()
        fd, keep = r, [r, w]
    elif stdin == "tty":
        m, s = pty.openpty()
        fd, keep = s, [m, s]
    else:
        fd = subprocess.DEVNULL
    try:
        p = subprocess.run([path] + args, stdin=fd, capture_output=True, timeout=LIMIT)
        return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")
    except subprocess.TimeoutExpired:
        return None, "", ""
    finally:
        for k in keep:
            os.close(k)


# A usage section: "usage:" or a "USAGE" heading at the start of a line
# ("사용법" in a tool whose help is in Korean).
USAGE = re.compile(r"^\s*(usage\b|사용법)", re.I | re.M)
# The exit status line ("종료 코드" in Korean help).
EXIT_STATUS = re.compile(r"exit status|종료 코드", re.I)


def uses_cli_std(crate_dir):
    """True when some source file of the crate includes cli_std.rs."""
    for dirpath, _, files in os.walk(os.path.join(crate_dir, "src")):
        for f in files:
            if f.endswith(".rs") and f != "cli_std.rs":
                with open(os.path.join(dirpath, f), encoding="utf-8") as src:
                    if "cli_std.rs\"" in src.read():
                        return True
    return False


def check(binary, crate, version, crate_dir, bindir):
    path = os.path.join(bindir, binary)
    fails = []

    def expect(cond, what):
        if not cond:
            fails.append(what)

    rc, help_out, err = run(path, ["--help"], "block")
    expect(rc is not None, "--help hangs (reads standard input before handling --help)")
    expect(rc == 0, f"--help exits {rc}, want 0")
    expect(USAGE.search(help_out), "--help prints no usage section on stdout")
    expect(binary in help_out, f"--help does not name '{binary}'")
    expect(EXIT_STATUS.search(help_out), "--help does not describe the exit status")
    expect(err == "", "--help writes to stderr")

    if "--json" in help_out:
        expect(binary in {b for b, _ in JSON_CASES} or binary in JSON_OWN,
               "--help offers --json but make cli does not check it: add a JSON_CASES entry")

    rc, out, _ = run(path, ["-h"], "block")
    expect(rc == 0 and out == help_out, "-h differs from --help")
    rc, out, _ = run(path, ["no-such-command", "--help"], "block")
    expect(rc == 0 and out == help_out, "--help after another argument is not recognized")

    want = f"{binary} {version}\n"
    for flag in ("--version", "-V"):
        rc, out, _ = run(path, [flag], "block")
        expect(rc == 0 and out == want, f"{flag} prints {out!r} (exit {rc}), want {want!r}")

    rc, out, err = run(path, ["--no-such-option"], "block")
    expect(rc == 2, f"--no-such-option exits {rc}, want 2")
    expect(out == "", "--no-such-option writes to stdout")
    expect(err != "", "--no-such-option prints nothing on stderr")

    rc, out, err = run(path, [], "tty")
    expect(rc is not None, "no arguments on a terminal: waits for input")
    expect(rc == 2, f"no arguments on a terminal exits {rc}, want 2")
    expect(USAGE.search(err) or f"Try '{binary} --help'" in err,
           "no arguments on a terminal: neither usage nor a --help hint on stderr")

    rc, _, _ = run(path, [], "null")
    expect(rc is not None, "no arguments with empty standard input: hangs")
    expect(rc in (0, 1, 2), f"no arguments with empty standard input exits {rc}, want 0, 1 or 2")

    # Crates that include the shared module must carry an exact copy. A crate
    # with its own CLI layer (proofkit) is held to the behavior checks above.
    copy = os.path.join(crate_dir, "src", "cli_std.rs")
    if not uses_cli_std(crate_dir):
        pass
    elif not os.path.exists(copy):
        fails.append(f"{os.path.relpath(copy, ROOT)} is missing (run scripts/cli-sync.sh)")
    elif open(copy, "rb").read() != open(STD, "rb").read():
        fails.append(f"{os.path.relpath(copy, ROOT)} differs from scripts/cli_std.rs (run scripts/cli-sync.sh)")
    return binary, crate, fails


# --json invocations checked for valid JSON Lines. Every value carries quotes,
# a backslash, control characters, DEL and non-ASCII text, the bytes most
# likely to break a hand-written JSON writer. {f:TEXT} is a temporary file
# holding TEXT; {r:PATH} a file of this repository.
NASTY = 'a"b\\c\x01\x1f\x7f\t\u00e9\u2028z'
PRINTABLE = 'a"b\\c \u00e9\u2028z'
EXAM = {"title": NASTY, "days": [{"name": "월" + NASTY, "periods": 2}], "exams": [{"id": NASTY}, {"id": "b"}], "students": [{"id": NASTY, "name": NASTY, "exams": [NASTY, "b"]}]}
JSON_CASES = [
    ("proofkit", ["check", "url", "--json", "http://" + NASTY + "@x/"]),
    ("proofkit", ["check", "int", "--json", "010", NASTY]),
    ("proofkit", ["check", "json", "--json", '{"a":1e999,"' + NASTY + '":1}']),
    ("numguard", ["parse", "--json", NASTY]), ("numguard", ["detect", "--json", NASTY]),
    ("floatparse", ["parse", "--json", NASTY]), ("floatparse", ["detect", "--json", NASTY]),
    ("hexguard", ["decode", "--json", NASTY]), ("hexguard", ["detect", "--json", NASTY]),
    ("pctguard", ["decode", "--json", "%22%5c%01%ff"]), ("pctguard", ["detect", "--json", NASTY]),
    ("jsonguard", ["parse", "--json", NASTY]), ("jsonguard", ["detect", "--json", '{"a":1e999,"' + NASTY + '":NaN}']),
    ("imgref", ["norm", "--json", NASTY]), ("imgref", ["detect", "--json", "nginx:1@sha256:" + "a" * 64]),
    ("qsguard", ["parse", "--json", NASTY + "=1;x&y"]), ("qsguard", ["detect", "--json", NASTY + ";x"]),
    ("verdiff", ["--json", NASTY]), ("verdiff", ["--json", "1.2.3-1"]),
    ("purl", ["--json", NASTY, "pkg:npm/a@1"]), ("spdx", ["--json", NASTY, "MIT"]),
    ("semverreq", ["--json", "^1", NASTY, "1.2.3"]), ("uritemplate", ["--json", "{x}" + NASTY, "x=" + NASTY]),
    ("codeowners", ["--json", "{f:* @a\n/docs/ @b\n}", NASTY, "docs/x"]),
    ("ecfg", ["--json", NASTY]),
    ("globdiff", ["--json", NASTY, NASTY, "a"]), ("globdiff", ["match", "-d", "picomatch4", "--json", "*", NASTY]),
    ("globdiff", ["list", "-d", "minimatch10", "--json", "-p", NASTY, "-p", "a", NASTY, "a"]),
    ("dataurlguard", ["--json", "data:," + NASTY, "data:text/plain;base64,aGk="]),
    ("corsguard", ["--json", "--origin", "https://app.example", "--url", "https://api.example/" + NASTY,
                   "-R", "Access-Control-Allow-Origin: *", "-R", "X-N: " + NASTY, "--read", "X-N"]),
    ("corsguard", ["--json", "--session", "--scenario", "{f:" + "\n".join(json.dumps(x) for x in [
        {"origin": "https://app.example", "url": "https://api.example/x", "method": "PUT",
         "headers": [["X-A", NASTY]],
         "preflight": {"headers": {"Access-Control-Allow-Origin": NASTY}}},
        {"origin": "null", "url": "https://api.example/y",
         "response": {"headers": {"Access-Control-Allow-Origin": "null", "Access-Control-Expose-Headers": "X-N", "X-N": NASTY}}},
        {"origin": "https://app.example", "url": "https://api.example/z", "headers": {"X-Z": NASTY}}]) + "}"]),
    ("cspguard", ["check", "--json", "--page", "https://a.test/", "-p", "img-src 'self' " + NASTY, "-r", "img-src 'none'",
                  "img", "/" + NASTY, "https://b.test/x", "http://[" + NASTY]),
    ("cspguard", ["check", "--json", "--page", "https://a.test/", "-p", "script-src 'nonce-" + NASTY + "' 'strict-dynamic'",
                  "--nonce", NASTY, "inline-script", NASTY]),
    ("cspguard", ["check", "--json", "--page", "https://a.test/", "-m", "frame-ancestors 'none'; " + NASTY, "eval"]),
    ("cspguard", ["check", "--json", "--page", "http://a.test/", "-p", "upgrade-insecure-requests; connect-src https://b.test",
                  "-r", "connect-src " + NASTY, "fetch", "http://b.test/" + NASTY, "https://b.test/"]),
    ("cspguard", ["check", "--json", "--page", "http://a.test/", "-p", "object-src data:; frame-src 'none'", "--document",
                  "object", "data:text/html," + NASTY]),
    ("cspguard", ["parse", "--json", "-p", "default-src 'self' https://x.test/" + NASTY + "; " + NASTY, "-p", "img-src *"]),
    ("cspguard", ["lint", "--json", "-p", "script-src 'unsafe-inline' 'nonce-a' " + NASTY,
                  "-r", "default-src 'self'; object-src 'none'; base-uri 'none'"]),
    ("cspguard", ["hash", "--json", NASTY, ""]),
    ("dockerguard", ["lint", "--json", "{f:FROM a\nUSER root\nRUN echo " + NASTY + "\n}"]),
    ("hclguard", ["lint", "--json", "{f:a = 1e5\nb = \"" + NASTY + "\"\n}"]),
    ("ipresolve", ["--json", NASTY, "127.1"]),
    ("mimeguard", ["check", "--json", NASTY]), ("mimeguard", ["headers", "--json", "text/html", NASTY]),
    ("multiguard", ["verify", "--json", "-b", "x", "{f:" + NASTY + "}"]),
    ("pathguard", ["check", "--json", NASTY, "../app2/x"]), ("pathguard", ["api", "--json", NASTY, "docs/x"]),
    ("pathguard", ["find", "--json", "--depth", "2", "py.abspath-startswith", "go.islocal"]),
    ("tarsync", ["verify", "--json", "{f:" + NASTY + "}"]),
    ("urlguard", ["diff", "--json", "http://a/" + NASTY]), ("urlguard", ["check", "--json", "http://a\\b/"]),
    ("yamlguard", ["check", "--json", "{f:k: [v, &a w, *a]\n}", "{f:k: '" + NASTY.replace("'", "''") + "'\n" + NASTY + ": x\n}", "{f:" + NASTY + "}"]),
    ("yamlguard", ["readers", "--json", "{f:on: push\nmode: 0755\nk: '" + NASTY.replace("'", "''") + "'\n" + NASTY + ": no\n}", "{f:" + NASTY + "}"]),
    ("yamlguard", ["scalar", "--json", "--", "no", NASTY, "010"]),
    ("urlguard", ["parse", "--json", "http://a/" + NASTY, NASTY]),
    ("unorm", ["check", "--json", NASTY, "\u1112\u1161\u11ab"]), ("unorm", ["nfkc", "--json", NASTY]),
    ("textmeasure", ["--json", NASTY, "a\u200d\U0001F600"]), ("textmeasure", ["--json", "--unit", "js", "--max", "3", NASTY]),
    ("textmeasure", ["scan", "--json", NASTY + "\u200b\U000E0041", "ok"]), ("textmeasure", ["graphemes", "--json", NASTY]),
    ("textmeasure", ["fit", "--json", "--unit", "width", "--max", "2", NASTY, "a"]),
    ("textmeasure", ["platforms", "--json", NASTY, "a\uFFFE\U0001F600 https://x.co"]),
    ("textmeasure", ["--json", "--unit", "x", NASTY]), ("textmeasure", ["--json", "--unit", "euc_kr", "--max", "9", NASTY]),
    ("textmeasure", ["fit", "--json", "--unit", "mysql_utf8mb3", "--max", "4", NASTY]),
    ("unorm", ["compare", "--json", NASTY, "a"]), ("unorm", ["explain", "-f", "nfd", "--json", NASTY + "\u00e9"]),
    ("emailguard", ["check", "--json", NASTY + "@x.example", "a@b.example"]),
    ("emailguard", ["desync", "--json", NASTY + "@x.example", "INFO@localhost.COM", "a@b.example"]),
    ("datefmt", ["tokens", "-d", "java", "--json", "yyyy'" + NASTY.replace("'", "") + "'", "q{"]),
    ("datefmt", ["render", "-d", "python", "--json", "%Y " + NASTY, "%c"]),
    ("datefmt", ["translate", "--from", "c", "--to", "java", "--json", "%G " + NASTY, "%F"]),
    ("datefmt", ["lint", "-d", "java", "--json", "YYYY-MM-dd'" + NASTY.replace("'", "") + "'", "yyyy"]),
    ("datefmt", ["compare", "--json", "%s " + NASTY, "YYYY-ww"]),
    ("fname", ["check", "--json", "--target", "windows", NASTY, "CON.txt", "보고서.hwp"]),
    ("fname", ["match", "--json", "--roster", "{f:학번,이름\n10201,이민\n10202,이민수\n}", NASTY, "10201_이민.hwp"]),
    # Tools that joined after the first round; they keep their report fields
    # after input, ok and findings.
    ("clubassign", ["solve", "--json", "{f:학번,이름,1지망,2지망\n10101," + NASTY.replace("\t", " ").replace(",", " ") + ",코딩반,댄스부\n10102,b,코딩반,"
                    + NASTY.replace("\t", " ").replace(",", " ") + "\n}", "--cap", "{f:동아리,정원\n코딩반,1\n댄스부,1\n"
                    + NASTY.replace("\t", " ").replace(",", " ") + ",1\n}", "--seed", NASTY]),
    ("clubassign", ["inspect", "--json", "{f:학번,이름,1지망\n10101," + NASTY.replace("\t", " ").replace(",", " ") + ",코딩 반\n10102,b,코딩반\n}"]),
    ("clubassign", ["verify", "--json", "{r:crates/clubassign/tests/data/small/결과-옮김.xlsx}"]),
    ("csvfix", ["check", "--json", "{f:id,name\n007," + NASTY + "\n}"]),
    ("ghaflow", ["check", "--json", "{f:on: push\njobs:\n  t:\n    runs-on: x\n    strategy:\n      matrix:\n"
                 "        py: [3.10, \"" + NASTY.replace("\\", "\\\\").replace('"', '\\"') + "\"]\n    steps: []\n}"]),
    ("ghaflow", ["matrix", "--json", "--matrix", json.dumps({"k": [NASTY, 1]})]),
    ("gongmun", ["check", "--json", "{f:2026. 1. 1.:" + NASTY + "\n}"]),
    ("jpegmeta", ["inspect", "--json", "{r:crates/jpegmeta/tests/data/fixtures/cmyk-adobe-iptc.jpg}"]),
    ("jpegmeta", ["inspect", "--json", "{f:" + NASTY + "}"]),
    ("photofit", ["inspect", "--json", "{r:apps/photofit/tests/fixtures/phone-iphone.jpg}", "{f:" + NASTY + "}",
                  "{r:apps/photofit/tests/fixtures/header-only.heic}"]),
    ("photofit", ["plan", "--json", "custom", "--cm", "3.5x4.5", "--dpi", "300", "--kb", "100"]),
    ("photofit", ["plan", "--json", "--", NASTY]),
    ("kmask", ["scan", "--json", "{f:" + NASTY + " 010-1234-5678\n}"]),
    ("neiscount", ["count", "--json", "--limit", "3", "{f:" + NASTY + "}"]),
    ("neiscount", ["check", "--json", "{f:" + NASTY + " 토익 900점\n}"]),
    ("neiscount", ["trim", "--json", "--limit", "4", "{f:" + NASTY + "}"]),
    ("ooxmlscan", ["scan", "--json", "{r:crates/ooxmlscan/tests/fixtures/comments}"]),
    ("robotsguard", ["check", "--json", "{f:User-agent: *\nDisallow: /a\n}", "http://x/a" + NASTY, "http://x/b"]),
    ("robotsguard", ["lint", "--json", "{f:User-agent: *\nDisallow: a" + NASTY + "\n}"]),
    ("rostermodel", ["capacity", "--json", "{r:crates/rostermodel/tests/data/p13-understaffed.json}"]),
    ("blockplan", ["import", "--json", "{f:학번,이름,선택1,선택2\n1," + NASTY.replace("\t", " ") + "," + NASTY.replace("\t", " ") + ",b\n}"]),
    ("blockplan", ["bound", "--json", "{f:" + json.dumps({"title": NASTY, "blocks": ["A", "B"], "courses": [NASTY, "b", "c"],
                                                         "students": [{"id": NASTY, "name": NASTY, "courses": [NASTY, "b", "c"]}]}) + "}"]),
    ("blockplan", ["solve", "--json", "--polls", "200", "{f:" + json.dumps({"blocks": ["A", "B"], "courses": [NASTY, "b", "c"],
                                                                          "students": [{"id": NASTY, "name": NASTY, "courses": [NASTY, "b", "c"]}]}) + "}"]),
    ("blockplan", ["solve", "--json", "--polls", "200", "--start",
                   "{f:" + json.dumps({"sections": [{"course": NASTY, "block": "A", "students": [NASTY]}],
                                       "dropped": [{"student": NASTY, "course": "b"}]}) + "}",
                   "{f:" + json.dumps({"blocks": ["A", "B"], "courses": [NASTY, "b", "c"],
                                       "students": [{"id": NASTY, "name": NASTY, "courses": [NASTY, "b", "c"]}]}) + "}"]),
    ("blockplan", ["whatif", "--json", "--polls", "200",
                   "{f:" + json.dumps({"blocks": [{"id": "A", "rooms": 1}, "B"], "courses": [{"id": NASTY, "max": 1}, "b", "c"],
                                       "students": [{"id": NASTY, "name": NASTY, "courses": [NASTY, "b", "c"]},
                                                    {"id": "s2", "courses": [NASTY, "b"]}]}) + "}",
                   "{f:" + json.dumps({"sections": [{"course": NASTY, "block": "A", "students": [NASTY]},
                                                    {"course": "b", "block": "B", "students": [NASTY, "s2"]}],
                                       "dropped": [{"student": NASTY, "course": "c"}, {"student": "s2", "course": NASTY}]}) + "}"]),
    ("blockplan", ["check", "--json", "{f:" + json.dumps({"blocks": ["A" + NASTY, "B"], "courses": [NASTY, "b"],
                                                         "students": [{"id": NASTY, "courses": [NASTY, "b"]}]}) + "}",
                   "{f:" + json.dumps({"sections": [{"course": NASTY, "block": "A" + NASTY, "students": [NASTY]}],
                                       "dropped": [{"student": NASTY, "course": "b"}]}) + "}"]),
    ("blockplan", ["exam-draft", "--json", "--days", "2", "{f:" + json.dumps({"title": NASTY, "blocks": ["A", "B"], "courses": [NASTY, "b"],
                                                                            "students": [{"id": NASTY, "name": NASTY, "courses": [NASTY, "b"]}]}) + "}"]),
    ("blockplan", ["exam-roster", "--json", "--common", NASTY.replace(",", " "),
                   "{f:학번,이름\n" + NASTY.replace(",", " ") + "," + NASTY.replace(",", " ") + "\n}"]),
    ("blockplan", ["exam-merge", "--json", "--shared", NASTY.replace(",", " "), "{f:" + json.dumps(EXAM) + "}",
                   "{f:" + json.dumps({**EXAM, "students": [{"id": "s" + NASTY, "exams": [NASTY]}]}) + "}"]),
    ("blockplan", ["exam-bound", "--json", "{f:" + json.dumps(EXAM) + "}"]),
    ("blockplan", ["exam-solve", "--json", "--polls", "200", "{f:" + json.dumps(EXAM) + "}"]),
    ("blockplan", ["exam-check", "--json", "{f:" + json.dumps(EXAM) + "}",
                   "{f:" + json.dumps({"exams": [{"exam": NASTY, "day": "월" + NASTY, "period": 1}, {"exam": "b", "day": "월" + NASTY, "period": 1}]}) + "}"]),
    ("blockplan", ["exam-rooms", "--json", "--polls", "50", "{f:" + json.dumps(EXAM) + "}",
                   "{f:" + json.dumps({"exams": [{"exam": NASTY, "day": "월" + NASTY, "period": 1}, {"exam": "b", "day": "월" + NASTY, "period": 2}]}) + "}"]),
    ("blockplan", ["exam-rooms", "--json", "--polls", "50", "--mode", "move", "--rooms",
                   "{f:" + NASTY.replace("\t", " ") + " 2\n}", "{f:" + json.dumps(EXAM) + "}",
                   "{f:" + json.dumps({"exams": [{"exam": NASTY, "day": "월" + NASTY, "period": 1}, {"exam": "b", "day": "월" + NASTY, "period": 2}]}) + "}"]),
    ("blockplan", ["exam-rooms-check", "--json", "{f:" + json.dumps(EXAM) + "}",
                   "{f:" + json.dumps({"exams": [{"exam": NASTY, "day": "월" + NASTY, "period": 1}, {"exam": "b", "day": "월" + NASTY, "period": 2}]}) + "}",
                   "{f:" + json.dumps({"rooms": [{"name": NASTY, "seats": 1}], "students": [{"id": NASTY, "room": NASTY, "seat": 2}]}) + "}"]),
    ("blockmodel", ["bound", "--json", "{f:" + json.dumps({"blocks": ["A", "B"], "courses": [NASTY, "b", "c"],
                                                          "students": [{"id": NASTY, "courses": [NASTY, "b", "c"]}]}) + "}"]),
    ("blockmodel", ["check", "--json", "{f:" + json.dumps({"blocks": ["A" + NASTY], "courses": [NASTY, "b"],
                                                          "teachers": [{"id": NASTY, "courses": [NASTY]}],
                                                          "students": [{"id": NASTY, "courses": [NASTY, "b"]}]}) + "}",
                    "{f:" + json.dumps({"sections": [{"course": NASTY, "block": "A" + NASTY, "students": [NASTY]},
                                                     {"course": "b", "block": "A" + NASTY, "teacher": NASTY}],
                                        "dropped": [{"student": NASTY, "course": "b"}]}) + "}"]),
    ("seatplan", ["solve", "--json", "{f:" + json.dumps({"mode": "seats", "students": [{"name": NASTY}, {"name": "b"}],
                                                         "layout": {"rows": 1, "cols": 2, "pair": 1}, "rules": []}) + "}"]),
    ("proctor", ["solve", "--json", "{f:" + json.dumps({"exams": [{"day": "2026-12-15", "period": 1, "grade": 1, "subject": NASTY}],
                                                        "rooms": [{"name": "1-1" + NASTY, "grade": 1}],
                                                        "teachers": [{"name": NASTY, "subjects": ["국어"]}, {"name": "b"}]}) + "}"]),
    ("proctor", ["solve", "--json", "{r:crates/proctor/tests/fixtures/impossible.json}"]),
    ("panelassign", ["panel", "--json", "-r", "2", "{f:번호,소속,분야\n" + NASTY.replace("\t", " ") + ",가람고,국어\nA2,나래고,수학\n}",
                     "{f:이름,소속,분야1,정원\n" + NASTY.replace("\t", " ") + ",다솜고,국어,\n김,가람고,수학,\n}"]),
    ("panelassign", ["slots", "--json", "{f:이름,가능한 시간\n" + NASTY.replace("\t", " ") + ",\"9시, 10시\"\nb,9시\n}", "{f:시간,정원\n9시,1\n10시,1\n}"]),
    ("secretmask", ["--json", "{f:key=AKIA" + "Z" * 16 + " " + NASTY + "\n}"]),
    ("secretmask", ["--check", "--json", "{f:token=ghp_" + "a" * 36 + "\n" + NASTY + "}"]),
    ("sendcheck", ["check", "--json", "{r:research/sendcheck/cases/applicants-hidden-columns.xlsx}"]),
    ("sheetmerge", ["plan", "--json", "{r:crates/sheetmerge/tests/data/many/in/지점01.xlsx}", "{f:a,b\n1," + NASTY + "\n}"]),
    ("tablediff", ["diff", "--json", "{f:id,v\n1," + NASTY + "\n}", "{f:id,v\n1,x\n2,y\n}", "--key", "id"]),
    ("tablediff", ["align", "--json", "{f:연락처," + NASTY + "\n1,2\n}", "{f:전화번호\n1\n}"]),
    ("cfbkit", ["list", "--json", "{r:crates/cfbkit/tests/data/py-v3.cfb}", "{f:" + NASTY + "}"]),
    ("zipfix", ["check", "--json", "{r:crates/zipfix/tests/data/mac-finder.zip}"]),
    ("zipfix", ["check", "--json", "{f:" + NASTY + "}"]),
    ("lockdiff", ["--json", "{r:crates/lockdiff/tests/data/npm/basic-old-v3.json}",
                  "{r:crates/lockdiff/tests/data/npm/basic-v3.json}"]),
    ("lockdiff", ["list", "--json", "--format", "npm", "{f:" + json.dumps(
        {"lockfileVersion": 3, "packages": {"": {}, "node_modules/" + NASTY: {"version": "1.0.0" + NASTY}}}) + "}"]),
    ("wdiff", ["--json", "{f:계약금 1,000,000원 " + NASTY + "\n}", "{f:계약금 2,000,000원 " + NASTY + "\n}"]),
    ("wdiff", ["--json", "{f:" + NASTY + "}", "{f:" + NASTY + "}"]),
    ("locarr", ["verify", "--json", "{f:# " + NASTY + "\nla 2 2 1 2 bar\n0 1\n1 0\n}", "{r:crates/locarr/catalog/anchors/LA_12_2^12.la}"]),
    ("locarr", ["locate", "--json", "{r:crates/locarr/catalog/anchors/LA_12_2^12.la}", "{f:" + "pass\n" * 11 + "fail # " + NASTY + "\n}"]),
    ("saenggibu", ["--json", "--area", "behavior", "{f:" + NASTY + " 토익 900점\n}"]),
    ("saenggibu", ["--batch", "{r:apps/saenggibu/tests/fixtures/class-high.xlsx}", "--json"]),
    ("saenggibu", ["--batch", "{f:이름,세특\n" + NASTY.replace('"', "'") + ",\"" + NASTY.replace('"', '""') + "\"\n}", "--json"]),
    ("sheetdiff", ["--json", "{r:apps/sheetdiff/tests/fixtures/stock-old.xlsx}",
                   "{r:apps/sheetdiff/tests/fixtures/stock-new.xlsx}", "--key", "품번"]),
    ("sheetdiff", ["--json", "{f:이름,값\n" + NASTY.replace(",", "") + ",1\n}", "{f:이름,값\n" + NASTY.replace(",", "") + ",1\n}"]),
    ("doccompare", ["--json", "{r:crates/doccompare/tests/data/contract-v1.docx}", "{r:crates/doccompare/tests/data/contract-v2.hwp}"]),
    ("doccompare", ["--json", "{f:계약금 1,000,000원 " + NASTY + "\n}", "{f:계약금 2,000,000원 " + NASTY + "\n}"]),
    ("doccompare", ["--json", "{f:" + NASTY + "}", "{f:" + NASTY + "}"]),
    ("img2pdf", ["inspect", "{r:apps/img2pdf/tests/fixtures/phone-samsung.jpg}", "{f:" + NASTY + "}"]),
    ("img2pdf", ["--json", "{r:apps/img2pdf/tests/fixtures/phone-samsung.jpg}", "-o", "{f:}"]),
    ("img2pdf", ["--json", "{r:apps/img2pdf/tests/fixtures/lossy.webp}", "-o", "{f:}"]),
    ("stampcut", ["{r:apps/stampcut/tests/fixtures/seal-round-scan.png}", "--json", "-o", "{f:}"]),
    ("stampcut", ["{f:" + NASTY + "}", "--json", "-o", "{f:}"]),
    ("stampcut", ["inspect", "{r:apps/stampcut/tests/fixtures/seal-square-photo.jpg}"]),
    ("inkmask", ["{f:P5\n4 4\n255\n" + "\x7f" * 5 + "\x05\x05\x7f\x7f\x05\x05" + "\x7f" * 5 + "}", "{f:}", "--json"]),
    ("inkmask", ["{f:" + NASTY + "}", "{f:}", "--json"]),
    ("sheetform", ["convert", "{r:crates/sheetform/tests/data/sources/b-legacy.csv}",
                   "{r:crates/sheetform/tests/data/recipes/b-upload.json}", "-o", "{f:}", "--json"]),
    ("sheetform", ["convert", "{r:crates/sheetform/tests/data/sources/b-legacy.csv}", "{f:" + NASTY + "}", "--json"]),
    ("sheetform", ["inspect", "--json", "{f:이름," + NASTY.replace(",", "") + "\n1,2\n}"]),
    ("sheetform", ["form", "--json", "{r:crates/sheetform/tests/data/forms/invoice-form.xlsx}"]),
    # Rosters and titles refuse control characters (exit 2), so these carry the rest.
    ("drawproof", ["roster", "--json", "{f:김민준\n" + PRINTABLE + "\n김민준\n}"]),
    ("drawproof", ["verify", "--json", "{f:" + NASTY + "}"]),
    ("drawproof", ["announce", "--json", "--title", PRINTABLE, "--roster", "{f:a\nb\n}",
                   "--secret", "00112233445566778899aabbccddeeff", "--order"]),
    ("pdfmerge", ["info", "--json", "{r:crates/pdfmerge/tests/data/lo-portrait.pdf}", "{f:" + NASTY + "}"]),
    ("pdfpages", ["info", "--json", "{r:crates/pdfpages/tests/data/bad-offsets.pdf}"]),
    ("pdfpages", ["info", "--json", "{f:" + NASTY + "}"]),
    ("pdfpages", ["images", "--json", "{r:crates/pdfpages/tests/data/reportlab.pdf}"]),
    ("pdfpages", ["revisions", "--json", "{r:crates/pdfpages/tests/data/incremental3-xs.pdf}"]),
    ("pdfpages", ["revisions", "--json", "{f:" + NASTY + "}"]),
    ("kakaolog", ["--json", "{r:crates/kakaolog/tests/data/android-ko-pasted.txt}"]),
    ("kakaolog", ["--json", "{f:[" + NASTY + "] [오후 3:04] " + NASTY + "\n[x] [오후 3:05] " + NASTY + "\n}"]),
    ("kakaolog", ["--json", "{f:" + NASTY + "}"]),
    ("chatlog", ["--json", "{r:apps/chatlog/tests/fixtures/pc-ko.txt}"]),
    ("chatlog", ["--json", "--hide", NASTY, "--find", NASTY, "{f:[" + NASTY + "] [오후 3:04] " + NASTY + "\n[x] [오후 3:05] " + NASTY + "\n}"]),
    ("chatlog", ["--json", "{f:" + NASTY + "}"]),
    ("doctext", ["--json", "--revisions", "show", "{r:crates/doctext/tests/data/hand-word.docx}",
                 "{r:crates/doctext/tests/data/old-word.doc}"]),
    ("doctext", ["--json", "{f:" + NASTY + "\n" + NASTY + "}"]),
    ("doctext", ["--sniff", "--json", "{f:" + NASTY + "}", "{r:crates/doctext/tests/data/hand-hangul.hwpx}"]),
    ("tplfill", ["fields", "--json", "{r:crates/tplfill/tests/data/word-merge.docx}"]),
    ("tplfill", ["fields", "--json", "{f:" + NASTY + "}"]),
    ("tplfill", ["preview", "--json", "{r:crates/tplfill/tests/data/hangul-click.hwpx}",
                 "{f:이름,보호자,비고\n\"" + NASTY.replace('"', '""') + "\",,x\n}"]),
    ("maskcheck", ["image", "--json", "{r:crates/maskcheck/tests/data/mosaic-8.pgm}"]),
    ("maskcheck", ["image", "--json", "--box", "12,12,204,38", "{r:crates/maskcheck/tests/data/opaque-q85.pgm}"]),
    ("maskcheck", ["image", "--json", "{f:" + NASTY + "}"]),
    ("maskcheck", ["thumb", "--json", "--box", "239,117,102,19", "{r:crates/maskcheck/tests/data/thumb-main.pgm}",
                   "{r:crates/maskcheck/tests/data/thumb-old.pgm}"]),
    ("maskcheck", ["pdflog", "--json", "{r:crates/maskcheck/tests/data/trap-ocr-layer.json}"]),
    ("maskcheck", ["pdflog", "--json", "{f:" + NASTY + "}"]),
    ("maskcheck", ["revdiff", "--json", "{f:" + NASTY + "}", "{f:a}"]),
    ("safecopy", ["check", "--json", "{r:crates/safecopy/tests/data/pdf/trap-libreoffice-shape.pdf}",
                  "{r:crates/safecopy/tests/data/photo/card-photo.jpg}", "{r:crates/safecopy/tests/data/photo/ok-opaque.jpg}"]),
    ("safecopy", ["check", "--json", "{f:" + NASTY + "}", "{f:%PDF-1.7\n" + NASTY + "}"]),
    ("photosort", ["plan", "--json", "{r:apps/photosort/tests/fixtures/album}"]),
    ("photosort", ["plan", "--json", "--folders", "flat", "{f:" + NASTY + "}", "{r:apps/photosort/tests/fixtures/album/phone/IMG_0001.JPG}"]),
    ("checkdigit", ["check", "-s", "luhn", "--json", NASTY, "79927398713", "7992739871" + NASTY]),
    ("checkdigit", ["gen", "-s", "iban", "--json", "GBWEST12345698765432", NASTY]),
    ("checkdigit", ["profile", "-s", "luhn", "-n", "4..5", "--json"]),
    ("checkdigit", ["code", "--json", "{r:research/checkdigit/codes/q10_L3_all.txt}"]),
    ("checksum", ["hd", "--json", "-n", "8", "crc32", NASTY, "0x1edc6f41"]),
    ("checksum", ["witness", "--json", "{f:poly=0x04c11db7 width=32 weight=3 degree=91639\nexps=0,41678,91639\n}", "{f:" + NASTY + "}"]),
    ("httpcache", ["--json", "--compare", "-R", "Cache-Control: max-age=60, " + NASTY, "-R", "Set-Cookie: " + NASTY, "--after", "90"]),
    ("httpcache", ["--json", "{f:HTTP/1.1 200 OK\r\nCache-Control: no-cache=\"" + NASTY.replace('"', "") + "\"\r\nExpires: " + NASTY + "\r\n\r\n}"]),
    ("httpcache", ["--json", "--scenario", "{f:" + json.dumps({"id": NASTY, "response": {"headers": [["Vary", NASTY], ["Cache-Control", "max-age=9"]]},
                                                               "next": {"headers": [[NASTY, NASTY]]}, "after": 1}) + "\n{\"response\": 7}\n}"]),
    ("hwpconv", ["report", "--json", "{r:crates/hwpconv/tests/data/보도자료.hwp}", "{f:" + NASTY + "}"]),
    ("surveystat", ["--json", "--by", "2", "{r:crates/surveystat/tests/data/form06.csv}", "{r:crates/surveystat/tests/data/google-shape.csv}"]),
    ("surveystat", ["--json", "--options", "2=" + NASTY + "|b", "{f:" + NASTY + ",\"q, " + NASTY + "\"\n" + NASTY + ",\"" + NASTY + ", b\"\nx,b\n}"]),
    ("surveystat", ["--json", "{f:a,\"" + NASTY + "}"]),
    ("pdftext", ["info", "--json", "{r:crates/pdftext/tests/data/cmaps.dump}", "{f:" + NASTY + "}"]),
    ("pdftext", ["lines", "--json", "{r:crates/pdftext/tests/data/rotated.dump}"]),
    ("pdftext", ["tables", "--json", "{r:crates/pdftext/tests/data/lo_merged.dump}"]),
    ("vidshrink", ["info", "--json", "{r:apps/vidshrink/tests/fixtures/portrait.mp4}", "{f:" + NASTY + "}"]),
    ("vidshrink", ["plan", "--json", "--size", "0.02", "{r:apps/vidshrink/tests/fixtures/land.mp4}"]),
    ("vidshrink", ["check", "--json", "{r:apps/vidshrink/tests/fixtures/land.mp4}", "{f:" + NASTY + "}"]),
    ("pseudocheck", ["--json", "--qi", "나이:age,주소:region", "--sensitive", "비고", "{f:나이,주소,비고\n34,서울 종로구," + NASTY.replace(",", "") + "\n35," + NASTY.replace(",", "") + ",x\n}"]),
    ("surveyreport", ["--json", "--by", "학년", "{r:crates/surveyreport/tests/data/survey_utf8.csv}"]),
    ("surveyreport", ["--json", "--title", NASTY, "--options", "2=" + NASTY + "|b", "{f:학년,\"q, " + NASTY + "\",말\n1학년,\"" + NASTY + ", b\",010-1234-5678 " + NASTY.replace(",", "") + "\n2학년,b,x\n}"]),
    ("simdoc", ["--json", "{f:" + NASTY + " 기후 변화는 먼 미래의 일이 아니라 지금 우리 생활을 바꾸고 있는 현실이다}",
                "{f:" + NASTY + "\n기후변화는 먼 미래의 일이 아니라, 지금 우리 생활을 바꾸고 있는 현실이다!}", "{f:" + NASTY + "}"]),
    ("simdoc", ["--json", "--exclude", "{f:" + NASTY + "}", "{f:" + NASTY + "}", "{f:" + PRINTABLE + "}"]),
    ("kanon", ["--json", "--qi", "나이:age,주소:region", "--sensitive", "비고", "--l", "2",
               "{f:나이,주소,비고\n34,서울 종로구," + NASTY + "\n35," + NASTY + ",x\n" + NASTY + ",부산 중구,y\n}"]),
    ("kanon", ["--json", "--qi", NASTY + ":keep", "{f:\"" + NASTY.replace('"', '""') + "\"\n\"" + NASTY.replace('"', '""') + "\n}"]),
    ("kanon", ["--json", "--qi", "나이:age,성별:keep,주소:region,진료일:date", "--sensitive", "진단", "--id", "번호",
               "--l", "2", "{r:crates/kanon/tests/data/people300.csv}"]),
    ("composespec", ["config", "--json", "-f", "{f:services:\n  web:\n    image: " + json.dumps(NASTY) +
                     "\n    environment: [" + json.dumps("X=${UNSET_" + "CLI}") + "]\n    deploy: {mode: global}\n}"]),
    ("composespec", ["config", "--json", "-f", "{f:" + NASTY + "}"]),
    ("wheeltags", ["check", "--json", "--python", "3.12", "--platform", "manylinux2014_x86_64", NASTY,
                   "numpy-2.3.0-cp312-cp312-manylinux_2_28_x86_64.whl", "dist/" + NASTY + "-1.0-py3-none-any.whl"]),
    ("wheeltags", ["parse", "--json", NASTY, "foo-01.0-py3-none-any.whl"]),
    ("wheeltags", ["select", "--json", "--python", "3.12", "--platform", "win_amd64", "foo-1.0-py3-none-any.whl", NASTY,
                   "foo-1.1-cp312-cp312-win_amd64.whl", "bar-1.0-cp312-cp312-macosx_11_0_arm64.whl"]),
    ("wheeltags", ["tags", "--json", "--limit", "3", "--pip", "--python", "3.12", "--platform", "manylinux_2_28_x86_64"]),
    ("seqcov", ["verify", "--json", "{r:crates/seqcov/catalog/t3/v10.sca}", "{f:" + NASTY + "}"]),
    ("dutyroster", ["solve", "--json", "--polls", "100", "{f:" + json.dumps({"start": "2027-01-01", "days": 3, "shifts": [{"code": "D", "name": NASTY}],
                                                                           "people": [{"name": NASTY}, {"name": "b"}], "cover": {"D": {"min": 1}}}) + "}"]),
    ("dutyroster", ["check", "--json", "{f:" + json.dumps({"start": "2027-01-01", "days": 3, "shifts": [{"code": "D", "name": "낮"}],
                                                          "people": [{"name": NASTY}, {"name": "b"}], "cover": {"D": {"min": 1}}}) + "}",
                    "{f:" + json.dumps({"rows": [["D", "O", "D"], ["O", "O", "O"]]}) + "}"]),
    ("seqcov", ["verify", "--json", "-t", "2", "{f:" + NASTY.replace("\t", " ") + " b\nb " + NASTY.replace("\t", " ") + "\n}"]),
    ("protocanon", ["check", "--descriptor", "{r:crates/protocanon/tests/data/torture.pb}", "--type", "pc3.Small", "--json",
                    "{f:\x08\x01}", "{f:" + NASTY + "}", "{f:\x08}"]),
    ("protocanon", ["check", "--descriptor", "{r:crates/protocanon/tests/data/torture.pb}", "--type", "pc3.Small", "--hex", "--json",
                    "{f:0801}", "{f:" + NASTY + "}", "{f:4a0410010801}"]),
]

# Binaries whose --json keeps its own shape (CLI.md says why). Any other binary
# whose --help offers --json must have a JSON_CASES entry.
JSON_OWN = {
    "ignorespec": "why --json follows git check-ignore: no ok, one judgment per path",
    "patchguard": "apply --json is all or nothing: one object for the run",
    "mdparse": "--json is the parsed document tree, an output format, not a report",
    "hwp5read": "--json is the document read from the .hwp file, an output format, not a report",
    "xlsxread": "--json is the workbook's sheets and cells, an output format, not a report",
    "xlslegacy": "--json is the old .xls workbook's sheets and cells (xlsxread's shape), an output format, not a report",
    "devfacts": "tools --json is the MCP tools/list catalog; there is no input",
    "aidoc": "show --json is what the page shows (preview, clean text, summary, 공문 check), the WASM's own object",
}


def check_json(binary, args, bindir, tmp):
    import tempfile
    argv = []
    for a in args:
        if a.startswith("{r:") and a.endswith("}"):
            argv.append(os.path.join(ROOT, a[3:-1]))
        elif a.startswith("{f:") and a.endswith("}"):
            fd, path = tempfile.mkstemp(dir=tmp)
            os.write(fd, a[3:-1].encode())
            os.close(fd)
            argv.append(path)
        else:
            argv.append(a)
    rc, out, err = run(os.path.join(bindir, binary), argv, "null")
    shown = " ".join(args)[:60]
    if rc not in (0, 1):
        return [f"--json {shown!r}: exit {rc}, want 0 or 1 ({err.strip()[:120]})"]
    fails = []
    # Split on "\n" only: U+2028 and U+2029 may appear raw inside JSON strings.
    lines = [l for l in out.split("\n") if l]
    oks = []
    if not lines:
        fails.append(f"--json {shown!r}: no output")
    for line in lines:
        try:
            obj = json.loads(line)
        except ValueError as e:
            fails.append(f"--json {shown!r}: not JSON ({e}): {line[:120]}")
            continue
        oks.append(isinstance(obj, dict) and obj.get("ok") is True)
        if not isinstance(obj, dict) or not isinstance(obj.get("ok"), bool) or "input" not in obj:
            fails.append(f"--json {shown!r}: a line without \"input\" and a boolean \"ok\": {line[:120]}")
        for f in obj.get("findings", []) if isinstance(obj, dict) else []:
            if not (isinstance(f, dict) and f.get("severity") in ("low", "medium", "high")
                    and isinstance(f.get("rule"), str) and "/" in f["rule"] and isinstance(f.get("message"), str)):
                fails.append(f"--json {shown!r}: a finding without rule, severity low|medium|high, message: {f}")
    if oks and rc == 1 and all(oks):
        fails.append(f"--json {shown!r}: exit 1 but every line says ok")
    if oks and rc == 0 and not all(oks):
        fails.append(f"--json {shown!r}: exit 0 but a line says not ok")
    return fails


def check_hosted(tool, bindir):
    """`proofkit TOOL ARGS` must be `TOOL ARGS`: the same help (the command
    named `proofkit TOOL`, columns aside), `--version` naming proofkit TOOL,
    and the same usage error with a "Try 'proofkit TOOL --help'" line."""
    proofkit = os.path.join(bindir, "proofkit")
    alone = os.path.join(bindir, tool)
    fails = []
    hosted = f"proofkit {tool}"

    def same(text):
        return re.sub(r"[ \t]+", " ", text.replace(hosted, tool))

    rc, out, err = run(proofkit, [tool, "--help"], "block")
    rc2, out2, _ = run(alone, ["--help"], "block")
    if rc != 0 or err != "":
        fails.append(f"{hosted} --help exits {rc} (stderr {err[:80]!r})")
    elif same(out) != same(out2):
        fails.append(f"{hosted} --help is not {tool} --help")
    elif hosted not in out:
        fails.append(f"{hosted} --help does not name '{hosted}'")
    rc, out_h, _ = run(proofkit, [tool, "-h"], "block")
    if rc != 0 or out_h != out:
        fails.append(f"{hosted} -h differs from --help")
    rc, out, _ = run(proofkit, [tool, "--version"], "block")
    if rc != 0 or not re.fullmatch(re.escape(hosted) + r" \S+\n", out):
        fails.append(f"{hosted} --version prints {out!r} (exit {rc})")
    rc, out, err = run(proofkit, [tool, "--no-such-option"], "block")
    rc2, out2, err2 = run(alone, ["--no-such-option"], "block")
    if (rc, out) != (rc2, out2) or err.replace(hosted, tool) != err2:
        fails.append(f"{hosted} --no-such-option: exit {rc}, stderr {err[:120]!r}; {tool}: exit {rc2}, stderr {err2[:120]!r}")
    elif f"Try '{hosted} --help'" not in err and f"Try '{tool} --help'" in err2:
        fails.append(f"{hosted} --no-such-option does not say Try '{hosted} --help'")
    return fails


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    build = "--no-build" not in sys.argv
    if build:
        subprocess.run(["cargo", "build", "--workspace", "--bins", "-q"], cwd=ROOT, check=True)
    bindir = os.path.join(ROOT, "target", "debug")
    bins = [b for b in metadata() if not args or b[0] in args]
    if args and len(bins) != len(set(args)):
        known = {b[0] for b in bins}
        sys.exit(f"unknown binaries: {' '.join(sorted(set(args) - known))}")
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
        results = list(ex.map(lambda b: check(*b, bindir), bins))
    import tempfile
    # `proofkit <tool>` runs each developer tool's own command line.
    if any(b[0] == "proofkit" for b in bins):
        listed = subprocess.run([os.path.join(bindir, "proofkit"), "list", "--json", "tools"],
                                capture_output=True, text=True, check=True).stdout
        tools = [t["name"] for t in json.loads(listed)["tools"]]
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
            hosted = [f for fs in ex.map(lambda t: check_hosted(t, bindir), tools) for f in fs]
        for binary, crate, fails in results:
            if binary == "proofkit":
                fails.extend(hosted)
        print(f"cli-conformance: proofkit runs {len(tools)} tools as subcommands, {len(tools) - len({f.split()[1] for f in hosted})} the same as their own binaries")
    with tempfile.TemporaryDirectory() as tmp:
        names = {b[0] for b in bins}
        for binary, crate, fails in results:
            for b, a in JSON_CASES:
                if b == binary and b in names:
                    fails.extend(check_json(b, a, bindir, tmp))
    bad = 0
    for binary, crate, fails in results:
        if fails:
            bad += 1
            print(f"FAIL {binary} ({crate})")
            for f in fails:
                print(f"     {f}")
        else:
            print(f"ok   {binary}")
    print(f"cli-conformance: {len(results) - bad}/{len(results)} binaries pass")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
