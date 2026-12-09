#!/usr/bin/env python3
"""Run every oracle implementation over the corpus and write (or check) the record.

  oracles.py CORPUS --write RECORD     regenerate the record
  oracles.py CORPUS --check RECORD     regenerate in memory, require equality

The record is JSON: {"corpus_sha256", "impls": [{"name", "version", "results"}]},
with one result per line: [1, type, body_hex(, extra)] or [0, error].
Versions are part of the record, so a different implementation version is
reported as drift rather than silently compared.
"""
import hashlib
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
DIR = os.environ.get("DUG_ORACLES", os.path.join(os.environ.get("TMPDIR", "/tmp"), "dug-oracles"))


def sh(*cmd):
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout


def version_of(pkg):
    return json.load(open(os.path.join(DIR, "node_modules", pkg, "package.json")))["version"]


def run_all(corpus_path):
    impls = []
    py = json.loads(sh(sys.executable, "-I", os.path.join(HERE, "run_python.py"), corpus_path))
    impls.append(("python-urllib", "CPython " + sys.version.split()[0], py))
    php = json.loads(sh("php", os.path.join(HERE, "run_php.php"), corpus_path))
    phpv = sh("php", "-r", "echo PHP_VERSION;")
    impls.append(("php-data-wrapper", "PHP " + phpv, php))
    js = json.loads(sh("node", os.path.join(HERE, "run_js.mjs"), corpus_path, os.path.join(DIR, "node_modules")))
    nodev = sh("node", "-e", "process.stdout.write(process.version + ' undici ' + process.versions.undici)")
    impls.append(("axios", "axios " + version_of("axios"), js["axios"]))
    impls.append(("node-fetch", "node-fetch " + version_of("node-fetch") + " (data-uri-to-buffer "
                  + version_of("data-uri-to-buffer") + ")", js["node-fetch"]))
    rust = json.loads(sh(os.path.join(DIR, "target", "release", "data-url-oracle"), corpus_path))
    impls.append(("rust-data-url", "data-url 0.3.2", rust))
    impls.append(("node-fetch-undici", "Node " + nodev, js["node-fetch-undici"]))
    bun = json.loads(sh("bun", os.path.join(HERE, "run_js.mjs"), corpus_path))
    impls.append(("bun-fetch", "Bun " + sh("bun", "--version").strip(), bun["bun-fetch"]))
    chrome = json.loads(sh("node", os.path.join(HERE, "run_chromium.mjs"), corpus_path))
    impls.append(("chromium-fetch", "Chromium " + chrome["version"], chrome["chromium-fetch"]))
    impls.append(("jsdom-data-urls", "data-urls " + version_of("data-urls") + " (whatwg-url "
                  + version_of("whatwg-url") + ")", js["jsdom-data-urls"]))
    return impls


def render(corpus_path, impls):
    sha = hashlib.sha256(open(corpus_path, "rb").read()).hexdigest()
    parts = ['{"corpus_sha256": "%s", "impls": [' % sha]
    blocks = []
    for name, version, rows in impls:
        body = ",\n".join(json.dumps(r, ensure_ascii=True) for r in rows)
        blocks.append('{"name": %s, "version": %s, "results": [\n%s\n]}' % (json.dumps(name), json.dumps(version), body))
    parts.append(",\n".join(blocks))
    parts.append("]}\n")
    return "\n".join(parts)


def main():
    corpus_path, mode, record = sys.argv[1], sys.argv[2], sys.argv[3]
    n = len(json.load(open(corpus_path)))
    impls = run_all(corpus_path)
    for name, version, rows in impls:
        assert len(rows) == n, (name, len(rows), n)
        ok = sum(1 for r in rows if r[0] == 1)
        print(f"  {name:18} {version:40} {ok}/{n} accepted")
    text = render(corpus_path, impls)
    if mode == "--write":
        open(record, "w").write(text)
        print(f"wrote {record}")
    else:
        old = open(record).read()
        if old != text:
            a, b = old.splitlines(), text.splitlines()
            diffs = [(i, x, y) for i, (x, y) in enumerate(zip(a, b)) if x != y][:10]
            print("ORACLE DRIFT: regenerated record differs from", record)
            for i, x, y in diffs:
                print(f"  line {i + 1}:\n    recorded {x}\n    now      {y}")
            sys.exit(1)
        print(f"all {len(impls)} implementations reproduce {record} byte for byte")


if __name__ == "__main__":
    main()
