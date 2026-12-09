#!/usr/bin/env python3
"""Derive the Cargo, Python and Go test lockfiles from the tool-generated
fixtures: tampered copies (each must raise its signals) and edge cases (each
must be read, or refused, exactly as the tool reads it).

usage: python3 -I tamper.py DATA_DIR      (DATA_DIR: crates/lockdiff/tests/data)

Reads cargo/cargo-new-v4.lock, python/{uv,poetry,pdm}-new.lock,
python/pip-new.txt, go/gomod-new.mod and go/gosum-new.sum (written by cargo,
uv, Poetry, PDM, uv pip compile and go mod tidy), applies one documented text
edit per case and writes

  tampered/<case>.<ext>   + tampered/cases.tsv   case, the fixture it edits,
                            the signals the change must raise in report order
                            (crates/lockdiff/tests/formats.rs)
  edge/<case>.<ext>       + edge/cases.tsv       case, the fixture project the
                            tool needs, what the edit probes; the tool oracles
                            (cargo/inventory.py, python/inventory.py, go)
                            read every edge and tampered file except the Cargo
                            tampered ones, which cargo refuses outright: it
                            checks every checksum and source against the index
                            ("unable to verify that `memchr v2.7.4` is the same
                            as when the lockfile was generated")

Every edit is checked to apply exactly once, so a regenerated fixture that
moved the edited text fails here instead of producing a silent no-op.
"""
import os
import sys

OLD_MEMCHR = "8640c5d730cb13ebd907d8d04b52f55ac9a2eec55b440c8ae2b7e9e21e7b2c8b"  # sha256 of another crate file
OTHER_SHA = "c" * 64
EVIL_INDEX = "https://pypi.evil.example/simple"


def once(text, old, new, case):
    n = text.count(old)
    if n != 1:
        sys.exit(f"tamper.py: {case}: expected one {old!r}, found {n}")
    return text.replace(old, new)


def block(text, start, end_marker, case):
    """The text from `start` (unique) up to and including the next end_marker."""
    if text.count(start) != 1:
        sys.exit(f"tamper.py: {case}: expected one {start!r}")
    i = text.index(start)
    j = text.index(end_marker, i + len(start)) + len(end_marker)
    return text[i:j]


# --- signal cases: (case, fixture, extension, edit, signals) --------------------

def cargo_cases(t):
    memchr = 'checksum = "78ca9ab1a0babb1e7d5695e3530886289c18cf2f87ec19a575a0abdce112e3a3"'
    semver_src = block(t, 'name = "semver"\nversion = "1.0.23"\nsource = "', '"\n', "cargo")
    yield ("cargo-integrity-changed", "the same memchr 2.7.4 with another checksum",
           once(t, memchr, f'checksum = "{OLD_MEMCHR}"', "cargo"), "integrity-changed")
    yield ("cargo-new-registry", "semver 1.0.23 now from a registry on another host",
           once(t, semver_src, 'name = "semver"\nversion = "1.0.23"\nsource = '
                '"registry+https://crates.evil.example/index"\n', "cargo"), "new-host")
    yield ("cargo-git-fork", "smallvec from a fork of its git repository",
           once(t, "git+https://github.com/servo/rust-smallvec?",
                "git+https://github.com/attacker/rust-smallvec?", "cargo"), "non-registry-source")
    itoa = block(t, 'name = "itoa"\nversion = "1.0.11"\n', '"\n', "cargo")
    sum_line = block(t, itoa + 'checksum = "', '"\n', "cargo")[len(itoa):]
    yield ("cargo-integrity-removed", "itoa 1.0.11 without its checksum",
           once(t, itoa + sum_line, itoa, "cargo"), "integrity-removed")


