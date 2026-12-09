#!/usr/bin/env python3
# Round 28: Package URL (purl) parsing/normalization differential.
#
# Oracle (runnable reference implementation): github.com/package-url/packageurl-go
# v0.1.7 -- the spec string-split implementation used by Syft/Grype. gen.py builds
# purl strings (crafted edge cases + fuzzed), records the oracle's validity +
# canonical form + components, and emits crates/purl/tests/corpus.rs. A third
# party reruns gen.py (make verify-full).
import json, os, subprocess, random, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
OUT = os.path.join(ROOT, "crates", "purl", "tests", "corpus.rs")

inputs = []

def add(s):
    inputs.append(s)

# ---- crafted cases: features, normalization, and every custom rule ----
CRAFTED = [
    # scheme / leading slashes
    "pkg:npm/foo@1.0.0", "PKG:npm/foo@1.0.0", "pkg://npm/foo", "pkg:/npm/foo",
    "pkg:npm/foo", "scheme:npm/foo", "pkg:", "pkg:npm", "pkg:/", "",
    # percent encoding / decoding
    "pkg:npm/%40angular/animation@12.3.1", "pkg:npm/@angular/core",
    "pkg:generic/a%20b@1%2e0", "pkg:generic/bad%zz", "pkg:generic/trailing%",
    "pkg:generic/name?k=a%20b%3Ac",
    # per-type normalization
    "pkg:pypi/Django_Test@1.11.1", "pkg:GOLANG/github.com/RedHat@v1?GOOS=linux",
    "pkg:github/Package-URL/purl-SPEC", "pkg:deb/Debian/Curl@1",
    "pkg:maven/org.apache.xmlgraphics/batik-anim@1.9.1?classifier=sources",
    "pkg:rpm/Fedora/curl@1", "pkg:HACKAGE/Foo_Bar@1", "pkg:pub/Flutter_Pkg@1",
    "pkg:huggingface/Distilbert-Base@MAIN", "pkg:oci/Debian@sha256%3A244?tag=LATEST",
    # qualifiers: sort, lowercase keys, drop empty, dup, invalid, semicolon
    "pkg:deb/debian/curl@7.50.3-1?distro=jessie&arch=i386",
    "pkg:npm/foo?B=2&a=1&c=", "pkg:npm/foo?1bad=x", "pkg:npm/foo?a=1;b=2",
    "pkg:npm/foo?Arch=X86&arch=x86", "pkg:npm/foo?=noval", "pkg:npm/foo?k=:v",
    # version
    "pkg:npm/foo@1.0.0@2.0.0", "pkg:npm/foo@", "pkg:maven/g/a@1.0?x=y#sub",
    # subpath
    "pkg:golang/google.golang.org/genproto#googleapis/api/annotations",
    "pkg:generic/a#./ok", "pkg:generic/a#x/..", "pkg:generic/a#/lead/trail/",
    "pkg:generic/a#a/./b", "pkg:generic/a#..",
    # npm scope rules
    "pkg:npm/@babel/core@7", "pkg:npm/@scope", "pkg:npm/@scope/", "pkg:gem/@foo/bar",
    # missing name
    "pkg:npm/", "pkg:npm//@1.0", "pkg:generic/ns/",
    # custom-rule types
    "pkg:chrome-extension/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa@1.2.3",
    "pkg:chrome-extension/short@1", "pkg:chrome-extension/ns/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "pkg:chrome-extension/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa@1.2.3.4.5",
    "pkg:cpan/DROLSKY/DateTime@1.55", "pkg:cpan/drolsky/DateTime",
    "pkg:cpan/DROLSKY/Foo::Bar", "pkg:julia/pkg@1?uuid=abc", "pkg:julia/pkg@1",
    "pkg:julia/ns/pkg@1?uuid=abc", "pkg:otp/foo@1", "pkg:otp/ns/foo@1",
    "pkg:swift/github.com/apple/swift-foo@5", "pkg:swift/foo@5",
    "pkg:vcpkg/zlib@1", "pkg:vcpkg/ns/zlib@1",
    "pkg:vscode-extension/ms-python/python@2", "pkg:vscode-extension/python@2",
    "pkg:mlflow/MyModel@1?repository_url=https://x.azuredatabricks.net",
    "pkg:mlflow/MyModel@1?repository_url=https://x.azureml.net",
    "pkg:mlflow/MyModel@1",
    # type validity
    "pkg:1bad/foo", "pkg:ba+d/foo", "pkg:b.a-d+/foo", "pkg:/foo/bar",
    # multibyte UTF-8 via percent-encoding (decode -> re-encode uppercase hex)
    "pkg:generic/caf%c3%a9@1", "pkg:generic/caf%C3%A9@1",
    "pkg:generic/%E2%9C%93@1", "pkg:generic/ns%C3%A9/n@1%E2%9C%93",
    "pkg:npm/foo?k=caf%c3%a9", "pkg:generic/a#caf%c3%a9/b",
    # encoded-slash absorption quirks
    "pkg:golang/a%2Fb/c", "pkg:generic/a%2fb@1",
]
for s in CRAFTED:
    add(s)

# ---- fuzz ----
TYPES = ["npm", "pypi", "maven", "golang", "github", "deb", "rpm", "gem",
         "generic", "cargo", "nuget", "composer", "hackage", "pub", "oci",
         "huggingface", "chrome-extension", "cpan", "julia", "otp", "swift",
         "vcpkg", "mlflow", "bad.type", "1bad"]
