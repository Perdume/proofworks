#!/usr/bin/env python3
"""uv's, Poetry's, PDM's and pip's reading of their lock and requirements
files: the oracle for lockdiff's Python parsers.

  python3 -I inventory.py OUT_DIR < list
  (each line: "<ident>\t<uv|poetry|pdm|pip>\t<file>\t<project dir>")

Runs with the versions pinned in requirements.txt (uv 0.11.32, Poetry 2.4.3,
PDM 2.29.8, pip 26.3). Each file is copied into a scratch project (the
pyproject.toml of <project dir>) and read by the tool itself:

  uv      `uv export --frozen --format pylock.toml --all-packages` three times:
          with every extra and group, with every extra and no group, with
          neither (which packages are dev or optional only), plus the
          first level of `uv tree --universal --all-groups` (direct deps)
  poetry  poetry.packages.locker.Locker(...).locked_repository() and, for
          lock-version 2.1, locked_packages() (the groups)
  pdm     Project.get_locked_repository() after Project.lockfile.compatibility()
  pip     pip._internal.req.req_file.parse_requirements with a PackageFinder,
          so index options land where pip puts them

Writes OUT_DIR/<ident>.tsv, one sorted line per package (the columns of
cargo/inventory.py; crates/lockdiff/tests/common/inventory.rs):
  name  version  source  hosts  hashes  flags
name is the PEP 503 name, source is registry / git / tarball / local, hosts
the URL hosts the package may be fetched from (the index, extra indexes and
find-links, file URLs, the git repository), hashes every `file=alg:digest`
(or for pip, every `alg:digest` of the requirement), flags any of dev,
optional, install (no wheel: installing runs the package's build). Then
`!direct name version` lines (uv: dependencies of a workspace member; pip:
requirements pip-compile annotates `# via -r ...`, or every requirement when
nothing is annotated). A file the tool refuses is the single line `!error`.

Conventions lockdiff documents and this script applies to the tool's answer:
PDM's lockfile does not say which groups are extras, so a package outside the
`default` group is dev; Poetry's packages outside `main` are dev and its
`optional` packages optional.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path
from urllib.parse import unquote, urlsplit

from packaging.utils import canonicalize_name


def host(url):
    if not url:
        return None
    u = url.split("+", 1)[1] if re.match(r"^[a-z]+\+[a-z]+://", url) else url
    if "://" not in u:
        return None
    return urlsplit(u).hostname


def file_name(url):
    return unquote(urlsplit(url).path.rsplit("/", 1)[-1])


def row(name, version, source, urls, hashes, flags):
    hosts = sorted({h for h in map(host, urls) if h})
    return "\t".join([canonicalize_name(name), version, source, " ".join(hosts),
                      " ".join(sorted(hashes)), ",".join(flags)])


def flagset(dev=False, optional=False, install=False):
    return [f for f, on in (("dev", dev), ("optional", optional), ("install", install)) if on]


def scratch_project(project, scratch, name, path):
    work = Path(scratch) / "p"
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir()
    shutil.copyfile(Path(project) / "pyproject.toml", work / "pyproject.toml")
    shutil.copyfile(path, work / name)
    return work


# --- uv -----------------------------------------------------------------------

def uv(path, project, scratch):
    work = scratch_project(project, scratch, "uv.lock", path)
    env = dict(os.environ, UV_NO_PROGRESS="1", UV_OFFLINE="1")

    def export(*args, fmt="pylock.toml"):
        r = subprocess.run(["uv", "export", "--frozen", "--all-packages", "--format", fmt,
                            "--no-header", *args],
                           cwd=work, capture_output=True, env=env, check=False)
        if r.returncode != 0:
            return None
        return r.stdout.decode()

    texts = [export("--all-extras", "--all-groups"), export("--all-extras", "--no-default-groups"),
             export("--no-default-groups")]
    if any(t is None for t in texts):
        return "!error\n"
    every, extras, prod = (tomllib.loads(t).get("packages", []) for t in texts)

    def key(p):
        return json.dumps({k: v for k, v in p.items() if k in ("name", "version", "index", "vcs",
                                                               "archive", "directory")},
                          sort_keys=True)
    in_extras = {key(p) for p in extras}
    in_prod = {key(p) for p in prod}
    rows = []
    for p in every:
        urls, hashes, files = [], [], []
        if "index" in p:
            source, urls = "registry", [p["index"]]
        elif "vcs" in p:
            source, urls = "git", [p["vcs"]["url"]]
        elif "archive" in p and "url" in p["archive"]:
            source, urls = "tarball", [p["archive"]["url"]]
            files.append(p["archive"])
        else:
            source = "local"
            if "archive" in p:
                files.append(p["archive"])
        files += ([p["sdist"]] if "sdist" in p else []) + p.get("wheels", [])
        for f in files:
            loc = f.get("url") or f.get("path")
            if f.get("url"):
                urls.append(f["url"])
            name = file_name(loc)  # as in the URL (`name` is normalized)
            for alg, digest in f.get("hashes", {}).items():
                hashes.append(f"{name}={alg}:{digest}")
        wheel = any(file_name(f.get("url") or f.get("path")).endswith(".whl") for f in files)
        if "index" in p:
            install = bool(files) and not wheel
        elif "directory" in p:
            install = not p["directory"].get("editable", False) and p["directory"]["path"] != "."
        else:
            install = not wheel
        k = key(p)
        rows.append(row(p["name"], p.get("version", ""), source, urls, hashes,
                        flagset(dev=k not in in_extras, optional=k in in_extras and k not in in_prod,
                                install=install)))
    # direct dependencies: the first level of `uv tree --universal` under
    # each workspace member (every group; extras are always shown)
    r = subprocess.run(["uv", "tree", "--frozen", "--universal", "--depth", "1", "--all-groups"],
                       cwd=work, capture_output=True, env=env, check=False)
    if r.returncode != 0:
        return "!error\n"
    direct = set()
    for line in r.stdout.decode().splitlines():
        m = re.match(r"^[├└]── (\S+) v(\S+)", line)
        if m:
            direct.add(f"!direct\t{canonicalize_name(m.group(1))}\t{m.group(2)}")
    rows.sort()
    rows.extend(sorted(direct))
    return "".join(r + "\n" for r in rows)


# --- Poetry -------------------------------------------------------------------

def poetry(path, project, scratch):
    from poetry.packages.locker import Locker

    work = scratch_project(project, scratch, "poetry.lock", path)
    try:
        locker = Locker(work / "poetry.lock", {})
        packages = locker.locked_repository().packages
        groups = {}
        if locker.is_locked_groups_and_markers():
            for pkg, info in locker.locked_packages().items():
                groups[(pkg.name, pkg.version.text, pkg.source_url)] = info.groups
    except Exception:  # noqa: BLE001 - any refusal is the answer
        return "!error\n"
    raw = {(canonicalize_name(p["name"]), p["version"]): p for p in locker.lock_data["package"]}
    rows = []
    for p in packages:
        kind = p.source_type
        if kind in (None, "legacy"):
            source = "registry"
        elif kind == "git":
            source = "git"
        elif kind == "url":
            source = "tarball"
        else:
            source = "local"
        urls = [p.source_url] if p.source_url and kind in ("legacy", "git", "url") else []
        files = p.files
        hashes = [f"{f['file']}={f['hash']}" for f in files if f.get("hash")]
        if kind in (None, "legacy"):
            install = bool(files) and not any(f["file"].endswith(".whl") for f in files)
        elif kind in ("url", "file"):
            install = not file_name(p.source_url).endswith(".whl")
        else:
            install = True
        g = groups.get((p.name, p.version.text, p.source_url))
        if g is not None:
            dev = "main" not in g
        else:
            info = raw.get((p.name, p.version.text), {})
            dev = info.get("category") == "dev"
        rows.append(row(p.name, p.version.text, source, urls, hashes,
                        flagset(dev=dev, optional=p.optional, install=install)))
    rows.sort()
    return "".join(r + "\n" for r in rows)


# --- PDM ----------------------------------------------------------------------

def pdm(path, project, scratch):
    os.environ.update(PDM_USE_VENV="false", PDM_CHECK_UPDATE="false")
    from pdm.core import Core
    from pdm.project.lockfile.base import Compatibility

    work = scratch_project(project, scratch, "pdm.lock", path)
    try:
        proj = Core().create_project(work)
        if proj.lockfile.compatibility() == Compatibility.NONE:
            return "!error\n"
        repo = proj.get_locked_repository()
    except Exception:  # noqa: BLE001
        return "!error\n"
    base = {}
    for entry in repo.packages.values():
        can = entry.candidate
        req = can.req
        name = canonicalize_name(can.name)
        k = (name, can.version or "", getattr(req, "url", None) or "")
        b = base.setdefault(k, {"groups": set(), "can": None})
        b["groups"] |= set(req.groups or [])
        if not req.extras:
            b["can"] = can
    rows = []
    for (name, version, _), b in sorted(base.items()):
        can = b["can"]
        if can is None:
            continue
        req = can.req
        urls = []
        if req.is_vcs:
            source = "git"
            urls = [req.repo]
        elif req.is_file_or_url:
            url = req.url
            source = "local" if url.startswith("file:") else "tarball"
            if source == "tarball":
                urls = [url]
        else:
            source = "registry"
        hashes, names = [], []
        for f in can.hashes:
            fname = f.get("file") or file_name(f["url"])
            names.append(fname)
            if f.get("url"):
                urls.append(f["url"])
            if f.get("hash"):
                hashes.append(f"{fname}={f['hash']}")
        if source == "registry":
            install = bool(names) and not any(n.endswith(".whl") for n in names)
        elif source == "git":
            install = True
        else:
            install = not file_name(req.url).endswith(".whl") or req.editable
        groups = b["groups"]
        rows.append(row(name, version, source, urls, hashes,
                        flagset(dev=bool(groups) and "default" not in groups, install=install)))
    rows.sort()
    return "".join(r + "\n" for r in rows)


# --- pip ----------------------------------------------------------------------

def pip(path, project, scratch):
    from pip._internal.index.collector import LinkCollector
    from pip._internal.index.package_finder import PackageFinder
    from pip._internal.models.search_scope import SearchScope
    from pip._internal.models.selection_prefs import SelectionPreferences
    from pip._internal.network.session import PipSession
    from pip._internal.req.constructors import install_req_from_parsed_requirement
    from pip._internal.req.req_file import parse_requirements

    work = scratch_project(project, scratch, "requirements.txt", path)
    session = PipSession()
    finder = PackageFinder.create(
        link_collector=LinkCollector(session=session, search_scope=SearchScope.create(
            find_links=[], index_urls=["https://pypi.org/simple"], no_index=False)),
        selection_prefs=SelectionPreferences(allow_yanked=True),
    )
    cwd = os.getcwd()
    os.chdir(work)
    try:
        reqs = []
        for parsed in parse_requirements(str(work / "requirements.txt"), session, finder=finder):
            reqs.append((parsed, install_req_from_parsed_requirement(parsed)))
    except Exception:  # noqa: BLE001
        return "!error\n"
    finally:
        os.chdir(cwd)
    index_hosts = ([] if finder.search_scope.no_index else finder.index_urls) + finder.find_links
    text = (work / "requirements.txt").read_text()
    annotated = re.search(r"^\s*#\s+via\b", text, re.M) is not None
    rows, direct = [], set()
    for parsed, ireq in reqs:
        if parsed.constraint:
            continue
        name = ireq.name or ""
        spec = list(ireq.specifier) if ireq.req else []
        if len(spec) == 1 and spec[0].operator in ("==", "==="):
            version = spec[0].version
        else:
            version = str(ireq.specifier) if ireq.req else ""
        link = ireq.link if ireq.original_link else None
        if link is None:
            source, urls = "registry", index_hosts
        elif link.is_vcs:
            source, urls = "git", [link.url]
        elif link.scheme == "file":
            source, urls = "local", []
        else:
            source, urls = "tarball", [link.url]
        hashes = [f"{alg}:{d}" for alg, ds in ireq.hash_options.items() for d in ds]
        rows.append(row(name, version, source, urls, hashes, []))
        if not annotated or via_r(text, parsed.comes_from):
            direct.add(f"!direct\t{canonicalize_name(name)}\t{version}")
    rows.sort()
    rows.extend(sorted(direct))
    return "".join(r + "\n" for r in rows)


def via_r(text, comes_from):
    """pip-compile's annotation of the requirement pip read from `comes_from`
    (`-r file (line N)`) names a `-r` file."""
    m = re.search(r"\(line (\d+)\)$", comes_from or "")
    if not m:
        return False
    lines = text.splitlines()
    i = int(m.group(1))  # 1-based first line of the requirement
    # skip the requirement's continuation lines
    while i - 1 < len(lines) and lines[i - 1].rstrip().endswith("\\"):
        i += 1
    for line in lines[i:]:
        s = line.strip()
        if not s.startswith("#"):
            break
        body = s.lstrip("#").strip()
        if body.startswith("via -r") or body.startswith("-r "):
            return True
        if body.startswith("via") and body != "via":
            return False
    return False


READERS = {"uv": uv, "poetry": poetry, "pdm": pdm, "pip": pip}


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    with tempfile.TemporaryDirectory() as scratch:
        for line in sys.stdin.read().splitlines():
            if not line:
                continue
            ident, kind, path, project = line.split("\t")
            text = READERS[kind](os.path.abspath(path), os.path.abspath(project), scratch)
            with open(os.path.join(out, ident + ".tsv"), "w", newline="\n") as f:
                f.write(text)


main()
