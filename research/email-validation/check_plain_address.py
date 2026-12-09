#!/usr/bin/env python3
"""Check the plain-address gate of skills/email-validation against emailguard.

    python3 research/email-validation/check_plain_address.py [--corpus FILE.hex]

Reads the Python, JavaScript, Go, Java, PHP and Ruby code blocks of
skills/email-validation/reference/plain-address.md (so the code in the skill is the code
that is tested), runs each on every string of emailguard's corpus (110,618 strings,
`cargo run --release -p emailguard --example corpus`), and requires:

  1. all six versions accept the same strings and return the same address for each;
  2. every accepted string is a valid RFC 5321 Mailbox (`emailguard check`) whose only
     hazard, if any, is `punycode` (an xn-- label);
  3. every model of `emailguard desync` that accepts it reads the same local part and
     domain, and the address it returns parses back to the same mailbox; the only allowed
     difference is a local part that differs in case alone (email-validator lower-cases
     RFC 2142 role names such as Postmaster@);
  4. the cases in skills/email-validation/fixtures/allowlist-cases.txt get the decision
     written next to them, for the company domain corp.example.

Needs python3 (3.10+), node, go, java (11+, single-file source launch), php (8.0+), ruby,
and cargo to build emailguard. No network. Exit status 0 when every check passes, 1
otherwise, 2 when a tool is missing.
"""

import argparse
import collections
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SKILL = os.path.join(ROOT, "skills", "email-validation")
DOC = os.path.join(SKILL, "reference", "plain-address.md")
CASES = os.path.join(SKILL, "fixtures", "allowlist-cases.txt")
EMAILGUARD = os.path.join(ROOT, "target", "release", "emailguard")
COMPANY = "corp.example"

# Each driver reads one hex-encoded UTF-8 string per line (an empty line is the empty
# string) and prints the hex of the returned address, or "-".
DRIVERS = {
    "python": ("plain.py", """

import sys as _sys
for _line in _sys.stdin:
    _r = plain_address(bytes.fromhex(_line.strip()).decode("utf-8"))
    print("-" if _r is None else _r.encode("utf-8").hex())
""", lambda d, f: ["python3", "-I", f]),
    "js": ("plain.js", """

const _lines = require("fs").readFileSync(0, "utf8").split("\\n");
_lines.pop();
const _out = [];
for (const _l of _lines) {
  const _r = plainAddress(Buffer.from(_l, "hex").toString("utf8"));
  _out.push(_r === null ? "-" : Buffer.from(_r, "utf8").toString("hex"));
}
process.stdout.write(_out.join("\\n") + "\\n");
""", lambda d, f: ["node", f]),
    "go": ("plain.go", None, None),
    "java": ("EmailAddresses.java", None, None),
    "php": ("plain.php", """

$_out = [];
while (($_l = fgets(STDIN)) !== false) {
    $_l = trim($_l);
    $_r = plain_address(hex2bin($_l));
    $_out[] = $_r === null ? '-' : bin2hex($_r);
}
echo implode("\\n", $_out), "\\n";
""", lambda d, f: ["php", "-n", f]),
    "ruby": ("plain.rb", """

$stdout.sync = false
STDIN.each_line do |l|
  l = l.strip
  r = plain_address([l].pack("H*").force_encoding("UTF-8"))
  puts(r.nil? ? "-" : r.unpack1("H*"))
end
""", lambda d, f: ["ruby", "--disable-gems", "-ruri", f]),
}

GO_MAIN = """package main

import (
	"bufio"
	"encoding/hex"
	"fmt"
	"os"
	"strings"
)

func main() {
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<20)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for in.Scan() {
		line := strings.TrimSpace(in.Text())
		b, err := hex.DecodeString(line)
		if err != nil {
			panic(err)
		}
		r := PlainAddress(string(b))
		if r == "" {
			fmt.Fprintln(out, "-")
		} else {
			fmt.Fprintln(out, hex.EncodeToString([]byte(r)))
		}
	}
}
"""

JAVA_MAIN = """
class Main {
    public static void main(String[] args) throws Exception {
        java.io.BufferedReader in = new java.io.BufferedReader(
            new java.io.InputStreamReader(System.in, java.nio.charset.StandardCharsets.US_ASCII));
        StringBuilder out = new StringBuilder();
        java.util.HexFormat hex = java.util.HexFormat.of();
        for (String line; (line = in.readLine()) != null; ) {
            line = line.trim();
            String r = EmailAddresses.plainAddress(
                new String(hex.parseHex(line), java.nio.charset.StandardCharsets.UTF_8));
            out.append(r == null ? "-" : hex.formatHex(r.getBytes(java.nio.charset.StandardCharsets.UTF_8))).append('\\n');
        }
        System.out.print(out);
    }
}
"""


def blocks(path):
    """The fenced code blocks of a Markdown file, by info string (first block of each)."""
    text = open(path, encoding="utf-8").read()
    found = {}
    for m in re.finditer(r"^```(\w+)\n(.*?)^```$", text, re.S | re.M):
        found.setdefault(m.group(1), m.group(2))
    return found


