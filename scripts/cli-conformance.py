#!/usr/bin/env python3
"""Check every proofworks binary against the CLI conventions in CLI.md.

    scripts/cli-conformance.py              build all binaries, then check them
    scripts/cli-conformance.py --no-build   check binaries already in target/debug
    scripts/cli-conformance.py fnv jcs      check only these binaries

Every check runs with a 5 second limit. Standard input is a pipe that never
delivers data, so a binary that reads its input before handling `--help`
hangs and fails, and the no-argument check runs on a pseudo-terminal, the way
a person first types the command. Exit 0 when every binary passes.
"""

import concurrent.futures
import json
import os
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


def check(binary, crate, version, crate_dir, bindir):
    path = os.path.join(bindir, binary)
    fails = []

    def expect(cond, what):
        if not cond:
            fails.append(what)

    rc, help_out, err = run(path, ["--help"], "block")
    expect(rc is not None, "--help hangs (reads standard input before handling --help)")
    expect(rc == 0, f"--help exits {rc}, want 0")
    expect("usage:" in help_out, "--help prints no 'usage:' on stdout")
    expect(binary in help_out, f"--help does not name '{binary}'")
    expect("exit status" in help_out, "--help does not describe the exit status")
    expect(err == "", "--help writes to stderr")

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
    expect("usage:" in err, "no arguments on a terminal: no usage on stderr")

    rc, _, _ = run(path, [], "null")
    expect(rc is not None, "no arguments with empty standard input: hangs")
    expect(rc in (0, 1, 2), f"no arguments with empty standard input exits {rc}, want 0, 1 or 2")

    copy = os.path.join(crate_dir, "src", "cli_std.rs")
    if not os.path.exists(copy):
        fails.append(f"{os.path.relpath(copy, ROOT)} is missing (run scripts/cli-sync.sh)")
    elif open(copy, "rb").read() != open(STD, "rb").read():
        fails.append(f"{os.path.relpath(copy, ROOT)} differs from scripts/cli_std.rs (run scripts/cli-sync.sh)")
    return binary, crate, fails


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