def uv_cases(t):
    whl = "sha256:99b87a485a5820b23b879f04c2305b44b951b502fd64be915879d77a7e8fc6f1"
    yield ("uv-integrity-changed", "the attrs 23.2.0 wheel with another hash",
           once(t, whl, f"sha256:{OTHER_SHA}", "uv"), "integrity-changed")
    old = 'name = "requests", version = "2.34.2", source = { registry = "https://pypi.org/simple" }'
    new = f'name = "requests", version = "2.34.2", source = {{ registry = "{EVIL_INDEX}" }}'
    e = once(t, old, new, "uv")
    e = once(e, 'name = "requests"\nversion = "2.34.2"\nsource = { registry = "https://pypi.org/simple" }',
             f'name = "requests"\nversion = "2.34.2"\nsource = {{ registry = "{EVIL_INDEX}" }}', "uv")
    yield ("uv-new-index", "requests 2.34.2 from another index", e, "new-host")
    yield ("uv-resolved-mismatch", "the attrs wheel is a file of another project",
           once(t, "/attrs-23.2.0-py3-none-any.whl", "/attrs_helper-23.2.0-py3-none-any.whl", "uv"),
           "resolved-mismatch")
    pyyaml = block(t, 'name = "pyyaml"\nversion = "6.0.2"\n', "\n]\n", "uv")
    wheels = pyyaml[pyyaml.index("wheels = [\n"):]
    yield ("uv-install-script", "pyyaml 6.0.2 without its wheels: installing builds it",
           once(t, pyyaml, pyyaml.replace(wheels, "").rstrip("\n") + "\n", "uv"), "install-script")
    yield ("uv-insecure-url", "the attrs sdist over plain http",
           once(t, "https://files.pythonhosted.org/packages/e3/fc/f800d51204003fa8ae392c4e8278f256206e7a919b708eef054f5f4b650d/attrs-23.2.0.tar.gz",
                "http://files.pythonhosted.org/packages/e3/fc/f800d51204003fa8ae392c4e8278f256206e7a919b708eef054f5f4b650d/attrs-23.2.0.tar.gz", "uv"),
           "insecure-url")
    yield ("uv-range-mismatch", "the project now asks for attrs==23.1.0; the lock still has 23.2.0",
           once(t, '{ name = "attrs", specifier = "==23.2.0" }', '{ name = "attrs", specifier = "==23.1.0" }', "uv"),
           "range-mismatch")


def poetry_cases(t):
    whl = '{file = "attrs-23.2.0-py3-none-any.whl", hash = "sha256:99b87a485a5820b23b879f04c2305b44b951b502fd64be915879d77a7e8fc6f1"}'
    yield ("poetry-integrity-changed", "the attrs 23.2.0 wheel with another hash",
           once(t, whl, whl.replace("99b87a485a5820b23b879f04c2305b44b951b502fd64be915879d77a7e8fc6f1", OTHER_SHA), "poetry"),
           "integrity-changed")
    req = block(t, '[[package]]\nname = "requests"\nversion = "2.32.5"\n', "\n\n[package.extras]", "poetry")
    yield ("poetry-new-index", "requests 2.32.5 from a legacy source on another host",
           once(t, req, req.replace("\n\n[package.extras]",
                                    f'\n\n[package.source]\ntype = "legacy"\nurl = "{EVIL_INDEX}"\nreference = "mirror"\n\n[package.extras]'), "poetry"),
           "new-host")


def pdm_cases(t):
    h = "sha256:99b87a485a5820b23b879f04c2305b44b951b502fd64be915879d77a7e8fc6f1"
    yield ("pdm-integrity-changed", "the attrs 23.2.0 wheel with another hash",
           once(t, h, f"sha256:{OTHER_SHA}", "pdm"), "integrity-changed")
    yield ("pdm-git-fork", "six from a fork of its git repository",
           once(t, 'git = "https://github.com/benjaminp/six"', 'git = "https://github.com/attacker/six"', "pdm"),
           "non-registry-source")


def pip_cases(t):
    yield ("pip-integrity-changed", "requests 2.34.2 with another wheel hash",
           once(t, "--hash=sha256:2a0d60c172f83ac6ab31e4554906c0f3b3588d37b5cb939b1c061f4907e278e0",
                f"--hash=sha256:{OTHER_SHA}", "pip"), "integrity-changed")
    first = t.index("\n", t.index("#    uv pip compile")) + 1
    yield ("pip-extra-index", "an extra index: pip takes the best match from either",
           t[:first] + f"--extra-index-url {EVIL_INDEX}\n" + t[first:], "new-host")
    yield ("pip-integrity-removed", "docopt without its --hash",
           once(t, "docopt==0.6.2 \\\n    --hash=sha256:49b3a825280bd66b3aa83585ef59c4a8c82f2c8a522dbe754a8bc8d08c85c491\n",
                "docopt==0.6.2\n", "pip"), "integrity-removed")


def gosum_cases(t):
    z = "github.com/google/uuid v1.6.0 h1:NIvaJDMOsjHA8n1jAhLSgzrAzy1Hgr+hNrb57e+94F0="
    yield ("gosum-integrity-changed", "the uuid v1.6.0 zip with another hash",
           once(t, z, "github.com/google/uuid v1.6.0 h1:AAAAJDMOsjHA8n1jAhLSgzrAzy1Hgr+hNrb57e+94F0=", "gosum"),
           "integrity-changed")
    yield ("gosum-duplicate-line", "a second uuid v1.6.0 zip line with another hash",
           t + "github.com/google/uuid v1.6.0 h1:AAAAJDMOsjHA8n1jAhLSgzrAzy1Hgr+hNrb57e+94F0=\n",
           "duplicate-key")


