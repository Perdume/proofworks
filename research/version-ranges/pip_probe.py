"""PEP 440 oracle for the version-ranges skill, run by the venv's Python.

For each case: does `SpecifierSet(range)` parse, its normalized string, which
candidates `contains()` accepts (default prerelease handling), which ones
`filter()` keeps (packaging's installer rule: pre-releases only when nothing
final matches), and the version real pip installs from a local index that
holds exactly the candidates (fake wheels, `pip install --dry-run --report`).

usage: python pip_probe.py CASES.json WORKDIR > results.jsonl
"""
import json
import os
import subprocess
import sys
import zipfile

import packaging
from packaging.specifiers import InvalidSpecifier, SpecifierSet
from packaging.version import Version

PROJECT = "vrpkg"


def wheel(dirpath, version):
    name = f"{PROJECT}-{version}-py3-none-any.whl"
    info = f"{PROJECT}-{version}.dist-info"
    with zipfile.ZipFile(os.path.join(dirpath, name), "w") as z:
        z.writestr(f"{info}/METADATA", f"Metadata-Version: 2.1\nName: {PROJECT}\nVersion: {version}\n")
        z.writestr(f"{info}/WHEEL", "Wheel-Version: 1.0\nGenerator: version-ranges-oracle\nRoot-Is-Purelib: true\nTag: py3-none-any\n")
        z.writestr(f"{info}/RECORD", "")


def pip_pick(index, requirement):
    proc = subprocess.run(
        [sys.executable, "-m", "pip", "install", "--dry-run", "--quiet", "--no-index",
         "--disable-pip-version-check", "--no-cache-dir", "--find-links", index,
         "--report", "-", requirement],
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    )
    if proc.returncode != 0:
        err = proc.stderr
        if "Invalid requirement" in err or "InvalidRequirement" in err or "Expected" in err:
            return "invalid", None
        if "No matching distribution" in err or "Could not find a version" in err:
            return "none", None
        raise SystemExit(f"pip failed unexpectedly for {requirement!r}:\n{err}")
    report = json.loads(proc.stdout)
    return "ok", report["install"][0]["metadata"]["version"]


def main():
    cases = json.load(open(sys.argv[1]))
    work = sys.argv[2]
    for c in cases:
        out = {"id": c["id"]}
        try:
            spec = SpecifierSet(c["range"])
        except InvalidSpecifier:
            spec = None
        out["valid"] = spec is not None
        out["normalized"] = str(spec) if spec is not None else None
        versions = [Version(v) for v in c["candidates"]]
        out["candidates_pep440"] = [str(v) for v in versions]
        out["matches"] = [c["candidates"][i] for i, v in enumerate(versions) if spec is not None and spec.contains(v)]
        kept = set(str(v) for v in spec.filter(versions)) if spec is not None else set()
        out["filter"] = [c["candidates"][i] for i, v in enumerate(versions) if str(v) in kept]
        index = os.path.join(work, c["id"])
        os.makedirs(index, exist_ok=True)
        for v in versions:
            wheel(index, str(v))
        status, picked = pip_pick(index, f"{PROJECT} {c['range']}")
        out["pip"] = status
        # report pip's pick in the candidate's own spelling
        out["pick"] = None
        if picked is not None:
            for i, v in enumerate(versions):
                if v == Version(picked) and str(v) == picked:
                    out["pick"] = c["candidates"][i]
        print(json.dumps(out))
    vers = {"packaging": packaging.__version__}
    import pip
    vers["pip"] = pip.__version__
    print(json.dumps({"versions": vers}))


if __name__ == "__main__":
    main()