SEG_CHARS = "abAB09.-_@:/ %+~"
QKEY_CHARS = "abAB09.-_1"
QVAL_CHARS = "abAB09.-_: %@"

def rand_seg(rng, chars, maxlen=6):
    n = rng.randint(0, maxlen)
    return "".join(rng.choice(chars) for _ in range(n))

def rand_purl(rng):
    s = "pkg:"
    if rng.random() < 0.1:
        s = rng.choice(["pkg:", "PKG:", "pkg://", "pkg:/"])
    s += rng.choice(TYPES)
    s += "/"
    # namespace (0-2 segments)
    for _ in range(rng.randint(0, 2)):
        seg = rand_seg(rng, SEG_CHARS)
        if seg:
            s += seg + "/"
    # name
    s += rand_seg(rng, SEG_CHARS, 6)
    # version
    if rng.random() < 0.6:
        s += "@" + rand_seg(rng, SEG_CHARS, 5)
    # qualifiers
    if rng.random() < 0.5:
        qs = []
        for _ in range(rng.randint(1, 3)):
            qs.append(rand_seg(rng, QKEY_CHARS, 4) + "=" + rand_seg(rng, QVAL_CHARS, 5))
        s += "?" + "&".join(qs)
    # subpath
    if rng.random() < 0.3:
        sp = []
        for _ in range(rng.randint(1, 3)):
            sp.append(rng.choice(["a", "b", ".", "..", rand_seg(rng, SEG_CHARS, 3)]))
        s += "#" + "/".join(sp)
    # occasionally inject a raw percent sequence
    if rng.random() < 0.1:
        s += rng.choice(["%40", "%2F", "%zz", "%", "%3A", "%20"])
    return s

rng = random.Random(28001)
for _ in range(7000):
    add(rand_purl(rng))

# dedup
seen = set()
uniq = []
for s in inputs:
    if s in seen:
        continue
    seen.add(s)
    uniq.append(s)
inputs = uniq

# ---- run the oracle ----
inputs_json = os.path.join(tempfile.mkdtemp(prefix="purl_"), "inputs.json")
with open(inputs_json, "w") as f:
    json.dump(inputs, f)

res = subprocess.run(["go", "run", "probe.go", inputs_json], cwd=HERE,
                     capture_output=True, text=True)
if res.returncode != 0:
    sys.stderr.write("GO PROBE FAILED:\n" + res.stderr)
    sys.exit(1)
results = json.loads(res.stdout)

# Scope: the purl spec mandates UTF-8 components. packageurl-go stores raw
# decoded BYTES and lets Go's json encoder lossily replace invalid UTF-8 with
# U+FFFD; our Rust port instead rejects a component that is not valid UTF-8
# after percent-decoding (more spec-correct). Drop the (pathological, fuzz-only)
# cases where the oracle's decoded namespace/name/version/subpath carried an
# invalid byte -- they are outside the UTF-8-valid subset both agree on.
# (canonical and the qualifiers field are always ASCII, so they never trip this.)
def out_of_scope(r):
    if not r["valid"]:
        return False
    # (a) a decoded component / qualifier value was not valid UTF-8 ...
    if not r.get("utf8_ok", True):
        return True
    # (b) ... or Go's unicode strings.ToLower (used for the per-type namespace
    # /name lowercasing) "repaired" an invalid byte into U+FFFD, which leaves a
    # valid-UTF8 string that our ASCII-only lowercasing never produces.
    comps = r.get("namespace", "") + r.get("name", "") + r.get("version", "") + r.get("subpath", "")
    if "�" in comps or "%EF%BF%BD" in r.get("canonical", ""):
        return True
    return False

before = len(results)
results = [r for r in results if not out_of_scope(r)]
dropped = before - len(results)

def rs(s):
    return '"' + (s or "").replace("\\", "\\\\").replace('"', '\\"') + '"'

nvalid = sum(1 for r in results if r["valid"])
lines = []
for r in results:
    lines.append(
        "    Case { input: %s, valid: %s, canonical: %s, ptype: %s, namespace: %s, name: %s, version: %s, qualifiers: %s, subpath: %s },"
        % (rs(r["input"]), str(r["valid"]).lower(), rs(r.get("canonical")),
           rs(r.get("type")), rs(r.get("namespace")), rs(r.get("name")),
           rs(r.get("version")), rs(r.get("qualifiers")), rs(r.get("subpath"))))

body = (
    "// AUTO-GENERATED by research/round28/purl/gen.py -- do not edit by hand.\n"
    "// Oracle: github.com/package-url/packageurl-go v0.1.7 (Syft/Grype's impl).\n"
    "// Components are the decoded values; canonical is the re-encoded purl string.\n\n"
    "pub struct Case {\n"
    "    pub input: &'static str,\n"
    "    pub valid: bool,\n"
    "    pub canonical: &'static str,\n"
    "    pub ptype: &'static str,\n"
    "    pub namespace: &'static str,\n"
    "    pub name: &'static str,\n"
    "    pub version: &'static str,\n"
    "    pub qualifiers: &'static str,\n"
    "    pub subpath: &'static str,\n"
    "}\n\n"
    f"// {len(results)} cases ({nvalid} valid).\n"
    "pub const CASES: &[Case] = &[\n" + "\n".join(lines) + "\n];\n")

with open(OUT, "w") as f:
    f.write(body)

print(f"wrote {OUT}: {len(results)} cases ({nvalid} valid); dropped {dropped} non-UTF8 fuzz cases")