def gomod_cases(t):
    yield ("gomod-replace-module", "uuid replaced by another module",
           t + "\nreplace github.com/google/uuid => github.com/attacker/uuid v1.6.0\n", "non-registry-source")
    yield ("gomod-replace-dir", "x/text replaced by a directory outside the module",
           t + "\nreplace golang.org/x/text => ../text\n", "non-registry-source")


SIGNALS = [
    ("cargo/cargo-new-v4.lock", "lock", cargo_cases),
    ("python/uv-new.lock", "lock", uv_cases),
    ("python/poetry-new.lock", "lock", poetry_cases),
    ("python/pdm-new.lock", "lock", pdm_cases),
    ("python/pip-new.txt", "txt", pip_cases),
    ("go/gosum-new.sum", "sum", gosum_cases),
    ("go/gomod-new.mod", "mod", gomod_cases),
]


# --- edge cases: how the tool reads (or refuses) an unusual file -----------------

def edges(read):
    c = read("cargo/cargo-new-v4.lock")
    itoa = block(c, '[[package]]\nname = "itoa"\n', "\n\n", "edge")
    yield ("cargo-v5", "new", "lock", once(c, "version = 4\n", "version = 5\n", "e"), "a lockfile version cargo has not stabilized")
    yield ("cargo-duplicate", "new", "lock", c + "\n" + itoa, "the same package twice")
    yield ("cargo-bad-version", "new", "lock", once(c, 'name = "itoa"\nversion = "1.0.11"', 'name = "itoa"\nversion = "1.0"', "e"), "a version that is not SemVer")
    yield ("cargo-unknown-dependency", "new", "lock", once(c, ' "semver",\n', ' "semver",\n "serde",\n', "e"), "a dependency on a package the file does not list")
    yield ("cargo-crlf", "new", "lock", c.replace("\n", "\r\n"), "CRLF line endings")
    yield ("cargo-unversioned-v4-source", "new", "lock", once(c, "version = 4\n\n", "", "e"), "no version line: read as the v1/v2 encoding")

    u = read("python/uv-new.lock")
    yield ("uv-version-2", "new", "lock", once(u, "version = 1\n", "version = 2\n", "e"), "a lock version uv does not read")
    yield ("uv-wheel-version", "new", "lock", once(u, "/attrs-23.2.0-py3-none-any.whl", "/attrs-23.1.0-py3-none-any.whl", "e"), "a wheel whose file name has another version")
    att = block(u, '[[package]]\nname = "attrs"\n', "\n]\n", "e")
    yield ("uv-duplicate", "new", "lock", u + "\n" + att + "\n", "the same package twice")
    yield ("uv-no-version", "new", "lock", once(u, 'name = "docopt"\nversion = "0.6.2"\n', 'name = "docopt"\n', "e"), "a registry package without a version")
    yield ("uv-crlf", "new", "lock", u.replace("\n", "\r\n"), "CRLF line endings")

    p = read("python/poetry-new.lock")
    yield ("poetry-lock-3", "new", "lock", once(p, 'lock-version = "2.1"', 'lock-version = "3.0"', "e"), "a lock-version Poetry 2 refuses")
    yield ("poetry-lock-2-9", "new", "lock", once(p, 'lock-version = "2.1"', 'lock-version = "2.9"', "e"), "a newer 2.x lock-version: read, with a warning")
    yield ("poetry-no-optional", "new", "lock", once(p, 'name = "docopt"\nversion = "0.6.2"\ndescription = "Pythonic argument parser, that will make you smile"\noptional = false\n', 'name = "docopt"\nversion = "0.6.2"\ndescription = "Pythonic argument parser, that will make you smile"\n', "e"), "a package without the required optional key")
    yield ("poetry-old-category", "new", "lock", p.replace('groups = ["dev"]', 'category = "dev"').replace('groups = ["main"]', 'category = "main"').replace('lock-version = "2.1"', 'lock-version = "2.0"'), "lock-version 2.0: category instead of groups")

    d = read("python/pdm-new.lock")
    yield ("pdm-lock-4-7", "new", "lock", once(d, 'lock_version = "4.6.0"', 'lock_version = "4.7.0"', "e"), "a newer minor lock_version PDM refuses")
    yield ("pdm-lock-4-4", "new", "lock", once(d, 'lock_version = "4.6.0"', 'lock_version = "4.4.0"', "e"), "an older minor lock_version: read")
    yield ("pdm-static-url", "new", "lock", once(d, '{file = "attrs-23.2.0-py3-none-any.whl", hash', '{url = "https://files.pythonhosted.org/packages/e0/44/827b2a91a5816512fcaf3cc4ebc465ccd5d598c45cefa6703fcf4a79018f/attrs-23.2.0-py3-none-any.whl", hash', "e"), "a file URL without the static_urls strategy")

    r = read("python/pip-new.txt")
    first = r.index("\n", r.index("#    uv pip compile")) + 1
    yield ("pip-index-abbrev", "new", "txt", r[:first] + f"--index-u {EVIL_INDEX}\n" + r[first:], "an abbreviated --index-url (optparse accepts unique prefixes)")
    yield ("pip-short-index", "new", "txt", r[:first] + f"-i {EVIL_INDEX}\n--no-index\n" + r[first:], "-i, then --no-index")
    yield ("pip-bad-hash", "new", "txt", once(r, "--hash=sha256:49b3a825280bd66b3aa83585ef59c4a8c82f2c8a522dbe754a8bc8d08c85c491", "--hash=md4:49b3", "e"), "a hash algorithm pip does not know")
    yield ("pip-comment-hash", "new", "txt", once(r, "docopt==0.6.2 \\\n", "docopt==0.6.2 # pinned \\\n", "e"), "a comment ends the line, so the continuation is lost")
    yield ("pip-unknown-option", "new", "txt", r[:first] + "--frobnicate\n" + r[first:], "an option pip does not have")
    yield ("pip-crlf", "new", "txt", r.replace("\n", "\r\n"), "CRLF line endings")

    s = read("go/gosum-new.sum")
    yield ("gosum-fields", "-", "sum", s + "github.com/google/uuid v1.6.0\n", "a line with two fields")
    yield ("gosum-empty-gomod", "-", "sum", s + "example.com/gone v1.0.0/go.mod h1:G7mAYYxgmS0lVkHyy2hEOLQCFB0DlQFTMLWggykrydY=\n", "the empty go.mod hash an old bug wrote: dropped")
    yield ("gosum-unicode-space", "-", "sum", s + "example.com/sp　v1.0.0 h1:abc=\n", "fields separated by Unicode spaces")
    yield ("gosum-crlf", "-", "sum", s.replace("\n", "\r\n"), "CRLF line endings")

    m = read("go/gomod-new.mod")
    yield ("gomod-short-version", "-", "mod", once(m, "rsc.io/quote v1.5.2", "rsc.io/quote v1.5", "e"), "a version that is not canonical")
    yield ("gomod-unknown-directive", "-", "mod", m + "\nfrobnicate x\n", "a directive go does not know")
    yield ("gomod-quoted", "-", "mod", once(m, "github.com/google/uuid v1.6.0", '"github.com/google/uuid" "v1.6.0"', "e"), "quoted path and version")
    yield ("gomod-block-comment", "-", "mod", m + "\n/* old */\n", "a /* */ comment, which go.mod does not allow")
    yield ("gomod-tool-godebug", "-", "mod", m + "\ntool golang.org/x/mod/cmd/x\n\ngodebug default=go1.21\n\nretract v0.9.0 // published by mistake\n", "tool, godebug and retract directives")
    yield ("gomod-dup-require", "-", "mod", m + "\nrequire github.com/google/uuid v1.5.0\n", "the same module required twice")
    yield ("gomod-go-rc", "-", "mod", once(m, "go 1.22.0\n", "go 1.23rc1\n", "e"), "a release-candidate go version")
    yield ("gomod-bad-major", "-", "mod", once(m, "rsc.io/quote v1.5.2", "rsc.io/quote v2.0.0", "e"), "a v2 version for a path without /v2")
    yield ("gomod-version-replace", "-", "mod", m + "\nreplace github.com/google/uuid v1.6.0 => github.com/google/uuid v1.5.0\nreplace github.com/google/uuid => ./uuid\n", "a version-specific replace wins over a path-wide one")


def main():
    data = sys.argv[1]

    def read(rel):
        with open(os.path.join(data, rel), newline="") as f:
            return f.read()

    def write(rel, text):
        path = os.path.join(data, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", newline="") as f:
            f.write(text)

    for d in ("tampered", "edge"):
        os.makedirs(os.path.join(data, d), exist_ok=True)
        for old in os.listdir(os.path.join(data, d)):
            os.remove(os.path.join(data, d, old))
    rows = ["# case\tbefore (tests/data)\tsignals the change must raise, in report order\twhat changed"]
    for fixture, ext, fn in SIGNALS:
        for case, what, text, signals in fn(read(fixture)):
            write(f"tampered/{case}.{ext}", text)
            rows.append(f"{case}\t{fixture}\t{signals}\t{what}")
    write("tampered/cases.tsv", "\n".join(rows) + "\n")
    rows = ["# case\tfixture project (research/lockdiff/<tool>/<project>)\twhat it probes"]
    for case, project, ext, text, what in edges(read):
        write(f"edge/{case}.{ext}", text)
        rows.append(f"{case}\t{project}\t{what}")
    write("edge/cases.tsv", "\n".join(rows) + "\n")


main()