def run(cmd, stdin, cwd=None):
    p = subprocess.run(cmd, input=stdin, stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=cwd)
    if p.returncode not in (0, 1):
        sys.stderr.write(p.stderr.decode("utf-8", "replace"))
        raise SystemExit(f"{' '.join(cmd)}: exit {p.returncode}")
    return p.stdout


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--corpus", help="hex corpus file (default: generate it with cargo)")
    args = ap.parse_args()

    for tool in ("python3", "node", "go", "java", "php", "ruby", "cargo"):
        if shutil.which(tool) is None:
            print(f"check_plain_address: {tool} not found", file=sys.stderr)
            return 2

    code = blocks(DOC)
    want = {"python", "js", "go", "java", "php", "ruby"}
    if not want <= set(code):
        print(f"check_plain_address: {DOC} lacks blocks {sorted(want - set(code))}", file=sys.stderr)
        return 1

    subprocess.run(["cargo", "build", "-q", "--release", "-p", "emailguard"], cwd=ROOT, check=True)
    tmp = tempfile.mkdtemp(prefix="plain-address-")
    try:
        corpus_path = args.corpus or os.path.join(tmp, "corpus.hex")
        if not args.corpus:
            subprocess.run(["cargo", "run", "-q", "--release", "-p", "emailguard", "--example", "corpus",
                            "--", corpus_path], cwd=ROOT, check=True)
        corpus_hex = open(corpus_path, "rb").read()
        hex_lines = corpus_hex.decode().split("\n")
        if hex_lines and hex_lines[-1] == "":
            hex_lines.pop()
        corpus = [bytes.fromhex(l).decode("utf-8") for l in hex_lines]  # "" is a corpus string too

        outputs = {}
        for lang, (name, driver, cmd) in DRIVERS.items():
            d = os.path.join(tmp, lang)
            os.makedirs(d)
            f = os.path.join(d, name)
            if lang == "go":
                open(f, "w").write(code["go"].replace("package email", "package main", 1))
                open(os.path.join(d, "main.go"), "w").write(GO_MAIN)
                open(os.path.join(d, "go.mod"), "w").write("module plain\n\ngo 1.21\n")
                subprocess.run(["go", "build", "-o", "plain"], cwd=d, check=True,
                               env={**os.environ, "GOFLAGS": "-mod=mod", "GOTOOLCHAIN": "local"})
                command = [os.path.join(d, "plain")]
            elif lang == "java":
                open(f, "w").write(code["java"] + JAVA_MAIN)
                subprocess.run(["javac", "-nowarn", "-d", d, f], check=True)
                command = ["java", "-cp", d, "Main"]
            else:
                open(f, "w").write(code[lang] + driver)
                command = cmd(d, f)
            out = run(command, corpus_hex).decode().split("\n")
            if out and out[-1] == "":
                out.pop()
            if len(out) != len(corpus):
                print(f"{lang}: {len(out)} results for {len(corpus)} strings", file=sys.stderr)
                return 1
            outputs[lang] = [None if o == "-" else bytes.fromhex(o).decode("utf-8") for o in out]

        failures = 0
        base = outputs["python"]
        differ = 0
        for lang, res in outputs.items():
            diff = [i for i, (a, b) in enumerate(zip(base, res)) if a != b]
            if diff:
                failures += 1
                differ += 1
                i = diff[0]
                print(f"FAIL {lang} differs from python on {len(diff)} strings, first {corpus[i]!r}: "
                      f"{base[i]!r} vs {res[i]!r}")
        accepted = [(s, r) for s, r in zip(corpus, base) if r is not None]
        print(f"{len(corpus)} corpus strings: " + ("the six versions return the same for each"
              if not differ else f"{differ} version(s) differ from python")
              + f"; python accepts {len(accepted)}")

        lines = "".join(s + "\n" for s, _ in accepted).encode()
        hazards = collections.Counter()
        before = failures
        for line in run([EMAILGUARD, "check", "--json"], lines).decode().splitlines():
            d = json.loads(line)
            if not d["rfc5321"]["valid"]:
                failures += 1
                print(f"FAIL accepted but not a valid RFC 5321 Mailbox: {d['input']!r}")
            for h in d["hazards"]:
                hazards[h["kind"]] += 1
                if h["kind"] != "punycode":
                    failures += 1
                    print(f"FAIL accepted with hazard {h['kind']}: {d['input']!r}")
        print(("every accepted string is RFC 5321 valid" if failures == before else "some accepted strings fail")
              + f"; hazards: {dict(hazards) or 'none'}")

        role_case = 0
        before = failures
        for line in run([EMAILGUARD, "desync", "--json"], lines).decode().splitlines():
            d = json.loads(line)
            readings = {(m["local"], m["domain"]) for m in d["models"] if m["reading"] == "accept"}
            unstable = [m["model"] for m in d["models"] if m["stable"] is False]
            if unstable:
                failures += 1
                print(f"FAIL {d['input']!r}: returned address does not parse back in {unstable}")
            if len(readings) > 1:
                if len({(l.lower(), dom) for l, dom in readings}) == 1:
                    role_case += 1
                else:
                    failures += 1
                    print(f"FAIL {d['input']!r}: models read {sorted(readings)}")
        if failures == before:
            print(f"every accepting model reads the same mailbox ({role_case} differ in local-part case only)")

        # The allow-list cases: "accept <address>" / "reject <address>", \\xHH escapes allowed.
        ns = {}
        exec(code["python"], ns)
        n = 0
        before = failures
        for raw in open(CASES, encoding="utf-8"):
            raw = raw.rstrip("\n")
            if not raw or raw.startswith("#"):
                continue
            want_s, _, value = raw.partition(" ")
            value = value.encode("latin-1", "backslashreplace").decode("unicode_escape") \
                if "\\" in value else value
            addr = ns["plain_address"](value)
            got = "accept" if addr is not None and addr.split("@")[1] == COMPANY else "reject"
            n += 1
            if got != want_s:
                failures += 1
                print(f"FAIL allowlist-cases: {value!r} is {got}ed, the file says {want_s}")
        if failures == before:
            print(f"{n} allow-list cases get the decision the fixture states")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    print("ok" if failures == 0 else f"{failures} failure(s)")
    return 0 if failures == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
